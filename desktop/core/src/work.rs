//! Own one Work process and gateway per desktop host. Never expose the Harness login to a webview.
use crate::gateway::Gateway;
use crate::*;
use std::{
    fs::{self, File},
    os::unix::fs::{symlink, DirBuilderExt, OpenOptionsExt},
    path::Path,
    process::Stdio,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    sync::watch,
    time::timeout,
};

// Time only the critical path. Never include child output, login URLs or paths.
struct StartupTrace(Option<std::time::Instant>);
impl StartupTrace {
    fn start() -> Self {
        Self(
            (env::var("EVONWORK_TRACE_STARTUP").as_deref() == Ok("1"))
                .then(std::time::Instant::now),
        )
    }
    fn mark(&self, stage: &'static str) {
        if let Some(start) = self.0 {
            eprintln!("work_startup {stage} {}us", start.elapsed().as_micros());
        }
    }
}

#[derive(Default)]
struct Status {
    active: Option<Arc<Gateway>>,
    error: &'static str,
    starting: bool,
    stop: Option<watch::Sender<bool>>,
}
#[derive(Default)]
pub struct Work {
    state: Mutex<Status>,
    changed: tokio::sync::Notify,
}

fn runtime() -> Option<PathBuf> {
    let exe = crate::host_path().ok()?.parent()?.join("harness/evonbot");
    let file = if cfg!(debug_assertions) {
        env::var_os("EVONINFER_BOT_RUNTIME")
            .map(PathBuf::from)
            .unwrap_or(exe)
    } else {
        exe
    };
    (file.is_absolute() && file.is_file()).then_some(file)
}
// Office skills invoke python3 by name. Prefer the application extension
// over system tools, without making it a dependency of the Work process.
fn work_bins(cmd: &Path) -> Vec<PathBuf> {
    let harness = cmd.parent().unwrap();
    let mut paths = vec![harness.join("bin")];
    if let Some(resources) = harness.parent() {
        let bin = resources.join("local-engine/python/bin");
        let python = bin.join("python3.12");
        if python.is_file()
            && python.canonicalize().ok().as_ref() == Some(&python)
            && bin.join("python3").canonicalize().ok().as_ref() == Some(&python)
        {
            paths.push(bin);
        }
    }
    paths.extend([PathBuf::from("/usr/bin"), PathBuf::from("/bin")]);
    paths
}

#[test]
fn office_extension_precedes_system_tools_only_in_its_bundle() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().canonicalize().unwrap();
    let cmd = root.join("harness/evonbot");
    let bin = root.join("local-engine/python/bin");
    let default = work_bins(&cmd);
    assert_eq!(default[1], Path::new("/usr/bin"));
    fs::create_dir_all(&bin).unwrap();
    File::create(bin.join("python3.12")).unwrap();
    symlink("python3.12", bin.join("python3")).unwrap();
    let paths = work_bins(&cmd);
    assert_eq!(paths[0], root.join("harness/bin"));
    assert_eq!(paths[1], bin);
    assert_eq!(paths[2..], default[1..]);
    fs::remove_file(bin.join("python3")).unwrap();
    symlink("/bin/sh", bin.join("python3")).unwrap();
    assert_eq!(work_bins(&cmd), default);
}

