//! Local API facade. Only the private child ever sees its admin key.
use super::{admission::Gate, contract::MODEL, worker::Worker};
use crate::*;
use futures_util::StreamExt;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;

// One identity and admission queue from verification through the last reply.
pub(super) struct Binding {
    pub root: PathBuf,
    pub owner: Arc<Mutex<String>>,
    pub port: u16,
    pub id: String,
    pub gate: Arc<Gate>,
    pub trial: Value,
    pub service: std::sync::OnceLock<std::sync::Weak<Service>>,
}
impl Binding {
    pub fn new(root: PathBuf, owner: String, port: u16) -> Self {
        Self {
            root,
            owner: Arc::new(Mutex::new(owner)),
            port,
            id: token::<20>(),
            gate: Default::default(),
            service: Default::default(),
            trial: Value::Null,
        }
    }
}

pub struct Service {
    traces: Arc<super::traces::Journal>,
    usage: Arc<super::usage::Usage>,
    pub id: String,
    pub profile: Value,
    pub gate: Arc<Gate>,
    pub verified: Mutex<Option<String>>,
    pub worker: Arc<AsyncMutex<Worker>>,
    reload: Arc<super::Manager>,
    pub(super) root: PathBuf,
    pub(super) owner: Arc<Mutex<String>>,
    client: reqwest::Client,
    pub(super) port: u16,
    managed: bool,
}
impl Service {
    pub fn new(h: &Host, profile: Value, worker: Worker, owner: String, port: u16) -> Arc<Self> {
        Self::build(
            h.root.clone(),
            h.client.clone(),
            profile,
            worker,
            owner,
            port,
            true,
        )
    }
    pub(super) fn build(
        root: PathBuf,
        client: reqwest::Client,
        profile: Value,
        worker: Worker,
        owner: String,
        port: u16,
        managed: bool,
    ) -> Arc<Self> {
        Self::bound(
            &Binding::new(root, owner, port),
            client,
            profile,
            worker,
            managed,
        )
    }
    pub(super) fn bound(
        binding: &Binding,
        client: reqwest::Client,
        profile: Value,
        worker: Worker,
        managed: bool,
    ) -> Arc<Self> {
        let service = Arc::new(Self {
            managed,
            traces: Default::default(),
            usage: Default::default(),
            id: binding.id.clone(),
            profile,
            worker: Arc::new(AsyncMutex::new(worker)),
            reload: Default::default(),
            gate: binding.gate.clone(),
            verified: Default::default(),
            root: binding.root.clone(),
            owner: binding.owner.clone(),
            client,
            port: binding.port,
        });
        let weak = Arc::downgrade(&service);
        binding
            .service
            .set(weak.clone())
            .expect("binding already published");
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(super::budget::PERIOD).await;
                let Some(s) = weak.upgrade() else { break };
                let mut worker = s.worker.lock().await;
                if worker.unloaded.is_some() {
                    continue;
                }
                if !worker.alive() {
                    break;
                }
                // A missed sample or temporary pressure blocks admission only.
                // An actual overrun stops this worker even during a long stream.
                let _ = worker.admit();
                if worker.guard.blocked() {
                    if worker.close().await.is_ok() {
                        break;
                    }
                    continue;
                }
                let idle = s.profile["idle_seconds"].as_u64().unwrap_or(900);
                if idle > 0 && s.gate.idle(Duration::from_secs(idle)) {
                    let _ = s.release(&mut worker, "idle_timeout").await;
                }
            }
        });
        service
    }
    pub(super) async fn close(&self) -> Result<()> {
        self.reload.interrupt();
        let mut worker = self.worker.lock().await;
        worker.unloaded = None;
        worker.close().await
    }
    async fn release(&self, worker: &mut Worker, reason: &'static str) -> Result<(), Fault> {
        if worker.unloaded.is_none() {
            worker
                .unload(reason)
                .await
                .map_err(|_| upstream::unavailable())?;
            *self.verified.lock().unwrap() = None;
        }
        Ok(())
    }
    pub(super) async fn unload(&self) -> Reply {
        let busy = || super::conflict("Wait for active calls to finish.");
        let mut worker = self.worker.try_lock().map_err(|_| busy())?;
        if !self.gate.idle(Duration::ZERO) {
            return Err(busy());
        }
        self.release(&mut worker, "manual").await?;
        ok(json!({"unloaded":true}))
    }
    pub(super) async fn inference_endpoint(&self) -> Result<upstream::Endpoint, Fault> {
        let mut worker = self.worker.clone().lock_owned().await;
        if worker.unloaded.is_some() {
            let client = self.client.clone();
            let profile = self.profile.clone();
            let control = self.reload.clone();
            // Retain the lock through readiness or cleanup even on client disconnect.
            worker = tokio::spawn(async move {
                worker.reload(&client, &profile, &control).await?;
                Ok::<_, anyhow::Error>(worker)
            })
            .await
            .map_err(|_| upstream::unavailable())?
            .map_err(|_| {
                Fault(
                    StatusCode::SERVICE_UNAVAILABLE,
                    "Could not reload the local model. Check Server and retry.",
                )
            })?;
        }
        worker.admit()?;
        Ok(worker.api.clone())
    }
    // A fresh worker has no measurements until it completes its own probes.
    pub(super) fn receipt(&self, endpoint: &upstream::Endpoint) -> Value {
        json!({"state":"ready","runtime_id":self.id,"context":self.profile["context"],"model":MODEL,
            "profile":self.profile,"endpoint":endpoint.url})
    }
    pub(super) fn owns_endpoint(&self, endpoint: &upstream::Endpoint) -> bool {
        endpoint.url == format!("http://127.0.0.1:{}/v1", self.port)
            && equal(&self.owner.lock().unwrap(), &endpoint.key)
    }
    pub fn router(self: &Arc<Self>) -> Router {
        Router::new().fallback(handle).with_state(self.clone())
    }
    async fn authenticate(&self, headers: &HeaderMap) -> Result<String, Fault> {
        if bearer(headers, &self.owner.lock().unwrap()) {
            return Ok("owner".to_owned());
        }
        let key = one(headers, "authorization")
            .and_then(|v| v.strip_prefix("Bearer "))
            .filter(|v| v.starts_with("evk_") && state::valid_secret(v))
            .ok_or_else(denied)?;
        let digest = Sha256::digest(key.as_bytes());
        let root = self.root.clone();
        tokio::task::spawn_blocking(move || {
            let db = Store::open(&root)?;
            db.0.query_row(
                "UPDATE api_keys SET last_used=? WHERE digest=? RETURNING id",
                rusqlite::params![state::now(), digest.as_slice()],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| denied())
        })
        .await
        .map_err(|_| upstream::unavailable())?
    }
    async fn report(&self) -> Reply {
        let tracing = super::traces::enabled(&self.root).await?;
        let mut worker = self.worker.lock().await;
        if worker.unloaded.is_none() {
            if let Err(error) = worker.admit() {
                if !worker.guard.blocked() {
                    return Err(error);
                }
            }
        }
        let mut memory = worker.guard.snapshot();
        if let Some(reason) = worker.unloaded {
            memory["last_unload"] = json!(reason);
            memory["accounted_bytes"] = Value::Null;
        }
        if worker.guard.blocked() && !worker.alive() {
            memory["last_unload"] = json!("memory_budget");
            memory["accounted_bytes"] = Value::Null;
        }
        let mut report = self.gate.stats();
        let fields = json!({"worker_pid":worker.pid(),"worker_starts":worker.starts,"tracing":tracing,"model":MODEL,"runtime_id":self.id,"online":!worker.guard.blocked(),"memory_guard":memory,"background_service":self.profile["background_service"]==true,"stop_supported":self.managed,"restart_supported":self.managed,
            "restart_limits":{"min_context":128,"max_context":65536,"slots":1},
            "engine_profile":self.profile,"context":self.profile["context"],"agent_prefix":worker.sample});
        report
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        ok(report)
    }
}

