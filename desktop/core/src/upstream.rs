use crate::*;
use anyhow::ensure;
use reqwest::{Client, Url};
use std::path::Path;

pub fn client() -> Result<Client> {
    Ok(Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .build()?)
}
#[derive(Clone)]
pub struct Endpoint {
    pub url: String,
    pub key: String,
}
pub const LOCAL: &str = "http://127.0.0.1:18767/v1";
pub fn local(url: &str) -> bool {
    Url::parse(url).is_ok_and(|u| {
        u.scheme() == "http" && matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
    })
}
impl Endpoint {
    pub fn new(address: &str, key: String) -> Result<Self> {
        let url = Url::parse(address)?;
        ensure!(
            address.trim() == address
                && !address.contains(['\\', '@', '\n', '\r', '\t'])
                && url.host().is_some()
                && (local(address) || url.scheme() == "https")
                && url.port() != Some(0)
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
                && url.path().trim_end_matches('/') == "/v1",
            "Invalid API base URL"
        );
        ensure!(state::valid_secret(&key), "Invalid API key");
        Ok(Self {
            url: url.as_str().trim_end_matches('/').to_owned(),
            key,
        })
    }
    pub fn load(root: &Path, db: &Store) -> Result<Self> {
        let url = match env::var("EVONINFER_API_URL") {
            Ok(v) => v,
            Err(_) => {
                let address = db.get("local_endpoint", json!(LOCAL))?;
                let v = address.as_str().context("Missing endpoint")?;
                ensure!(local(v), "Expected local endpoint");
                v.to_owned()
            }
        };
        let key = match env::var("EVONINFER_API_KEY") {
            Ok(v) => v,
            Err(_) => {
                ensure!(local(&url), "Remote endpoint requires a dedicated key");
                state::secret(root, "api.key")?
            }
        };
        Self::new(&url, key)
    }
    pub fn request(&self, client: &Client, method: Method, path: &str) -> reqwest::RequestBuilder {
        client
            .request(
                method,
                format!("{}{path}", self.url.trim_end_matches("/v1")),
            )
            .bearer_auth(&self.key)
            .timeout(Duration::from_secs(3))
    }
    pub async fn read(&self, client: &Client, path: &str) -> Result<Value> {
        let res = self.request(client, Method::GET, path).send().await?;
        ensure!(res.status().is_success(), "Server unavailable");
        bounded(res).await
    }
}
const MAX: usize = 8 * 1024 * 1024;
pub async fn bounded(response: reqwest::Response) -> Result<Value> {
    Ok(serde_json::from_slice(&bounded_bytes(response).await?)?)
}
pub(crate) async fn bounded_bytes(mut response: reqwest::Response) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(bytes.len() + chunk.len() <= MAX, "Response too large");
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
pub fn unavailable() -> Fault {
    Fault(StatusCode::BAD_GATEWAY, "Inference service is unavailable")
}
pub async fn generate(host: &Host, endpoint: &Endpoint, req: Request, path: &str) -> Reply {
    let headers = req.headers();
    if headers.contains_key("x-evoninfer-endpoint")
        && one(headers, "x-evoninfer-endpoint") != Some(endpoint.url.as_str())
    {
        return Err(Fault(StatusCode::CONFLICT, "Endpoint changed"));
    }
    let mut call = endpoint
        .request(&host.client, Method::POST, path)
        .timeout(Duration::from_secs(900));
    if headers.contains_key("x-evoninfer-trace") {
        let Some(trace @ ("on" | "off")) = one(headers, "x-evoninfer-trace") else {
            return Err(bad("Invalid tracing option"));
        };
        call = call.header("X-Evoninfer-Trace", trace);
    }
    let body = read_json(req, MAX).await?;
    relay(call, body).await
}
pub async fn work(
    host: &Host,
    e: &Endpoint,
    req: Request,
    path: &str,
    g: &gateway::Gateway,
) -> Reply {
    let mut call = e
        .request(&host.client, Method::POST, path)
        .timeout(Duration::from_secs(900));
    let event = one(req.headers(), "x-evonwork-memory")
        .filter(|s| s.len() <= 6500)
        .map(str::to_owned);
    let mut receipt: Option<memory::Receipt> = None;
    let compact = one(req.headers(), "x-evonwork-compaction") == Some("1");
    let mut body = read_json(req, 16 * 1024 * 1024).await?;
    if !g.current() {
        return Err(Fault(StatusCode::CONFLICT, "Connection changed"));
    }
    if path == "/v1/chat/completions" {
        if let Some(reply) = turn::denied_reply(&body, &g.model) {
            return Ok(reply);
        }
    }
    if g.local_qwen() && path == "/v1/chat/completions" {
        turn::adapt(&mut body, compact)?;
        let map = body.as_object_mut().unwrap();
        let tools = map
            .get("tools")
            .and_then(Value::as_array)
            .is_some_and(|v| !v.is_empty());
        let mut requested = None;
        for key in ["max_tokens", "max_completion_tokens"] {
            if let Some(value) = map.get(key) {
                let n = value
                    .as_u64()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| bad("Invalid output budget"))?;
                if requested.is_some_and(|r| r != n) {
                    return Err(bad("Inconsistent output budgets"));
                }
                requested = Some(n);
            }
        }
        let mut n = requested.unwrap_or(g.maximum).min(g.maximum);
        if !compact && tools && n < 1024.min(g.maximum) {
            n = g.maximum
        }
        for key in ["max_tokens", "max_completion_tokens"] {
            if map.contains_key(key) || key == "max_tokens" && requested.is_none() {
                map.insert(key.into(), json!(n));
            }
        }
        if !tools {
            map.entry("reasoning_effort").or_insert(json!("off"));
        }
        map.entry("prompt_cache_key").or_insert(json!(g.prefix));
        call = call.header("X-EvonInfer-Fit-Output", "1");
        if let Some(header) = event.filter(|_| !compact) {
            let root = g.library.clone();
            let context = g.context as usize;
            (body, receipt) = tokio::task::spawn_blocking(move || {
                let r = memory::prepare(&root, &header, &mut body, context, n as usize)
                    .ok()
                    .flatten();
                (body, r)
            })
            .await
            .map_err(|_| unavailable())?;
        }
    }
    if !g.current() {
        return Err(Fault(StatusCode::CONFLICT, "Connection changed"));
    }
    let reply = relay(call, body).await?;
    if let Some(r) = receipt.filter(|_| reply.status().is_success()) {
        let root = g.library.clone();
        tokio::task::spawn_blocking(move || r.save(&root));
    }
    Ok(reply)
}
pub(crate) async fn exchange(
    call: reqwest::RequestBuilder,
    body: Value,
) -> Result<(reqwest::Response, axum::http::response::Builder), Fault> {
    let response = call.json(&body).send().await.map_err(|_| unavailable())?;
    let status = response.status();
    if status.is_redirection() {
        return Err(unavailable());
    }
    let mut result = Response::builder().status(status);
    if let Some(id) = one(response.headers(), "x-request-id").filter(|s| {
        (1..=160).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
    }) {
        result = result.header("X-Request-ID", id);
    }
    if let Some(trace @ ("on" | "off")) = one(response.headers(), "x-evoninfer-trace")
        .or_else(|| one(response.headers(), "x-nano-trace"))
    {
        result = result.header("X-Evoninfer-Trace", trace)
    }
    Ok((response, result))
}