fn capabilities(cmd: &Path) -> (bool, bool) {
    let dir = cmd.parent().unwrap().join("node/node_modules");
    let mac = cfg!(all(target_os = "macos", target_arch = "aarch64"));
    (
        mac && dir.join("@evoninfer/work-browser/bin/lightpanda").is_file(),
        mac && dir
            .join("@deepseek-ai/dsh-cua/lib/work-computer.js")
            .is_file(),
    )
}
fn folder(path: &Path) -> Result<()> {
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(path)?;
    ensure!(fs::symlink_metadata(path)?.is_dir(), "Expected Work folder");
    Ok(())
}
fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(data)?;
    tmp.persist(path)?;
    Ok(())
}
fn profile(g: &Gateway, documents: &Path, disk: bool) -> Result<Value> {
    fn configure(v: &mut Value, g: &Gateway) {
        match v {
            Value::Array(items) => {
                for item in items {
                    configure(item, g)
                }
            }
            Value::Object(obj) => {
                if obj.contains_key("headroomTokens") {
                    obj.insert(
                        "headroomTokens".into(),
                        json!(2048.min(g.context / 16).min((g.context - g.maximum) / 4)),
                    );
                    obj.insert("maxTokens".into(), json!(2048.min(g.maximum)));
                }
                if obj.contains_key("contextWindow") {
                    obj.insert("contextWindow".into(), json!(g.context));
                    obj.insert("maxTokens".into(), json!(g.maximum));
                }
                if obj.contains_key("baseURL") {
                    obj.insert(
                        "baseURL".into(),
                        json!(format!("http://127.0.0.1:{}/_model/v1", g.port)),
                    );
                }
                for value in obj.values_mut() {
                    configure(value, g)
                }
            }
            Value::String(s) if s == "qwen4-35b-a3b" => *s = g.model.clone(),
            _ => {}
        }
    }
    let mut overlay: Value = serde_json::from_str(include_str!("work-profile.json"))?;
    configure(&mut overlay, g);
    overlay[1]["insert"][0]["config"]["localMemory"] = json!(g.local_qwen());
    let items = overlay.as_array_mut().context("Missing profile")?;
    for item in &mut *items {
        match item["id"].as_str() {
            Some("workspace-controller") => item["config"]["documentsDirectory"] = json!(documents),
            Some("session-title-llm") => {
                item["config"]["maxOutputTokens"] = json!(128.min(g.maximum));
                if !disk && !g.local_qwen() {
                    item.as_object_mut().unwrap().remove("disabled");
                }
            }
            _ => {}
        }
    }
    if g.model == "qwen4-35b-a3b" && g.context < 32768 {
        items.push(json!({"id":"agent-preset-registry","config":{"default":"evon-essentials"}}));
    }
    Ok(overlay)
}
struct Workspace {
    _lease: File,
    library: library::Library,
    root: PathBuf,
    work: PathBuf,
}
impl Workspace {
    fn prepare(base: &Path, requested: &str, library: library::Library) -> Result<Self> {
        let root = base.join("work");
        folder(&root)?;
        let lease = File::options()
            .create(true)
            .append(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(root.join("owner.lock"))?;
        lease.try_lock()?;
        let work = if requested.trim().is_empty() {
            let dir = root.join("workspace");
            folder(&dir)?;
            dir
        } else {
            let path = PathBuf::from(requested);
            ensure!(
                path.is_absolute() && path.is_dir(),
                "Select an existing folder"
            );
            path.canonicalize()?
        };
        let home = library.home.clone();
        folder(&home)?;
        let plugins = home.join("profiles/web/node_modules/@evoninfer");
        folder(&plugins)?;
        let plugin = plugins.join("evonbot-ui");
        if plugin.is_symlink() {
            fs::remove_file(&plugin)?;
        }
        folder(&plugin)?;
        for (name, bytes) in [
            (
                "index.js",
                include_bytes!("../../../src/evoninfer/evonbot_ui/index.js").as_slice(),
            ),
            (
                "client.js",
                include_bytes!("../../../src/evoninfer/evonbot_ui/client.js").as_slice(),
            ),
            (
                "package.json",
                include_bytes!("../../../src/evoninfer/evonbot_ui/package.json").as_slice(),
            ),
        ] {
            let path = plugin.join(name);
            if path.is_symlink() || fs::read(&path).ok().as_deref() != Some(bytes) {
                write_private(&path, bytes)?;
            }
        }
        let docs = root.join("documents/deepseek-harness");
        folder(&docs)?;
        let link = docs.join("default-workspace");
        if link.is_symlink() {
            ensure!(link.canonicalize()? == work, "Workspace changed");
        } else {
            symlink(&work, &link)?;
        }
        Ok(Self {
            _lease: lease,
            library,
            root,
            work,
        })
    }
    async fn launch(
        &self,
        g: &Gateway,
        cmd: &Path,
        disk: bool,
        trace: &StartupTrace,
    ) -> Result<Child> {
        let patch = self.root.join("evoninfer-model.json");
        write_private(
            &patch,
            &serde_json::to_vec(&profile(g, &self.root.join("documents"), disk)?)?,
        )?;
        let (browser, computer) = capabilities(cmd);
        let mut paths = work_bins(cmd);
        paths.extend(
            env::split_paths(&env::var_os("PATH").unwrap_or_default()).filter(|p| p.is_absolute()),
        );
        let mut command = Command::new("/bin/sh");
        command.env_clear();
        for k in ["HOME", "TMPDIR", "USER", "LOGNAME"] {
            if let Some(val) = env::var_os(k) {
                command.env(k, val);
            }
        }
        // This pipe's EOF also reaps the process group when the desktop host is killed.
        let mut child = command
            .arg("-c")
            .arg(include_str!("../../../src/evoninfer/bot-owner.sh"))
            .arg("work-owner")
            .arg(cmd)
            .args(["--profile", "web", "--patch"])
            .arg(patch)
            .args(["--no-open", "--host", "127.0.0.1", "--port", "0"])
            .process_group(0)
            .env("PATH", env::join_paths(paths)?)
            .env("DSH_HOME", &self.library.home)
            .env("LANG", "en_US.UTF-8")
            .env("DSH_PERMISSION_MODE", "workspace-write")
            .env(
                "EVONWORK_BROWSER_AVAILABLE",
                if browser { "1" } else { "0" },
            )
            .env(
                "EVONWORK_COMPUTER_AVAILABLE",
                if computer { "1" } else { "0" },
            )
            .env("EVONWORK_SITE_POLICY", self.root.join("allowed-sites.json"))
            .env("EVONINFER_BOT_MODEL_TOKEN", &g.model_token)
            .current_dir(&self.work)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        trace.mark("spawned");
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let pattern = regex::Regex::new(r"http://127\.0\.0\.1:(\d+)/\?token=([A-Za-z0-9_%.-]+)")?;
        let streams: [Box<dyn tokio::io::AsyncRead + Unpin + Send>; 2] = [
            Box::new(child.stdout.take().unwrap()),
            Box::new(child.stderr.take().unwrap()),
        ];
        for pipe in streams {
            let tx = tx.clone();
            let pattern = pattern.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(pipe).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    if let Some(m) = pattern.find(&line) {
                        let _ = tx.try_send(m.as_str().to_owned());
                    }
                }
            });
        }
        drop(tx);
        let launch = timeout(Duration::from_secs(45), rx.recv())
            .await?
            .context("No Work login")?;
        trace.mark("login_available");
        g.login(&launch).await?;
        trace.mark("authenticated");
        Ok(child)
    }
}
async fn run(
    h: Arc<Host>,
    cmd: PathBuf,
    requested: String,
    mut stop: watch::Receiver<bool>,
) -> Result<()> {
    let trace = StartupTrace::start();
    let e = h.upstream.read().unwrap().clone();
    let root = h.root.clone();
    let prepare = async move {
        folder(&root.join("work"))?;
        let library = library::Library::load(&root).await?;
        tokio::task::spawn_blocking(move || Workspace::prepare(&root, &requested, library)).await?
    };
    let (models, diagnostics, workspace) = tokio::select! {
        _=stop.changed()=>return Ok(()),
        joined=async{tokio::join!(e.read(&h.client,"/v1/models"),e.read(&h.client,"/nano/diagnostics"),prepare)}=>joined,
    };
    let workspace = workspace?;
    trace.mark("prepared");
    let models = models?;
    let model = &models["data"][0];
    let diagnostics = diagnostics.unwrap_or_default();
    let p = &diagnostics["engine_profile"];
    let listener = TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).await?;
    let mut gateway = Gateway::new(&h, e, listener.local_addr()?.port(), model, p)?;
    if diagnostics["agent_prefix"]["enabled"] == true {
        gateway.bind_prefix(&workspace.work)?;
    }
    gateway.library = workspace.library.clone();
    let g = Arc::new(gateway);
    let mut child = tokio::select! {
        _=stop.changed()=>return Ok(()),
        child=workspace.launch(&g,&cmd,p["disk_backed"]==true,&trace)=>child?,
    };
    // Child::wait closes piped stdin. Keep the owner lease until explicit shutdown.
    let lifeline = child.stdin.take();
    Store::open(&h.root)?.set("work_start_folder", &json!(workspace.work))?;
    {
        let mut s = h.work.state.lock().unwrap();
        s.starting = false;
        s.active = Some(g.clone());
    }
    trace.mark("ready");
    h.work.changed.notify_waiters();
    tokio::select! {
        _=stop.changed()=>{},
        _=child.wait()=>anyhow::bail!("Work process ended"),
        _=g.serve(listener)=>anyhow::bail!("Work gateway ended")
    }
    drop(lifeline);
    if timeout(Duration::from_secs(3), child.wait()).await.is_err() {
        let _ = child.kill().await;
    }
    Ok(())
}
impl Work {
    fn start(&self, h: Arc<Host>, requested: String) -> Result<(), Fault> {
        let cmd = runtime().ok_or(Fault(
            StatusCode::SERVICE_UNAVAILABLE,
            "Work runtime unavailable",
        ))?;
        let mut s = self.state.lock().unwrap();
        if s.starting || s.active.is_some() {
            return Ok(());
        }
        let (tx, rx) = watch::channel(false);
        s.starting = true;
        s.stop = Some(tx);
        s.error = "";
        tokio::spawn(async move {
            let result = run(h.clone(), cmd, requested, rx).await;
            let mut s = h.work.state.lock().unwrap();
            s.starting = false;
            s.active = None;
            s.stop = None;
            if result.is_err() {
                s.error = "Could not open Work. Check the model connection and workspace folder.";
            }
            h.work.changed.notify_waiters();
        });
        Ok(())
    }
    pub async fn close(&self) {
        let stop = self.state.lock().unwrap().stop.clone();
        if let Some(stop) = stop {
            let _ = stop.send(true);
            let _ = timeout(Duration::from_secs(4), async {
                loop {
                    let finished = self.changed.notified();
                    tokio::pin!(finished);
                    finished.as_mut().enable();
                    if self.state.lock().unwrap().stop.is_none() {
                        break;
                    }
                    finished.await;
                }
            })
            .await;
        }
    }
}
pub async fn handle(h: Arc<Host>, req: Request) -> Reply {
    let route = req.uri().path().to_owned();
    match (req.method().as_str(), route.as_str()) {
        ("GET" | "POST", "/api/bot/storage") => {
            let v = if req.method() == Method::POST {
                read_json(req, 1024).await?
            } else {
                json!({})
            };
            let active = h
                .work
                .state
                .lock()
                .unwrap()
                .active
                .as_ref()
                .map(|g| g.library.id.clone());
            return ok(library::configure(&h.root, active, v)
                .await
                .map_err(|_| bad("Check the chat library and disk encryption."))?);
        }
        ("GET" | "POST", "/api/bot/sites") => return access::sites(h.root.clone(), req).await,
        ("POST", "/api/bot/mac-permission") => {
            let cmd = runtime()
                .filter(|cmd| capabilities(cmd).1)
                .ok_or_else(upstream::unavailable)?;
            return access::mac(&cmd, read_json(req, 1024).await?).await;
        }
        ("GET", "/bot/frame") => {
            let g = h
                .work
                .state
                .lock()
                .unwrap()
                .active
                .clone()
                .ok_or_else(upstream::unavailable)?;
            return g.frame(req.headers());
        }
        ("POST", "/api/bot/start" | "/api/bot/reconnect") => {
            let body = read_json(req, 8192).await?;
            let requested = body
                .get("workspace")
                .map_or(Some(""), Value::as_str)
                .filter(|s| s.len() <= 4096 && !s.contains('\0'))
                .ok_or_else(|| bad("Invalid workspace"))?
                .to_owned();
            if route.ends_with("/reconnect") {
                h.work.close().await;
            }
            h.work.start(h.clone(), requested)?;
        }
        ("GET", "/api/bot/ready") => {
            let changed = h.work.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let starting = h.work.state.lock().unwrap().starting;
            if starting {
                let _ = timeout(Duration::from_secs(2), changed).await;
            }
        }
        ("GET", "/api/bot") => {}
        ("POST", "/api/bot/recording") => {
            let enabled = read_json(req, 1024).await?["enabled"]
                .as_bool()
                .ok_or_else(|| bad("Invalid recording setting"))?;
            let state = h.clone();
            h.db(move |db| {
                db.set("bot_record_activity", &json!(enabled))?;
                if let Some(g) = &state.work.state.lock().unwrap().active {
                    g.record(enabled);
                }
                ok(Value::Null)
            })
            .await?;
        }
        _ => return Err(Fault(StatusCode::NOT_FOUND, "Unknown Work endpoint")),
    }
    let state = h.clone();
    h.db(move|db|{
        let cmd=runtime();
        let (browser,computer)=cmd.as_deref().map(capabilities).unwrap_or_default();
        let s=state.work.state.lock().unwrap();
        let g=s.active.as_ref();
        let conflict=g.is_some_and(|g|!g.current());
        ok(json!({"available":cmd.is_some(),"browser_plugin":browser,"computer_plugin":computer,"version":"0.2.2rc2","starting":s.starting,"ready":g.is_some()&&!conflict,"update_required":false,"conflict":conflict,"error":s.error,"workspace":db.get("work_start_folder",json!(""))?,"recording":db.get("bot_record_activity",json!(true))?,"calls":g.map(|g|g.calls()).unwrap_or_default(),"model":g.map(|g|&g.model),"instance":g.map(|g|&g.instance)}))
    }).await
}