pub(super) fn adapt(
    input: &Value,
    profile: &Value,
    caller: &str,
    fit: bool,
) -> Result<Value, Fault> {
    if !matches!(
        input.get("model").map(Value::as_str),
        None | Some(Some(MODEL | "flint" | "qwen4"))
    ) || !input["messages"]
        .as_array()
        .is_some_and(|m| !m.is_empty() && m.iter().all(Value::is_object))
    {
        return Err(bad("Invalid model or messages"));
    }
    let effort = input
        .get("reasoning_effort")
        .filter(|v| !v.is_null())
        .unwrap_or(&profile["effort"]);
    if !matches!(effort.as_str(), Some("off" | "low" | "high" | "xhigh")) {
        return Err(bad("Invalid reasoning effort"));
    }
    let mut limit = None;
    for field in ["max_tokens", "max_completion_tokens"] {
        if let Some(v) = input.get(field) {
            let n = v
                .as_u64()
                .filter(|n| (1..=u32::MAX as u64).contains(n))
                .ok_or_else(|| bad("Invalid output budget"))?;
            if limit.is_some_and(|l| l != n) {
                return Err(bad("Conflicting token limits"));
            }
            limit = Some(n)
        }
    }
    let maximum = profile["max_tokens"]
        .as_u64()
        .ok_or_else(|| bad("No output limit"))?;
    let mut out = json!({"model":MODEL,"max_tokens":limit.unwrap_or(maximum).min(maximum),"reasoning_effort":effort,
        "stream":input["stream"]==true,"temperature":0});
    if out["stream"] == true {
        out["stream_options"] = json!({"include_usage":true})
    }
    if input
        .get("tools")
        .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(|a| a.len() <= 256))
    {
        return Err(bad("Invalid tools"));
    }
    for k in [
        "messages",
        "tools",
        "tool_choice",
        "parallel_tool_calls",
        "temperature",
        "top_p",
        "stop",
    ] {
        if !input[k].is_null() {
            out[k] = input[k].clone()
        }
    }
    if out["tool_choice"] == "none" {
        out.as_object_mut().unwrap().remove("tools");
    }
    for k in ["user", "prompt_cache_key"] {
        if !input[k].is_null() && !input[k].is_string() {
            return Err(bad("Invalid request scope"));
        }
    }
    let scope = json!([caller, input["user"], input["prompt_cache_key"]]);
    out["prompt_cache_key"] = json!(state::hex(&Sha256::digest(scope.to_string().as_bytes())));
    if fit
        && effort == "low"
        && input["nanoattention_options"]["work_brief_explanation"] == true
        && out["tools"].as_array().is_some_and(|a| a.len() == 40)
        && (out["tool_choice"].is_null() || out["tool_choice"] == "auto")
        && input["response_format"].is_null()
    {
        out["chat_template_kwargs"] = json!({"reasoning_budget":8});
    }
    Ok(out)
}

