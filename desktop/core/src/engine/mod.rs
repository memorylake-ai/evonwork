//! Own a single verified IQ1 service. The console never adopts or kills another process.
mod admission;
pub(crate) mod background;
mod budget;
#[cfg(target_os = "macos")]
pub(crate) use budget::resident;
mod check;
pub(crate) mod contract;
mod download;
mod install;
pub(crate) mod profiles;
pub(crate) mod reports;
mod responses;
pub(crate) mod serve;
mod service;
pub(crate) mod setup;
pub(crate) mod startup;
mod structured;
pub(crate) mod switching;
mod traces;
pub(crate) mod updates;
mod usage;
mod worker;
use crate::*;
use contract::{MODEL, RELEASE, TAG};
use service::Service;
use tokio::sync::Mutex as AsyncMutex;
use upstream::Endpoint;

struct Running {
    service: Arc<Service>,
    listener: std::net::TcpListener,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
}
impl Running {
    fn start(listener: std::net::TcpListener, service: Arc<Service>) -> Result<Self> {
        let socket = TcpListener::from_std(listener.try_clone()?)?;
        let router = service.router();
        let task = tokio::spawn(async move { axum::serve(socket, router).await });
        Ok(Self {
            listener,
            task,
            service,
        })
    }
    async fn close(self) -> Result<()> {
        self.task.abort();
        let _ = self.task.await;
        self.service.close().await
    }
}

#[derive(Default)]
pub struct Manager {
    // Remains absent until desktop Start and recovery can own the login lifecycle.
    login: Option<Arc<background::Job>>,
    login_wait: Mutex<Option<String>>,
    current: Arc<AsyncMutex<Option<Running>>>,
    setup: Mutex<Option<Value>>,
    cancel: tokio::sync::Notify,
    progress: Mutex<Option<Value>>,
    shutting_down: std::sync::atomic::AtomicBool,
}
impl Manager {
    pub fn progress(&self) -> Option<Value> {
        self.progress.lock().unwrap().clone()
    }
    fn stage(&self, stage: &str) {
        if let Some(v) = self.progress.lock().unwrap().as_mut() {
            v["stage"] = json!(stage)
        }
    }
    fn interrupt(&self) {
        self.shutting_down
            .store(true, std::sync::atomic::Ordering::Release);
        self.cancel.notify_one();
    }
    pub async fn shutdown(&self) {
        self.interrupt();
        if let Some(live) = self.current.lock().await.take() {
            let _ = live.close().await;
        }
    }
}

fn conflict(msg: &'static str) -> Fault {
    Fault(StatusCode::CONFLICT, msg)
}
fn plan(
    root: &std::path::Path,
    choice: &Value,
    p: Value,
    ram: u64,
) -> Result<(PathBuf, Value), Fault> {
    if choice["variant"] != "GGUF UD-IQ1_S"
        || choice["weight_release"] != RELEASE
        || choice["draft"] != false
        || choice["kernel"] != "auto"
        || choice["intent"] != "serve"
    {
        return Err(bad(startup::PROFILE));
    }
    let p = lts_profile(p, ram)?;
    let library = choice["library"]
        .as_str()
        .ok_or_else(|| bad("Missing model library"))?;
    let base = if library.is_empty() {
        root.join("models")
    } else {
        let path = PathBuf::from(library);
        if !path.is_absolute() {
            return Err(bad("Use an absolute library path"));
        }
        path.join("evoninfer-models")
    };
    Ok((base.join("evon-weights").join(RELEASE), p))
}

fn lts_profile(mut p: Value, ram: u64) -> Result<Value, Fault> {
    if p["slots"] != 1
        || !p["context"]
            .as_u64()
            .is_some_and(|n| (128..=65536).contains(&n))
    {
        return Err(bad(startup::LIMITS));
    }
    let total = p["total_mib"]
        .as_u64()
        .filter(|n| *n > 0)
        .map(|n| n << 20)
        .unwrap_or(ram / 4 * 3);
    let metal = p["metal_limit_mib"]
        .as_u64()
        .filter(|n| *n > 0)
        .map(|n| n << 20)
        .unwrap_or(total);
    if ram < 16 << 30 || total.min(metal) < 12 << 30 || ram.saturating_sub(total) < 4 << 30 {
        return Err(bad(startup::BUDGET));
    }
    let runtime = json!({"engine_provider":"evonmaxinfer","engine_version":TAG,"kernel":"EvonMaxInfer Metal",
        "dflash":false,"agent_profile":"default","disk_backed":true,"engine_limit_bytes":budget::LIMIT,"gguf_variant":"GGUF UD-IQ1_S",
        "weight_release":RELEASE,"persistent_prefix":true,"ttft_presets":["evonwork"]});
    p.as_object_mut()
        .unwrap()
        .extend(runtime.as_object().unwrap().clone());
    Ok(p)
}

