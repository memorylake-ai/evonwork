//! Local console. Only the parent receives a one-use launch URL and menu key.
mod access;
mod brand;
mod console;
mod datasets;
mod engine;
mod gateway;
mod grading;
mod library;
mod memory;
mod settings;
mod state;
mod turn;
mod upstream;
mod work;
use anyhow::{ensure, Context, Result};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, Method, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use serde_json::{json, Value};
use state::{token, Store};
use std::{
    collections::VecDeque,
    env,
    io::Write,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;

// macOS can return the CLI symlink rather than the executable it started.
// Locate the engine and Harness relative to the same host as the native window.
fn host_path() -> std::io::Result<PathBuf> {
    env::current_exe()?.canonicalize()
}

type Reply = Result<Response, Fault>;
#[derive(Debug)]
struct Fault(StatusCode, &'static str);
impl IntoResponse for Fault {
    fn into_response(self) -> Response {
        (
            self.0,
            Json(json!({"error":{"message":self.1,"code":self.0.as_u16()}})),
        )
            .into_response()
    }
}
impl From<anyhow::Error> for Fault {
    fn from(_: anyhow::Error) -> Self {
        Self(StatusCode::INTERNAL_SERVER_ERROR, "Local operation failed")
    }
}
fn bad(s: &'static str) -> Fault {
    Fault(StatusCode::BAD_REQUEST, s)
}
fn denied() -> Fault {
    Fault(
        StatusCode::UNAUTHORIZED,
        "Open EvonWork to start a secure session.",
    )
}
fn ok(data: Value) -> Reply {
    Ok(Json(data).into_response())
}
fn equal(a: &str, b: &str) -> bool {
    bool::from(a.as_bytes().ct_eq(b.as_bytes()))
}

#[derive(Default)]
struct Credentials(VecDeque<(String, Instant)>);
impl Credentials {
    fn issue(&mut self, ttl: u64) -> String {
        let now = Instant::now();
        self.0.retain(|(_, expiry)| *expiry > now);
        if self.0.len() >= 32 {
            self.0.pop_front();
        }
        let key = token::<32>();
        self.0
            .push_back((key.clone(), now + Duration::from_secs(ttl)));
        key
    }
    fn locate(&self, key: &str) -> Option<usize> {
        self.0
            .iter()
            .position(|(k, t)| equal(k, key) && *t > Instant::now())
    }
    fn take(&mut self, key: &str) -> bool {
        self.locate(key).and_then(|i| self.0.remove(i)).is_some()
    }
}

struct Host {
    desktop_owner: bool,
    engine: engine::Manager,
    updates: engine::updates::Updates,
    work: work::Work,
    root: PathBuf,
    port: u16,
    admin: String,
    menu: String,
    tickets: Mutex<Credentials>,
    sessions: Mutex<Credentials>,
    upstream: std::sync::RwLock<upstream::Endpoint>,
    client: reqwest::Client,
}
impl Host {
    fn launch(&self) -> String {
        let ticket = self.tickets.lock().unwrap().issue(180);
        format!("http://127.0.0.1:{}/#ticket={ticket}", self.port)
    }
    async fn db<F>(&self, f: F) -> Reply
    where
        F: FnOnce(Store) -> Reply + Send + 'static,
    {
        let path = self.root.clone();
        tokio::task::spawn_blocking(move || f(Store::open(&path)?))
            .await
            .map_err(|_| Fault(StatusCode::INTERNAL_SERVER_ERROR, "Storage unavailable"))?
    }
}
fn session(headers: &HeaderMap, name: &str, sessions: &Mutex<Credentials>) -> bool {
    let Some(cookie) = one(headers, "cookie") else {
        return false;
    };
    let mut values = cookie
        .split(';')
        .filter_map(|p| p.trim().strip_prefix(name));
    let Some(key) = values.next() else {
        return false;
    };
    values.next().is_none() && sessions.lock().unwrap().locate(key).is_some()
}
fn one<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut found = headers.get_all(name).iter();
    let v = found.next()?.to_str().ok()?;
    found.next().is_none().then_some(v)
}
fn same_origin(headers: &HeaderMap, port: u16) -> bool {
    let Some(host) = one(headers, "host") else {
        return false;
    };
    let allowed = ["127.0.0.1", "localhost"]
        .into_iter()
        .any(|h| host == format!("{h}:{port}") || port == 80 && host == h);
    allowed
        && (!headers.contains_key("origin")
            || one(headers, "origin") == Some(format!("http://{host}").as_str()))
        && (!headers.contains_key("sec-fetch-site")
            || matches!(
                one(headers, "sec-fetch-site"),
                Some("same-origin" | "same-site" | "none")
            ))
}
fn bearer(headers: &HeaderMap, key: &str) -> bool {
    one(headers, "authorization")
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(|v| equal(v, key))
}
async fn read_json(req: Request, limit: usize) -> Result<Value, Fault> {
    let h = req.headers();
    if !one(h, "content-type").is_some_and(|v| {
        v.split(';')
            .next()
            .unwrap_or("")
            .trim()
            .eq_ignore_ascii_case("application/json")
    }) {
        return Err(Fault(
            StatusCode::UNSUPPORTED_MEDIA_TYPE,
            "Expected application/json",
        ));
    }
    let size = one(h, "content-length")
        .filter(|v| v.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or_else(|| bad("Expected one numeric Content-Length"))?;
    if h.contains_key("transfer-encoding") || size == 0 || size > limit {
        return Err(Fault(
            StatusCode::PAYLOAD_TOO_LARGE,
            "Body exceeds the allowed size",
        ));
    }
    let bytes = tokio::time::timeout(
        Duration::from_secs(15),
        axum::body::to_bytes(req.into_body(), limit),
    )
    .await
    .map_err(|_| Fault(StatusCode::REQUEST_TIMEOUT, "Request timed out"))?
    .map_err(|_| bad("Invalid request"))?;
    if size != bytes.len() {
        return Err(bad("Incomplete request body"));
    }
    serde_json::from_slice::<Value>(&bytes)
        .ok()
        .filter(Value::is_object)
        .ok_or_else(|| bad("Expected a JSON object"))
}
const CSP:&str="default-src 'self'; script-src 'self'; style-src 'self'; img-src 'self' data:; connect-src 'self'; font-src 'self'; object-src 'none'; base-uri 'none'; form-action 'self'; frame-ancestors 'none'";
fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    let path = if path == "/" { "/index.html" } else { path };
    include!(concat!(env!("OUT_DIR"), "/console-assets.rs"))
}
async fn dispatch(h: Arc<Host>, req: Request) -> Reply {
    let headers = req.headers();
    if !same_origin(headers, h.port) {
        return Err(Fault(StatusCode::FORBIDDEN, "Local origin required"));
    }
    let route = req.uri().path();
    let method = req.method();
    if method == Method::GET {
        if let Some((mime, data)) = asset(route) {
            return Ok((
                [
                    ("content-type", mime),
                    ("content-security-policy", CSP),
                    ("x-frame-options", "DENY"),
                ],
                Body::from(data),
            )
                .into_response());
        }
    }
    if method == Method::POST && route == "/api/tickets" {
        if !bearer(headers, &h.admin) {
            return Err(denied());
        }
        return ok(json!({"launch_url":h.launch()}));
    }
    let menu = route == "/api/local-server" && bearer(headers, &h.menu);
    if !menu && method != Method::GET && one(headers, "x-nano-ui") != Some("1") {
        return Err(Fault(StatusCode::FORBIDDEN, "UI request header required"));
    }
    if method == Method::POST && route == "/api/session" {
        let value = read_json(req, 1024).await?;
        let ticket = value["ticket"].as_str().ok_or_else(denied)?;
        if !h.tickets.lock().unwrap().take(ticket) {
            return Err(denied());
        }
        let session = h.sessions.lock().unwrap().issue(43200);
        let cookie = format!(
            "nano_session_{}={session}; HttpOnly; SameSite=Strict; Path=/; Max-Age=43200",
            h.port
        );
        return Ok(([("set-cookie", cookie)], Json(json!({"ready":true}))).into_response());
    }
    if !menu && !session(headers, &format!("nano_session_{}=", h.port), &h.sessions) {
        return Err(denied());
    }
    console::handle(h, req).await
}
async fn serve(State(h): State<Arc<Host>>, req: Request) -> Response {
    let mut r = dispatch(h, req).await.into_response();
    for (k, v) in [
        ("cache-control", "no-store"),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
    ] {
        r.headers_mut().insert(k, v.parse().unwrap());
    }
    r
}

async fn shutdown(owner: bool, mut term: tokio::signal::unix::Signal) {
    tokio::select! {
    _=term.recv()=>{},
    _=tokio::signal::ctrl_c()=>{},
    _=async{
     // A blocking stdin worker would hold the runtime open during shutdown.
     use std::os::fd::AsFd;
     let Ok(pipe)=std::io::stdin().as_fd().try_clone_to_owned() else {return};
     // SAFETY: AsyncFd exclusively owns this duplicate until deregistration.
     let fd=unsafe { tokio::io::unix::AsyncFd::register(pipe) };
     if let Ok(f)=fd{let _=f.readable().await;}
    }, if owner=>{}
    }
}
#[tokio::main(worker_threads = 2)]
async fn main() -> Result<std::process::ExitCode> {
    let mut args = env::args().skip(1);
    match args.next().as_deref() {
        Some("console") => {}
        Some("grade") => {
            let task=args.next().context("Expected grading task")?;
            ensure!(args.next().is_none(),"Unexpected grading option");
            grading::run(&task).await?;
            return Ok(std::process::ExitCode::SUCCESS)
        }
        Some("service") => {
            let action=args.next().context("Expected service action")?;
            ensure!(args.next().is_none(),"Unexpected service option");
            engine::background::cli(&action).await?;
            return Ok(std::process::ExitCode::SUCCESS)
        }
        Some("serve") => return Ok(engine::serve::run(args).await),
        Some(check @ ("selftest" | "core-selftest")) if args.next().is_none() => {
            let temp = tempfile::tempdir()?;
            let root = temp.path().canonicalize()?;
            let db = Store::open(&root)?;
            ensure!(
                !datasets::catalog(&db)?.is_empty()
                    && ["/", "/app.js", "/startup.js", "/style.css"]
                        .iter()
                        .all(|path| asset(path).is_some_and(|(_, bytes)| !bytes.is_empty()))
                    && ["harness-theme.js", "work-artifacts.js", "work-memory.js"]
                        .iter()
                        .all(
                            |name| gateway::asset(name).is_some_and(|(_, bytes)| !bytes.is_empty())
                        ),
                "Missing embedded client resources"
            );
            memory::selftest(&root)?;
            if check == "selftest" {
                engine::selftest().await?;
            } else {
                engine::contract::Package::load()?;
            }
            println!(
                "EvonWork Rust core {} storage and assets OK",
                env!("CARGO_PKG_VERSION")
            );
            return Ok(std::process::ExitCode::SUCCESS);
        }
        _ => anyhow::bail!(
            "Expected selftest, core-selftest, grade TASK, service ACTION, serve or console [--port PORT] [--desktop]"
        ),
    }
    let mut port = 18768u16;
    let mut desktop = false;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--desktop" => desktop = true,
            "--port" => port = args.next().context("Missing port")?.parse()?,
            "--no-browser" => {}
            _ => anyhow::bail!("Unsupported console option"),
        }
    }
    let owner = desktop && env::var("EVONWORK_WINDOW_LIFELINE_FD").is_ok();
    if owner {
        ensure!(
            env::var("EVONWORK_WINDOW_LIFELINE_FD")? == "0",
            "Expected the desktop parent pipe"
        );
    }
    let root = state::home()?;
    let endpoint = upstream::Endpoint::load(&root, &Store::open(&root)?)?;
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).await?;
    let port = listener.local_addr()?.port();
    let host = Arc::new(Host {
        desktop_owner: owner,
        engine: Default::default(),
        updates: engine::updates::Updates::new(desktop),
        work: work::Work::default(),
        root,
        port,
        admin: token::<36>(),
        menu: token::<32>(),
        tickets: Mutex::default(),
        sessions: Mutex::default(),
        upstream: std::sync::RwLock::new(endpoint),
        client: upstream::client()?,
    });
    let mut instance = tempfile::NamedTempFile::new_in(&host.root)?;
    write!(instance, "{}", json!({"credential":host.admin}))?;
    let file = host.root.join(format!("console-{port}.json"));
    instance.persist(&file)?;
    let term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let app = Router::new().fallback(serve).with_state(host.clone());
    if desktop {
        println!(
            "{}",
            json!({"launch_url":host.launch(),"menu_key":host.menu})
        );
    } else {
        println!("Open Studio at {}", host.launch());
    }
    std::io::stdout().flush()?;
    if host.updates.available() {
        let h = host.clone();
        tokio::task::spawn_blocking(move || {
            if let Ok(db) = Store::open(&h.root) {
                let url = h.upstream.read().unwrap().url.clone();
                let _ = h.updates.configure(&db, &h.root, &url, None);
            }
        });
    }
    let result = tokio::select! { r=axum::serve(listener,app)=>r,_=shutdown(owner,term)=>Ok(())};
    host.engine.shutdown().await;
    host.work.close().await;
    std::fs::remove_file(file)?;
    result?;
    Ok(std::process::ExitCode::SUCCESS)
}