pub(crate) fn mime(response: &reqwest::Response) -> &str {
    one(response.headers(), "content-type")
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
}

pub(crate) async fn relay(call: reqwest::RequestBuilder, body: Value) -> Reply {
    let (response, mut result) = exchange(call, body).await?;
    let status = response.status();
    let body = match mime(&response) {
        "text/event-stream" if status == StatusCode::OK => {
            result = result.header("content-type", "text/event-stream");
            Body::from_stream(response.bytes_stream())
        }
        "application/json" => {
            result = result.header("content-type", "application/json");
            Body::from(
                bounded(response)
                    .await
                    .map_err(|_| unavailable())?
                    .to_string(),
            )
        }
        _ => return Err(unavailable()),
    };
    result.body(body).map_err(|_| unavailable())
}
pub async fn connect(host: &Host, old: Endpoint, value: Value) -> Reply {
    let url = value["url"]
        .as_str()
        .ok_or_else(|| bad("Missing endpoint"))?;
    let key = match value["key"].as_str().filter(|v| !v.is_empty()) {
        Some(v) => v.to_owned(),
        None if url.trim_end_matches('/') == old.url => old.key.clone(),
        _ => return Err(bad("A new endpoint requires its own key")),
    };
    let new = Endpoint::new(url, key)
        .map_err(|_| bad("Use loopback HTTP or HTTPS with a /v1 base path"))?;
    new.read(&host.client, "/v1/models")
        .await
        .map_err(|_| unavailable())?;
    select(host, old, new)
}

// Setup must also work before the local server is running. Never carry
// temporary connection credentials or address overrides into local setup.
pub fn restore_local(host: &Host, old: Endpoint, db: &Store) -> Reply {
    let invalid = || bad("Check the saved local engine address");
    let url = settings::local_endpoint(db).map_err(|_| invalid())?;
    let local =
        Endpoint::new(&url, state::secret(&host.root, "api.key")?).map_err(|_| invalid())?;
    if local.url != url {
        return Err(invalid());
    }
    select(host, old, local)
}

fn select(host: &Host, old: Endpoint, new: Endpoint) -> Reply {
    let mut current = host.upstream.write().unwrap();
    if current.url != old.url || current.key != old.key {
        return Err(Fault(StatusCode::CONFLICT, "Connection changed"));
    }
    *current = new;
    ok(json!({"url":current.url}))
}