// An authenticated console operation, never a request to the selected URL.
// Keep the lifecycle lease through publication so a replacement worker cannot
// inherit the previous key. The private worker has its own unrelated secret.
pub(crate) fn rotate_key(h: &Host, db: &Store, e: &Endpoint, body: &Value) -> Reply {
    if env::var_os("EVONINFER_API_KEY").is_some() || settings::local_endpoint(db)? != e.url {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Select the local file-managed owner connection first",
        ));
    }
    let next = body["key"].as_str().unwrap_or_default();
    if !body.as_object().is_some_and(|o| o.len() == 1)
        || !state::valid_secret(next)
        || next.starts_with("evk_")
        || equal(next, &e.key)
    {
        return Err(bad(
            "Choose a different owner key with 16 to 256 visible ASCII characters. The evk_ prefix is for application keys.",
        ));
    }
    let current = h
        .engine
        .current
        .try_lock()
        .map_err(|_| conflict("Server operation already in progress"))?;
    if h.engine
        .shutting_down
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(conflict("Console closing"));
    }
    // A second host may own this port. Never claim to have rotated its key.
    let _offline = if let Some(running) = current.as_ref() {
        if !running.service.owns_endpoint(e) {
            return Err(conflict("Reconnect to the running local server"));
        }
        None
    } else {
        let port = e
            .url
            .strip_prefix("http://127.0.0.1:")
            .and_then(|s| s.strip_suffix("/v1"))
            .and_then(|s| s.parse::<u16>().ok())
            .filter(|p| *p != 0)
            .ok_or_else(|| bad("Select the local EvonWork server first"))?;
        Some(
            std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).map_err(|_| {
                conflict(
                    "Another server is using this port. Change its key in the app that started it.",
                )
            })?,
        )
    };
    let path = h.root.join("api.key");
    let mut draft = tempfile::NamedTempFile::new_in(&h.root).map_err(anyhow::Error::from)?;
    writeln!(draft, "{next}").map_err(anyhow::Error::from)?;
    draft.as_file().sync_all().map_err(anyhow::Error::from)?;
    let mut selected = h.upstream.write().unwrap();
    if selected.url != e.url
        || !equal(&selected.key, &e.key)
        || !equal(&state::read_secret(&path)?, &e.key)
    {
        return Err(conflict("Owner connection changed. Reconnect and retry."));
    }
    let mut owner = current.as_ref().map(|r| r.service.owner.lock().unwrap());
    draft
        .persist(path)
        .map_err(|_| conflict("Could not save the owner key"))?;
    if let Some(key) = owner.as_mut() {
        **key = next.to_owned();
    }
    selected.key = next.to_owned();
    ok(json!({"changed":true}))
}

fn snapshot(h: &Host, e: &Endpoint) -> Result<(Value, Value, u64), Fault> {
    let db = Store::open(&h.root)?;
    if settings::local_endpoint(&db)? != e.url
        || !equal(&state::secret(&h.root, "api.key")?, &e.key)
    {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Select the local owner connection first",
        ));
    }
    let (profile, rev) = settings::desired(&db)?;
    let ready = db.get("setup_last_ready", Value::Null)?;
    Ok((ready, profile, rev))
}

pub async fn action(h: Arc<Host>, endpoint: Endpoint, path: &str, body: Value) -> Reply {
    let op = match (path, body["action"].as_str()) {
        ("/api/engine/start", _) | ("/api/local-server", Some("start")) => "start",
        ("/api/engine/restart", _) => "restart",
        ("/api/local-server", Some("stop")) => "stop",
        _ => return Err(bad("Choose Start or Stop")),
    };
    // An HTTP disconnect must not drop the replacement after the old worker stops.
    tokio::spawn(async move {
        let mut current = h
            .engine
            .current
            .try_lock()
            .map_err(|_| conflict("Server operation already in progress"))?;
        if h.engine
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
        {
            return Err(conflict("Console closing"));
        }
        *h.engine.progress.lock().unwrap() = Some(
            json!({"state":"starting","restarting":op=="restart","started":state::now()/1000,
            "stage":if op=="stop"{"Stopping engine"}else{"Checking profile"}}),
        );
        let result = transition(
            &h,
            &mut current,
            &endpoint,
            op,
            &body,
            worker::Prepared::new,
        )
        .await;
        *h.engine.progress.lock().unwrap() = None;
        result
    })
    .await
    .map_err(|_| upstream::unavailable())?
}

