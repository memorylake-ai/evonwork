use crate::*;
use anyhow::ensure;
use axum::extract::{
    ws::{Message, WebSocketUpgrade},
    FromRequestParts,
};
use futures_util::{SinkExt, StreamExt};
use std::sync::{OnceLock, Weak};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message as Wire},
};
use upstream::{unavailable, Endpoint};
const LIMIT: usize = 300 * 1024 * 1024;

pub struct Gateway {
    host: Weak<Host>,
    endpoint: Endpoint,
    client: reqwest::Client,
    pub port: u16,
    pub library: library::Library,
    parent: u16,
    pub instance: String,
    pub model: String,
    pub maximum: u64,
    pub context: u64,
    pub model_token: String,
    pub prefix: String,
    harness: OnceLock<(String, String)>,
    sessions: Mutex<Credentials>,
    tickets: Mutex<Credentials>,
    history: Mutex<Option<VecDeque<Value>>>,
}
impl Gateway {
    pub fn new(
        host: &Arc<Host>,
        endpoint: Endpoint,
        port: u16,
        model: &Value,
        p: &Value,
    ) -> Result<Self> {
        let context = model["context_length"]
            .as_u64()
            .or_else(|| p["context"].as_u64())
            .unwrap_or(32768);
        ensure!(context >= 128, "Invalid model context");
        let maximum = p["max_tokens"].as_u64().unwrap_or(4096).min(context - 1);
        ensure!(maximum > 0, "Invalid output budget");
        let model = model["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("No model")?
            .to_owned();
        let record = Store::open(&host.root)?.get("bot_record_activity", json!(true))? == true;
        Ok(Self {
            host: Arc::downgrade(host),
            client: host.client.clone(),
            parent: host.port,
            endpoint,
            library: library::Library::local(&host.root),
            port,
            instance: token::<12>(),
            model,
            context,
            maximum,
            model_token: token::<32>(),
            prefix: format!("{:032x}", rand::random::<u128>()),
            harness: OnceLock::new(),
            sessions: Mutex::default(),
            tickets: Mutex::default(),
            history: Mutex::new(record.then(VecDeque::new)),
        })
    }
    pub fn bind_prefix(&mut self, path: &std::path::Path) -> Result<()> {
        use hmac::{Hmac, KeyInit, Mac};
        use std::os::unix::fs::MetadataExt;
        if !self.local_qwen() {
            return Ok(());
        }
        let info = path.metadata()?;
        // Retain the existing namespace encoding including spaces and ASCII escapes.
        let quoted = |s: &str| {
            use std::fmt::Write;
            let mut out = String::new();
            for c in json!(s).to_string().encode_utf16() {
                if c < 127 {
                    out.push(c as u8 as char);
                } else {
                    write!(&mut out, "\\u{c:04x}").unwrap();
                }
            }
            out
        };
        let namespace = format!(
            r#"["evon-work-prefix-v1", {}, {}, {}, {}]"#,
            quoted(&self.endpoint.url),
            quoted(path.to_str().context("Non-UTF8 workspace")?),
            info.dev(),
            info.ino()
        );
        let mut mac = Hmac::<sha2::Sha256>::new_from_slice(self.endpoint.key.as_bytes()).unwrap();
        mac.update(namespace.as_bytes());
        self.prefix = state::hex(&mac.finalize().into_bytes());
        Ok(())
    }
    pub fn calls(&self) -> VecDeque<Value> {
        self.history.lock().unwrap().clone().unwrap_or_default()
    }
    pub fn record(&self, enabled: bool) {
        let mut h = self.history.lock().unwrap();
        if enabled {
            h.get_or_insert_with(VecDeque::new);
        } else {
            *h = None
        }
    }
    pub fn local_qwen(&self) -> bool {
        upstream::local(&self.endpoint.url) && self.model == "qwen4-35b-a3b"
    }
    pub fn current(&self) -> bool {
        self.host.upgrade().is_some_and(|h| {
            let e = h.upstream.read().unwrap();
            e.url == self.endpoint.url && equal(&e.key, &self.endpoint.key)
        })
    }
    pub async fn login(&self, url: &str) -> Result<()> {
        let res = self
            .client
            .get(url)
            .timeout(Duration::from_secs(5))
            .send()
            .await?;
        ensure!(
            res.status() == StatusCode::SEE_OTHER,
            "Unexpected login response"
        );
        let origin = res.url().origin().ascii_serialization();
        let cookie = one(res.headers(), "set-cookie")
            .and_then(|s| s.split(';').next())
            .filter(|s| s.contains('='))
            .context("No cookie")?;
        ensure!(
            self.harness.set((origin, cookie.to_owned())).is_ok(),
            "Already started"
        );
        Ok(())
    }
    pub fn frame(&self, headers: &HeaderMap) -> Reply {
        if !self.current() {
            return Err(changed());
        }
        let name = if one(headers, "host").is_some_and(|s| s.starts_with("localhost:")) {
            "localhost"
        } else {
            "127.0.0.1"
        };
        let origin = format!("http://{name}:{}", self.port);
        let ticket = self.tickets.lock().unwrap().issue(45);
        let page = format!(
            r#"<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><script defer src="/bot-frame.js"></script><title>EvonBot · EvonWork</title><link rel="stylesheet" href="/bot-frame.css"><iframe title="EvonBot workspace" src="{origin}/_entry?ticket={ticket}" sandbox="allow-scripts allow-same-origin allow-forms allow-downloads allow-modals allow-popups" allow="clipboard-write" referrerpolicy="no-referrer"></iframe></html>"#
        );
        let csp=format!("default-src 'none'; script-src 'self'; style-src 'self'; frame-src {origin}; frame-ancestors 'self'; base-uri 'none'");
        Ok((
            [
                ("content-security-policy", csp.as_str()),
                ("x-frame-options", "SAMEORIGIN"),
            ],
            axum::response::Html(page),
        )
            .into_response())
    }
    pub async fn serve(self: Arc<Self>, listener: TcpListener) {
        let app = Router::new()
            .fallback(|State(g): State<Arc<Gateway>>, req: Request| async move {
                let mut res = g.route(req).await.into_response();
                for (k, v) in [
                    ("cache-control", "no-store"),
                    ("referrer-policy", "no-referrer"),
                    ("x-content-type-options", "nosniff"),
                ] {
                    res.headers_mut().insert(k, v.parse().unwrap());
                }
                res
            })
            .with_state(self);
        let _ = axum::serve(listener, app).await;
    }
    async fn route(&self, req: Request) -> Reply {
        let path = req.uri().path();
        let headers = req.headers();
        if !same_origin(headers, self.port) {
            return Err(Fault(StatusCode::FORBIDDEN, "Work origin required"));
        }
        if !self.current() {
            return Err(changed());
        }
        if path == "/_entry" && req.method() == Method::GET {
            let ticket = req
                .uri()
                .query()
                .and_then(|q| q.strip_prefix("ticket="))
                .ok_or_else(denied)?;
            if !self.tickets.lock().unwrap().take(ticket) {
                return Err(denied());
            }
            let key = self.sessions.lock().unwrap().issue(43200);
            let cookie = format!(
                "evoninfer_bot_{}={key}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200",
                self.port
            );
            return Ok((
                StatusCode::SEE_OTHER,
                [("location", "/"), ("set-cookie", &cookie)],
            )
                .into_response());
        }
        if path.starts_with("/_model/") {
            if !bearer(headers, &self.model_token) {
                return Err(denied());
            }
            let host = self.host.upgrade().ok_or_else(unavailable)?;
            let path = path[7..].to_owned();
            match (req.method().as_str(), path.as_str()) {
                ("GET", "/v1/models") => {
                    return ok(self
                        .endpoint
                        .read(&self.client, &path)
                        .await
                        .map_err(|_| unavailable())?)
                }
                ("POST", "/v1/chat/completions" | "/v1/responses") => {
                    let started = Instant::now();
                    let reply = upstream::work(&host, &self.endpoint, req, &path, self).await;
                    if let Some(h) = self.history.lock().unwrap().as_mut() {
                        if h.len() >= 40 {
                            h.pop_front();
                        }
                        h.push_back(json!({"path":path,"status":reply.as_ref().map(|r|r.status()).unwrap_or_else(|f|f.0).as_u16(),"elapsed_ms":started.elapsed().as_millis(),"at":state::now()}));
                    }
                    return reply;
                }
                _ => return Err(denied()),
            }
        }
        if !session(
            headers,
            &format!("evoninfer_bot_{}=", self.port),
            &self.sessions,
        ) {
            return Err(denied());
        }
        if path == "/_evoninfer/memory" && self.local_qwen() {
            let root = self.library.clone();
            return memory::handle(root, self.context, req).await;
        }
        if let Some(name) = path.strip_prefix("/_evoninfer/") {
            if req.method() == Method::GET {
                if let Some((mime, data)) = asset(name) {
                    return Ok(([("content-type", mime)], Body::from(data)).into_response());
                }
            }
            return Err(Fault(StatusCode::NOT_FOUND, "Unknown Work feature"));
        }
        let (origin, cookie) = self.harness.get().ok_or_else(unavailable)?;
        let target = req.uri().path_and_query().ok_or_else(denied)?.as_str();
        if !target.starts_with('/')
            || target.starts_with("//")
            || target.contains('\\')
            || req.uri().authority().is_some()
        {
            return Err(denied());
        }
        if headers.contains_key("upgrade") {
            if !headers.contains_key("origin") {
                return Err(denied());
            }
            return socket(origin, cookie, req).await;
        }
        let mut call = self
            .client
            .request(req.method().clone(), format!("{origin}{target}"))
            .header("cookie", cookie)
            .header("origin", origin)
            .header("accept-encoding", "identity");
        for k in [
            "accept",
            "accept-language",
            "content-type",
            "range",
            "if-none-match",
        ] {
            if let Some(v) = one(headers, k) {
                call = call.header(k, v);
            }
        }
        let uri = req.uri().clone();
        let method = req.method().clone();
        if !matches!(method, Method::GET | Method::HEAD) {
            let len = one(headers, "content-length")
                .unwrap_or("0")
                .parse::<usize>()
                .map_err(|_| bad("Invalid upload length"))?;
            if len > LIMIT || headers.contains_key("transfer-encoding") {
                return Err(Fault(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "Upload needs a bounded length",
                ));
            }
            if len > 0 {
                call = call
                    .header("content-length", len)
                    .body(reqwest::Body::wrap_stream(
                        req.into_body().into_data_stream(),
                    ));
            }
        }
        let mut remote = call.send().await.map_err(|_| unavailable())?;
        let status = remote.status();
        let mut result = Response::builder().status(status);
        if status.is_redirection() && status != StatusCode::NOT_MODIFIED {
            let location = one(remote.headers(), "location").ok_or_else(unavailable)?;
            result = result.header(
                "location",
                redirect(&uri, &method, location).ok_or_else(unavailable)?,
            );
        }
        for key in [
            "content-type",
            "content-encoding",
            "content-disposition",
            "content-range",
            "accept-ranges",
            "etag",
            "last-modified",
            "retry-after",
            "x-request-id",
        ] {
            if let Some(v) = one(remote.headers(), key) {
                result = result.header(key, v);
            }
        }
        let mime = one(remote.headers(), "content-type")
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or_default();
        let html = uri.path() == "/" && mime == "text/html";
        let js = uri.path() == "/plugins/"
            && matches!(mime, "text/javascript" | "application/javascript");
        if method == Method::GET
            && status == StatusCode::OK
            && (html || js)
            && !remote.headers().contains_key("content-encoding")
        {
            let mut bytes = Vec::new();
            while let Some(chunk) = remote.chunk().await.map_err(|_| unavailable())? {
                bytes.extend_from_slice(&chunk);
                if bytes.len() > 12 * 1024 * 1024 {
                    if html {
                        return Err(unavailable());
                    }
                    let first = futures_util::stream::once(async move { Ok(bytes.into()) });
                    return result
                        .body(Body::from_stream(first.chain(remote.bytes_stream())))
                        .map_err(|_| unavailable());
                }
            }
            let source = String::from_utf8(bytes).map_err(|_| unavailable())?;
            let body = if html {
                let port = self.parent;
                result = result.header(
                    "content-security-policy",
                    format!("frame-ancestors http://127.0.0.1:{port} http://localhost:{port}"),
                );
                brand::page(&source)
            } else {
                brand::modules(source)
            };
            return result.body(Body::from(body)).map_err(|_| unavailable());
        }
        result
            .body(Body::from_stream(remote.bytes_stream()))
            .map_err(|_| unavailable())
    }
}
fn changed() -> Fault {
    Fault(StatusCode::CONFLICT, "Connection changed. Reopen Work.")
}
pub(crate) fn asset(name: &str) -> Option<(&'static str, &'static [u8])> {
    let path = format!("/{name}");
    let path = path.as_str();
    include!(concat!(env!("OUT_DIR"), "/work-assets.rs"))
}
fn redirect(uri: &axum::http::Uri, method: &Method, location: &str) -> Option<String> {
    if uri.path() != "/api/file" {
        return (location.starts_with('/')
            && !location.starts_with("//")
            && !location.contains('\\'))
        .then(|| location.to_owned());
    }
    if !matches!(*method, Method::GET | Method::HEAD)
        || !location.starts_with('?')
        || location.contains('#')
    {
        return None;
    }
    let old = reqwest::Url::parse(&format!("http://localhost{uri}")).ok()?;
    let new = old.join(location).ok()?;
    let values = |u: &reqwest::Url, k: &str| {
        u.query_pairs()
            .filter(|(key, _)| key == k)
            .map(|(_, v)| v.into_owned())
            .collect::<Vec<_>>()
    };
    let paths = values(&old, "path");
    let versions = values(&new, "v");
    (paths.len() == 1
        && !paths[0].is_empty()
        && values(&new, "path") == paths
        && new.query_pairs().count() == 2
        && versions.len() == 1
        && !versions[0].is_empty()
        && values(&old, "v").first() != versions.first())
    .then(|| format!("/api/file{location}"))
}
async fn socket(origin: &str, cookie: &str, req: Request) -> Reply {
    let ws = format!(
        "ws://{}{}",
        origin.trim_start_matches("http://"),
        req.uri().path_and_query().unwrap()
    );
    let mut target = ws.into_client_request().map_err(|_| unavailable())?;
    target
        .headers_mut()
        .insert("origin", origin.parse().map_err(|_| unavailable())?);
    target
        .headers_mut()
        .insert("cookie", cookie.parse().map_err(|_| unavailable())?);
    if let Some(v) = req.headers().get("sec-websocket-protocol") {
        target
            .headers_mut()
            .insert("sec-websocket-protocol", v.clone());
    }
    let (mut parts, _) = req.into_parts();
    let mut upgrade = WebSocketUpgrade::from_request_parts(&mut parts, &())
        .await
        .map_err(|_| bad("Invalid workspace socket"))?
        .max_message_size(LIMIT);
    let (mut upstream, r) = tokio::time::timeout(Duration::from_secs(5), connect_async(target))
        .await
        .map_err(|_| unavailable())?
        .map_err(|_| unavailable())?;
    if let Some(v) = one(r.headers(), "sec-websocket-protocol") {
        upgrade = upgrade.protocols([v.to_owned()]);
    }
    Ok(upgrade.on_upgrade(move|mut browser|async move{
        loop{
            tokio::select!{
                msg=browser.recv()=>{
                    let m=match msg{Some(Ok(Message::Text(v)))=>Wire::text(v.to_string()),Some(Ok(Message::Binary(b)))=>Wire::Binary(b),Some(Ok(Message::Ping(_)|Message::Pong(_)))=>continue,_=>break};
                    if upstream.send(m).await.is_err(){break;}
                }
                msg=upstream.next()=>{
                    let m=match msg{Some(Ok(Wire::Text(v)))=>Message::Text(v.to_string().into()),Some(Ok(Wire::Binary(b)))=>Message::Binary(b),Some(Ok(Wire::Ping(_)|Wire::Pong(_)))=>continue,_=>break};
                    if browser.send(m).await.is_err(){break;}
                }
            }
        }
        let _=upstream.close(None).await;
    }))
}