async fn handle(State(s): State<Arc<Service>>, req: Request) -> Response {
    let mut reply = route(&s, req).await.into_response();
    // A pooled client must reconnect to the new service after a same-port restart.
    reply
        .headers_mut()
        .insert("connection", axum::http::HeaderValue::from_static("close"));
    reply
}
async fn route(s: &Arc<Service>, req: Request) -> Reply {
    if one(req.headers(), "host") != Some(format!("127.0.0.1:{}", s.port).as_str())
        || req.headers().contains_key("origin")
    {
        return Err(denied());
    }
    let public = req.uri().path().starts_with("/v1/");
    let caller = match s.authenticate(req.headers()).await {
        Ok(caller) => caller,
        Err(e) => {
            if public {
                s.usage
                    .begin(&s.root, "denied", "denied")
                    .finish(true)
                    .await
            }
            return Err(e);
        }
    };
    if !public {
        if caller != "owner" {
            return Err(denied());
        }
        let alias = req
            .uri()
            .path()
            .strip_prefix("/evoninfer/")
            .map(|suffix| format!("/nano/{suffix}"));
        let path = alias.as_deref().unwrap_or(req.uri().path());
        if path == "/nano/unload" && req.method() == Method::POST {
            let service = s.clone();
            return tokio::spawn(async move { service.unload().await })
                .await
                .map_err(|_| upstream::unavailable())?;
        }
        if matches!(path, "/nano/tracing" | "/nano/traces") || path.starts_with("/nano/traces/") {
            return s.traces.control(&s.root, path.to_owned(), req).await;
        }
        if req.method() != Method::GET {
            return Err(denied());
        }
        return match path {
            "/nano/diagnostics" => s.report().await,
            "/nano/service-summary" => {
                if !s.worker.lock().await.available() {
                    return Err(upstream::unavailable());
                }
                let mut v = s.usage.snapshot(&s.root, 1).await?;
                v["runtime_id"] = json!(s.id);
                v["stop_supported"] = json!(s.managed);
                v["background_service"] = json!(s.profile["background_service"] == true);
                v["keys"] = json!(v["keys"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|k| k["requests"] != 0)
                    .take(5)
                    .map(|k| json!({"name":k["name"],"requests":k["requests"]}))
                    .collect::<Vec<_>>());
                ok(v)
            }
            "/nano/activity" => ok(s.usage.activity()),
            "/nano/usage" | "/nano/usage/1" | "/nano/usage/7" | "/nano/usage/30" => {
                let days = match path {
                    "/nano/usage/1" => 1,
                    "/nano/usage/30" => 30,
                    _ => 7,
                };
                ok(s.usage.snapshot(&s.root, days).await?)
            }
            _ => Err(Fault(StatusCode::NOT_FOUND, "Unsupported local route")),
        };
    }
    // Keep only recognized route names in activity, never arbitrary URLs.
    let path = match req.uri().path() {
        "/v1/responses" => "/v1/responses",
        "/v1/chat/completions" => "/v1/chat/completions",
        "/v1/models" => "/v1/models",
        _ => "unknown",
    };
    let mut meter = s.usage.begin(&s.root, &caller, path);
    let recording = s
        .traces
        .record(&s.root, req.headers(), &mut meter, path)
        .await?;
    let reply = dispatch(s, req, &caller, path, meter).await.into_response();
    Ok(recording.complete(reply).await)
}
async fn dispatch(
    s: &Service,
    req: Request,
    caller: &str,
    path: &'static str,
    mut meter: super::usage::Measurement,
) -> Reply {
    match (req.method().as_str(), path) {
        ("GET", "/v1/models") => {
            {
                let mut worker = s.worker.lock().await;
                if worker.unloaded.is_none() {
                    worker.admit()?;
                }
            }
            meter.finish(false).await;
            return ok(
                json!({"object":"list","data":[{"id":MODEL,"object":"model","context_length":s.profile["context"]}]}),
            );
        }
        ("POST", "/v1/chat/completions" | "/v1/responses") => {}
        _ => return Err(Fault(StatusCode::NOT_FOUND, "Unsupported local route")),
    }
    let fit = one(req.headers(), "x-evoninfer-fit-output") == Some("1");
    let responses = path == "/v1/responses";
    let payload = read_json(req, 16 * 1024 * 1024).await?;
    let chat = if responses {
        super::responses::chat(payload)?
    } else {
        payload
    };
    let format = match super::structured::request(&chat) {
        Ok(format) => format,
        Err(error) => {
            meter.finish(true).await;
            return Ok(error.response());
        }
    };
    let mut wire = adapt(&chat, &s.profile, caller, fit)?;
    if let Some(fmt) = &format {
        wire["response_format"] = fmt.clone();
    }
    let output = responses.then(|| super::responses::Output::new(&wire));
    let include_usage = chat["stream_options"]["include_usage"] == true;
    drop(chat);
    let followup = wire["messages"]
        .as_array()
        .and_then(|a| a.last())
        .is_some_and(|m| m["role"] == "tool");
    meter.phase("queued");
    let ticket = s.gate.register(followup)?.enter().await;
    let api = s.inference_endpoint().await?;
    meter.phase("generating");
    let mut call = api
        .request(&s.client, Method::POST, "/v1/chat/completions")
        .timeout(Duration::from_secs(300));
    if fit {
        call = call.header("X-EvonInfer-Fit-Output", "1")
    }
    if let Some(fmt) = format {
        // Keep the same admission ticket through independent verification.
        return super::structured::complete(call, wire, fmt, meter, ticket, include_usage, output)
            .await;
    }
    let mut reply = upstream::relay(call, wire).await?;
    if let Some(output) = output.filter(|_| reply.status().is_success()) {
        return output.convert(reply, ticket, meter).await;
    }
    if one(reply.headers(), "content-type") == Some("text/event-stream") {
        // Keep the permit through the last frame or a client disconnect.
        let stream = std::mem::take(reply.body_mut()).into_data_stream();
        *reply.body_mut() = Body::from_stream(futures_util::stream::unfold(
            (stream, ticket, meter),
            |(mut stream, permit, mut meter)| async move {
                match stream.next().await {
                    Some(result) => {
                        if let Ok(bytes) = &result {
                            meter.chunk(bytes)
                        }
                        Some((result, (stream, permit, meter)))
                    }
                    None => {
                        meter.finish(false).await;
                        None
                    }
                }
            },
        ));
    } else {
        let bytes = axum::body::to_bytes(std::mem::take(reply.body_mut()), 16 * 1024 * 1024)
            .await
            .map_err(|_| upstream::unavailable())?;
        if let Ok(v) = serde_json::from_slice::<Value>(&bytes) {
            meter.observe(&v)
        }
        *reply.body_mut() = Body::from(bytes);
        meter.finish(!reply.status().is_success()).await;
    }
    Ok(reply)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scope_and_fit_are_bound_to_caller_and_preset() {
        let p = json!({"effort":"low","max_tokens":4096});
        let input = json!({"messages":[{"role":"user","content":"hi"}],"tools":vec![json!({});40],
            "chat_template_kwargs":{"reasoning_budget":9000},"nanoattention_options":{"work_brief_explanation":true},"max_tokens":8192});
        let a = adapt(&input, &p, "one", true).unwrap();
        let b = adapt(&input, &p, "two", false).unwrap();
        assert_eq!(a["max_tokens"], 4096);
        assert_ne!(a["prompt_cache_key"], b["prompt_cache_key"]);
        assert_eq!(a["chat_template_kwargs"]["reasoning_budget"], 8);
        assert!(b.get("chat_template_kwargs").is_none());
        assert_eq!(MODEL, a["model"]);
    }
}