fn reviewed(db: &Store, ready: &Value) -> Result<bool, Fault> {
    let library = db.get("model_profiles_v1", json!({}))?;
    if !ready["choice"].is_object()
        || ready["launch_fingerprint"]
            .as_str()
            .is_none_or(str::is_empty)
        || (!library["default"].is_null()
            && (library["default"] != ready["profile_id"]
                || !library["items"].as_array().is_some_and(|items| {
                    items.iter().any(|item| {
                        item["id"] == library["default"]
                            && item["choice"] == ready["choice"]
                            && item["verified"]["fingerprint"] == ready["launch_fingerprint"]
                    })
                })))
    {
        return Ok(false);
    }
    Ok(true)
}

async fn transition(
    h: &Arc<Host>,
    current: &mut Option<Running>,
    endpoint: &Endpoint,
    op: &str,
    body: &Value,
    prepare: impl AsyncFn(&std::path::Path, PathBuf) -> Result<worker::Prepared>,
) -> Reply {
    if !same_endpoint(h, endpoint) {
        return Err(conflict("Connection changed"));
    }
    if op == "stop" && current.is_none() {
        if let Some(job) = &h.engine.login {
            return background::stop::desktop(
                h,
                job.clone(),
                endpoint.clone(),
                body["runtime_id"].clone(),
            )
            .await;
        }
    }
    let (ready, settings, revision) = snapshot(h, endpoint)?;
    if let Some(id) = body.get("retry_switch") {
        if op != "start" || current.is_some() || !id.is_string() {
            return Err(conflict(startup::CHANGED));
        }
        let job = h
            .engine
            .login
            .as_ref()
            .ok_or_else(|| conflict(startup::CHANGED))?;
        return background::quick::start(
            h,
            job.clone(),
            endpoint.clone(),
            ready,
            revision,
            background::quick::Action::Retry(id.clone()),
        )
        .await;
    }
    if let Some(old) = current {
        if op == "start" && !old.service.worker.lock().await.available() {
            current.take().unwrap().close().await?;
        }
    }
    let setup = op == "setup";
    if setup {
        let owned = match current.as_ref() {
            Some(live) => Some(live.service.id.clone()),
            None => switching::background_id(h, &Store::open(&h.root)?, endpoint),
        };
        if body["switch_runtime"] != json!(owned)
            || body["settings_revision"] != revision
            || h.engine.interrupted()
        {
            return Err(conflict("Refresh the profile before starting."));
        }
    } else if op == "start" {
        if current.is_some() {
            return Err(conflict("The local server is already running"));
        }
        let db = Store::open(&h.root)?;
        if !reviewed(&db, &ready)? {
            return ok(json!({"review_required":true}));
        }
        if let Some(job) = &h.engine.login {
            if db.get("background_enabled", json!(false))? == true {
                drop(db);
                return background::quick::start(
                    h,
                    job.clone(),
                    endpoint.clone(),
                    ready,
                    revision,
                    background::quick::Action::Start,
                )
                .await;
            }
        }
    } else if let ("restart", None, Some(job)) = (op, current.as_ref(), &h.engine.login) {
        if body["revision"] != revision {
            return Err(conflict(startup::STALE));
        }
        return background::quick::start(
            h,
            job.clone(),
            endpoint.clone(),
            ready,
            revision,
            background::quick::Action::Restart(body["runtime_id"].clone()),
        )
        .await;
    } else {
        let old = current
            .as_ref()
            .ok_or_else(|| conflict("No local server owned by this console"))?;
        if body["runtime_id"] != old.service.id {
            return Err(conflict(startup::CHANGED));
        }
        if op == "stop" {
            if !old.service.gate.pause() {
                return Err(conflict(startup::ACTIVE));
            }
            h.work.close().await;
            current.take().unwrap().close().await?;
            *h.engine.setup.lock().unwrap() = None;
            return ok(json!({"stopped":true}));
        }
        if body["revision"] != revision {
            return Err(conflict(startup::STALE));
        }
    }
    if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        return Err(bad("Local IQ1 requires Apple silicon"));
    }
    let selected = if setup { body } else { &ready };
    let mut desired = settings.clone();
    if setup {
        settings::apply_choice(&mut desired, &selected["choice"]);
    }
    let (path, profile) = plan(
        &h.root,
        &selected["choice"],
        desired,
        settings::physical_bytes(),
    )?;
    if setup && current.is_none() {
        if let Some(job) = &h.engine.login {
            if Store::open(&h.root)?.get("background_enabled", json!(false))? == true {
                return background::trial::start(
                    h,
                    job.clone(),
                    endpoint.clone(),
                    body.clone(),
                    ready,
                )
                .await;
            }
        }
    }
    if setup && current.is_none() && body["switch_runtime"].is_string() {
        return Err(conflict(startup::CHANGED));
    }
    let port = profile["port"].as_u64().unwrap() as u16;
    let target = Endpoint::new(&format!("http://127.0.0.1:{port}/v1"), endpoint.key.clone())?;
    let listener = match current.as_ref() {
        Some(old)
            if old
                .listener
                .local_addr()
                .map_err(anyhow::Error::from)?
                .port()
                == port =>
        {
            old.listener.try_clone()
        }
        _ => std::net::TcpListener::bind(("127.0.0.1", port)),
    }
    .map_err(|err| match err.kind() {
        std::io::ErrorKind::AddrInUse => conflict(startup::PORT_BUSY),
        _ => conflict("Could not reserve the local API address. Check Settings."),
    })?;
    listener
        .set_nonblocking(true)
        .map_err(anyhow::Error::from)?;
    h.engine.stage("Verifying the engine and both IQ1 shards");
    let prepared = prepare(&h.root, path).await.map_err(|_| {
        bad("Could not verify the bundled engine or installed IQ1 weights. Check Model setup.")
    })?;
    if snapshot(h, endpoint)? != (ready.clone(), settings.clone(), revision)
        || !same_endpoint(h, endpoint)
    {
        return Err(conflict("Configuration changed during verification"));
    }
    prepared.install.unchanged()?;
    if setup && h.engine.interrupted() {
        return Err(conflict("Setup stopped"));
    }
    let mut recovery = None;
    if let Some(old) = current.as_ref() {
        if setup {
            recovery = Some(switching::Recovery::capture(h, old, &ready, body, port).await?);
            let recheck = || -> Result<(), Fault> {
                if h.engine.interrupted()
                    || !same_endpoint(h, endpoint)
                    || snapshot(h, endpoint)? != (ready.clone(), settings, revision)
                {
                    return Err(conflict("Configuration changed before switching."));
                }
                setup::check_target(&Store::open(&h.root)?, body)?;
                prepared.install.unchanged()?;
                Ok(())
            };
            if let Err(err) = recheck() {
                old.service.gate.resume();
                return Err(err);
            }
        } else if !old.service.gate.pause() {
            return Err(conflict(startup::ACTIVE));
        }
        h.engine.stage("Stopping the current engine");
        h.work.close().await;
        current.take().unwrap().close().await?;
    }
    let outcome = async {
        h.engine.stage("Starting EvonMaxInfer and warming Work");
        let worker = prepared
            .launch(&h.client, &profile, setup.then_some(&h.engine))
            .await
            .map_err(|err| {
                if err.is::<worker::Unreaped>() {
                    return Fault(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        "Could not confirm the worker stopped.",
                    );
                }
                Fault(StatusCode::BAD_GATEWAY, startup::CHECK)
            })?;
        let service = Service::new(h, profile.clone(), worker, endpoint.key.clone(), port);
        // No generation can slip in between opening the socket and persisting its identity.
        ensure_paused(&service)?;
        let mut receipt = service.receipt(&target);
        if setup {
            receipt["profile_id"] = body["profile_id"].clone();
            let checks = tokio::select! {
                result=check::verify(h,&service)=>result,
                _=h.engine.cancelled()=>Err(conflict("Setup stopped")),
            };
            match checks {
                Ok(extra) => receipt
                    .as_object_mut()
                    .unwrap()
                    .extend(extra.as_object().unwrap().clone()),
                Err(error) => {
                    service.worker.lock().await.close().await?;
                    return Err(error);
                }
            }
        }
        let running = match Running::start(listener, service.clone()) {
            Ok(running) => running,
            Err(error) => {
                service.worker.lock().await.close().await?;
                return Err(error.into());
            }
        };
        let commit = || -> Result<(), Fault> {
            let mut guard = h.engine.setup.lock().unwrap();
            if h.engine
                .shutting_down
                .load(std::sync::atomic::Ordering::Acquire)
                || (setup && guard.as_ref().is_some_and(|job| job["pausing"] == true))
            {
                return Err(conflict("Setup stopped"));
            }
            prepared.install.unchanged()?;
            let record = publish(
                h,
                endpoint,
                target,
                revision,
                &ready,
                &receipt,
                setup.then_some(body),
            )?;
            if let Some(report) = record {
                *service.verified.lock().unwrap() = report["id"].as_str().map(str::to_owned);
                let Some(job) = guard.as_mut() else {
                    return Ok(());
                };
                setup::succeed(job, report, &receipt);
            } else {
                *guard = None;
            }
            Ok(())
        };
        if let Err(error) = commit() {
            running.close().await?;
            return Err(error);
        }
        service.gate.resume();
        *current = Some(running);
        ok(receipt)
    }
    .await;
    let failure = outcome.as_ref().err().map(|err| err.0);
    if let (Some(code), Some(restore)) = (failure, recovery) {
        // Internal errors include failed child cleanup. Never overlap two workers.
        if code != StatusCode::INTERNAL_SERVER_ERROR
            && !h
                .engine
                .shutting_down
                .load(std::sync::atomic::Ordering::Acquire)
        {
            h.engine.stage("Restoring previous profile");
            if let Some(job) = h.engine.setup.lock().unwrap().as_mut() {
                job["restoring"] = json!(true);
                job["stage"] = json!("Restoring previous profile");
            }
            let restored = restore.restore(h, endpoint, &prepared, &ready).await.ok();
            if let Some(job) = h.engine.setup.lock().unwrap().as_mut() {
                job["restoring"] = json!(false);
                job["restored"] = json!(restored.is_some());
            }
            *current = restored;
        }
    }
    outcome
}
fn ensure_paused(service: &Service) -> Result<(), Fault> {
    if !service.gate.pause() {
        return Err(conflict(startup::ACTIVE));
    }
    Ok(())
}
fn same_endpoint(h: &Host, endpoint: &Endpoint) -> bool {
    let current = h.upstream.read().unwrap();
    current.url == endpoint.url && equal(&current.key, &endpoint.key)
}
fn publish(
    h: &Host,
    endpoint: &Endpoint,
    target: Endpoint,
    revision: u64,
    previous: &Value,
    receipt: &Value,
    verified: Option<&Value>,
) -> Result<Option<Value>, Fault> {
    let db = Store::open(&h.root)?;
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)
        .map_err(anyhow::Error::from)?;
    let mut current = h.upstream.write().unwrap();
    if current.url != endpoint.url || !equal(&current.key, &endpoint.key) {
        return Err(conflict("Connection changed during startup"));
    }
    let mut saved = verified.unwrap_or(previous).clone();
    saved["endpoint"] = json!(target.url);
    saved["result"] = receipt.clone();
    saved["time"] = json!(state::now() / 1000);
    // Never mark edited settings as verified against an earlier launch fingerprint.
    if saved["settings_revision"] != revision {
        saved["settings_revision"] = Value::Null;
    }
    let (raw,rev,addr):(Option<String>,i64,Option<String>)=tx.query_row(
        "SELECT (SELECT value FROM settings WHERE key='setup_last_ready'),
          COALESCE((SELECT json_extract(value,'$.revision') FROM settings WHERE key='engine_preferences'),0),
          (SELECT value FROM settings WHERE key='local_endpoint')",
        [],|row| Ok((row.get(0)?,row.get(1)?,row.get(2)?))).map_err(anyhow::Error::from)?;
    let active = addr
        .as_deref()
        .map(serde_json::from_str::<String>)
        .transpose()
        .map_err(anyhow::Error::from)?;
    if raw
        .as_deref()
        .map(serde_json::from_str::<Value>)
        .transpose()
        .map_err(anyhow::Error::from)?
        .unwrap_or(Value::Null)
        != *previous
        || Some(revision) != u64::try_from(rev).ok()
        || active.as_deref().unwrap_or(upstream::LOCAL) != endpoint.url
    {
        return Err(conflict("Configuration changed during engine startup"));
    }
    let record = verified.map(|approved| reports::startup(approved, Ok(receipt)));
    if let Some(report) = &record {
        setup::mark_verified(&db, &saved)?;
        if receipt["profile"]["background_service"] == true {
            db.set(background::trial::KEY, &Value::Null)?;
        }
        reports::insert(&db, report)
            .map_err(|_| conflict("Could not save the startup report. Check available storage."))?;
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES('setup_last_ready',?)",
        [saved.to_string()],
    )
    .map_err(anyhow::Error::from)?;
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES('local_endpoint',?)",
        [json!(target.url).to_string()],
    )
    .map_err(anyhow::Error::from)?;
    tx.commit().map_err(anyhow::Error::from)?;
    *current = target;
    Ok(record)
}

pub async fn selftest() -> Result<()> {
    contract::Package::load()?;
    if !cfg!(debug_assertions) {
        worker::binary().await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
