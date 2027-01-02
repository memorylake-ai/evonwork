use super::*;
use std::os::unix::fs::{symlink, PermissionsExt};

const RAM: u64 = 16 << 30;
struct Fixture {
    _tmp: tempfile::TempDir,
    job: Arc<Job>,
    db: Store,
    port: u16,
}
impl Fixture {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let home = tmp.path().canonicalize()?.join("Test & User");
        let root = home.join("Private State");
        let dir = home.join("Test App.app/Contents/Resources");
        fs::create_dir_all(dir.join("local-engine"))?;
        fs::create_dir_all(&root)?;
        let host = dir.join("evoninfer-client-host");
        fs::write(&host, b"never execute")?;
        symlink(
            "../evoninfer-client-host",
            dir.join("local-engine/evoninfer"),
        )?;
        let mut job = Job::new(root.clone(), &home, &host)?;
        job.ctl = root.join("fake-control");
        fs::write(
            &job.ctl,
            r#"#!/bin/sh
cd "${0%/*}" || exit 1
printf '%s\n' "$*" >> calls
[ -z "$EVONINFER_API_KEY" ] || exit 64
case "$1" in
    print)
        [ ! -f unknown ] || exit 9
        [ -f loaded ] || exit 113
        /bin/cat identity
        if [ -f foreign ]; then echo "program = /other"; fi
        ;;
    bootstrap)
        [ -f "$3" ] || exit 1
        [ ! -f denied ] || exit 77
        [ ! -f lost ] || exit 0
        if [ -f restarted ]; then /bin/mv restarted identity || exit 1; fi
        : > loaded
        [ ! -f competing ] || exit 1
        ;;
    bootout)
        while [ -f hold ]; do /bin/sleep 0.05; done
        [ ! -f busy ] || exit 1
        /bin/rm loaded
        ;;
    *) exit 1;;
esac
"#,
        )?;
        fs::set_permissions(&job.ctl, fs::Permissions::from_mode(0o700))?;
        fs::write(
            root.join("identity"),
            format!(
                "path = {}\nprogram = {}\npid = {}\n",
                job.plist.display(),
                job.cli.display(),
                std::process::id()
            ),
        )?;
        let db = Store::open(&root)?;
        state::secret(&root, "api.key")?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        db.set(
            "local_endpoint",
            &json!(format!("http://127.0.0.1:{port}/v1")),
        )?;
        db.set(
            "engine_preferences",
            &json!({"revision":7,"profile":{"port":port}}),
        )?;
        let path = root.join("models/evon-weights").join(RELEASE);
        fs::create_dir_all(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        fs::write(path.join(install::MARKER), &job.package.marker)?;
        // Tiny length fixtures only. Never pass these files to a worker.
        for (name, size, _) in &mut job.package.files {
            *size = 2;
            fs::write(path.join(name), b"xx")?;
        }
        Ok(Self {
            _tmp: tmp,
            job: Arc::new(job),
            db,
            port,
        })
    }
    fn review(&self) -> Result<()> {
        let choice = json!({"intent":"serve","variant":"GGUF UD-IQ1_S","weight_release":RELEASE,
        "draft":false,"kernel":"auto","library":"","slots":1,"context":32768,"total_mib":0});
        self.db.set("setup_last_ready",&json!({"choice":choice,"profile_id":"a","launch_fingerprint":"verified","settings_revision":7}))?;
        self.db.set("model_profiles_v1",&json!({"default":"a","items":[{"id":"a","verified":{"fingerprint":"verified"},"choice":choice}]}))
    }
    fn calls(&self) -> String {
        fs::read_to_string(self.job.root.join("calls")).unwrap_or_default()
    }
}

#[tokio::test]
async fn registration_and_relogin_use_only_reviewed_local_resources() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    assert_eq!(
        j.manage("status", RAM).await?,
        json!({"loaded":false,"installed":false,"enabled":false,"pid":null})
    );
    let started = j.manage("start", RAM).await?;
    assert_eq!(
        started,
        json!({"loaded":true,"installed":true,"enabled":true,"pid":std::process::id()})
    );
    assert_eq!(j.manage("start", RAM).await?, started);
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    let data = fs::read(&j.plist)?;
    let spec: Value = plist::from_bytes(&data)?;
    assert_eq!(spec["ProgramArguments"], json!([j.cli, "service", "run"]));
    assert_eq!(
        spec["EnvironmentVariables"],
        json!({"EVONINFER_HOME":j.root})
    );
    assert_eq!(spec["KeepAlive"]["SuccessfulExit"], false);
    let xml = String::from_utf8(data)?;
    let key = state::read_secret(&j.root.join("api.key"))?;
    for forbidden in [key.as_str(), "python", "/bin/sh", "EVONINFER_API_KEY"] {
        assert!(!xml.contains(forbidden) && !f.calls().contains(forbidden));
    }
    let (dir, p, _) = j.login(RAM).await?;
    assert_eq!(dir, j.root.join("models/evon-weights").join(RELEASE));
    assert_eq!(p["port"], f.port);
    assert_eq!(p["context"], 32768);
    assert_eq!(p["ttft_presets"], json!(["evonwork"]));
    let (_, task) = f
        .listener(Endpoint::new(upstream::LOCAL, token::<32>())?)
        .await?;
    f.db.set(
        "engine_preferences",
        &json!({"revision":8,"profile":{"port":f.port}}),
    )?;
    assert!(j.login(RAM).await.is_err());
    assert!(j.manage("start", RAM).await.is_err());
    assert_eq!(
        j.manage("stop", RAM).await?,
        json!({"loaded":false,"installed":false,"enabled":true,"pid":null})
    );
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    assert!(!j.plist.exists());
    assert!(j.login(RAM).await.is_err());
    assert_eq!(j.manage("disable", RAM).await?["enabled"], false);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    Ok(())
}

#[tokio::test]
async fn failed_or_unconfirmed_registration_leaves_no_login_job() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    for reason in ["denied", "lost", "unknown"] {
        let path = j.root.join(reason);
        fs::write(&path, b"")?;
        assert!(j.manage("start", RAM).await.is_err());
        assert!(!j.plist.exists());
        assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
        fs::remove_file(path)?;
    }
    assert_eq!(f.calls().matches("bootstrap").count(), 2);
    assert!(!f.calls().contains("bootout"));
    Ok(())
}

#[tokio::test]
async fn foreign_or_unconfirmed_stop_preserves_job_and_preference() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    j.manage("start", RAM).await?;
    assert!(j.manage("stop", RAM).await.is_err());
    assert!(!f.calls().contains("bootout"));
    let (s, task) = f
        .listener(Endpoint::new(upstream::LOCAL, token::<32>())?)
        .await?;
    for reason in ["foreign", "busy"] {
        let path = j.root.join(reason);
        fs::write(&path, b"")?;
        assert!(j.manage("disable", RAM).await.is_err());
        assert_eq!(fs::read(&j.plist)?, j.definition);
        assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
        fs::remove_file(path)?;
    }
    wait_open(&s).await?;
    let original = fs::read(&j.plist)?;
    fs::write(&j.plist, b"foreign")?;
    assert!(j.manage("stop", RAM).await.is_err());
    assert_eq!(fs::read(&j.plist)?, b"foreign");
    assert_eq!(f.calls().matches("bootout").count(), 1);
    fs::write(&j.plist, original)?;
    j.manage("disable", RAM).await?;
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    Ok(())
}

#[tokio::test]
async fn missing_review_busy_port_and_symlinks_block_before_bootstrap() -> Result<()> {
    let f = Fixture::new()?;
    let j = &f.job;
    assert!(j.manage("start", RAM).await.is_err());
    f.review()?;
    let in_use = std::net::TcpListener::bind(("127.0.0.1", f.port))?;
    assert!(j.manage("start", RAM).await.is_err());
    drop(in_use);
    let lock = j.lock(false).await?;
    assert!(j.manage("start", RAM).await.is_err());
    drop(lock);
    j.directory(true)?;
    symlink(j.root.join("api.key"), &j.plist)?;
    assert!(j.manage("start", RAM).await.is_err());
    fs::remove_file(&j.plist)?;
    f.db.set("model_profiles_v1", &json!({"default":"b","items":[]}))?;
    assert!(j.manage("start", RAM).await.is_err());
    assert!(!f.calls().contains("bootstrap"));
    assert!(!j.plist.exists());
    Ok(())
}

#[tokio::test]
async fn cancelled_commit_unloads_only_new_registration() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    f.db.0.execute_batch("CREATE TRIGGER cancel_job BEFORE INSERT ON settings WHEN NEW.key='background_enabled' BEGIN SELECT RAISE(ABORT,'cancelled'); END;")?;
    for existing in [false, true] {
        if existing {
            fs::write(&j.plist, &j.definition)?;
        }
        assert!(j.manage("start", RAM).await.is_err());
        assert_eq!(j.plist.exists(), existing);
        assert!(!j.root.join("loaded").exists());
        assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
        assert_eq!(f.db.get("background_selection", Value::Null)?, Value::Null);
    }
    let calls = f.calls();
    let target = format!("bootout {}/{}", j.domain, j.label);
    assert_eq!(calls.lines().filter(|l| *l == target).count(), 2);
    let bootstrap = format!("bootstrap {} {}", j.domain, j.plist.display());
    assert_eq!(calls.lines().filter(|l| *l == bootstrap).count(), 2);
    Ok(())
}

impl Fixture {
    fn binding(&self) -> Result<service::Binding> {
        Ok(service::Binding::new(
            self.job.root.clone(),
            state::read_secret(&self.job.root.join("api.key"))?,
            self.port,
        ))
    }
    async fn running(
        &self,
        api: Endpoint,
    ) -> Result<(Arc<Service>, tokio::task::JoinHandle<Result<()>>)> {
        self.review()?;
        self.job.manage("start", RAM).await?;
        self.listener(api).await
    }
    async fn listener(
        &self,
        api: Endpoint,
    ) -> Result<(Arc<Service>, tokio::task::JoinHandle<Result<()>>)> {
        use tokio::signal::unix::{signal, SignalKind};
        let (_, mut profile, _) = self.job.login(RAM).await?;
        profile["background_service"] = json!(true);
        let socket = TcpListener::bind(("127.0.0.1", self.port)).await?;
        let binding = self.binding()?;
        let service = Service::bound(
            &binding,
            upstream::client()?,
            profile,
            worker::fixture(api).await,
            false,
        );
        let s = service.clone();
        let children = signal(SignalKind::child())?;
        let task = tokio::spawn(async move {
            let manager = Manager::default();
            stop::supervise(
                &binding,
                &manager,
                serve::listen(socket, s, &manager, children),
            )
            .await
        });
        tokio::time::timeout(Duration::from_secs(2), async {
            while self.db.get("background_runtime", Value::Null).unwrap()["runtime"] != service.id {
                tokio::task::yield_now().await;
            }
        })
        .await?;
        Ok((service, task))
    }
}

#[tokio::test]
async fn active_chat_survives_disable_and_idle_stop_closes_the_listener() -> Result<()> {
    use std::future::IntoFuture;
    use tokio::{sync::Notify, time::timeout};
    let f = Fixture::new()?;
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let arrived = Arc::new(Notify::new());
    let finish = Arc::new(Notify::new());
    let (seen, release) = (arrived.clone(), finish.clone());
    let router = Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(move || async move {
            seen.notify_one();
            release.notified().await;
            (
                [("content-type", "text/event-stream")],
                "data: {\"choices\":[{\"delta\":{\"content\":\"retained\"}}]}\n\ndata: [DONE]\n\n",
            )
        }),
    );
    let private = tokio::spawn(axum::serve(mock, router).into_future());
    let (s, task) = f.running(api).await?;
    let owner = Endpoint::new(
        &settings::local_endpoint(&f.db)?,
        state::read_secret(&f.job.root.join("api.key"))?,
    )?;
    let chat_request = owner
        .request(&upstream::client()?, Method::POST, "/v1/chat/completions")
        .json(&json!({"messages":[{"role":"user","content":"check"}],"stream":true}));
    let reply =
        tokio::spawn(async move { chat_request.send().await?.error_for_status()?.text().await });
    timeout(Duration::from_secs(3), arrived.notified()).await?;
    assert_eq!(s.gate.stats()["active_requests"], 1);
    let (status, body) = request(&desktop(&f, 0), ROUTE, Some(json!({"enabled":false}))).await;
    let refused = status == StatusCode::CONFLICT && body["error"]["message"] == startup::ACTIVE;
    let attempts = f.calls().matches("bootout").count();
    eprintln!("active=1 refused={refused} bootout={attempts}");
    finish.notify_one();
    assert_eq!(
        timeout(Duration::from_secs(3), reply).await???,
        "data: {\"choices\":[{\"delta\":{\"content\":\"retained\"}}]}\n\ndata: [DONE]\n\n"
    );
    private.abort();
    assert!(refused && attempts == 0);
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    assert!(f.job.plist.exists());
    assert_eq!(f.job.manage("stop", RAM).await?["loaded"], false);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    timeout(Duration::from_secs(4), task).await???;
    assert!(tokio::net::TcpStream::connect(("127.0.0.1", f.port))
        .await
        .is_err());
    Ok(())
}

async fn wait_open(s: &Service) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(2), async {
        while s.gate.register(false).is_err() {
            tokio::task::yield_now().await;
        }
    })
    .await?;
    Ok(())
}

#[tokio::test]
async fn stop_requires_matching_runtime_owner_and_port() -> Result<()> {
    let f = Fixture::new()?;
    let (s, task) = f
        .running(Endpoint::new(upstream::LOCAL, token::<32>())?)
        .await?;
    let descriptor = f.db.get("background_runtime", Value::Null)?;
    let socket = Path::new(descriptor["socket"].as_str().unwrap());
    assert_eq!(socket.parent().unwrap().metadata()?.mode() & 0o777, 0o700);
    let owner = state::read_secret(&f.job.root.join("api.key"))?;
    let url = settings::local_endpoint(&f.db)?;
    let identity = fs::read_to_string(f.job.root.join("identity"))?;
    for field in ["runtime", "pid", "port", "ticket", "socket"] {
        let mut changed = descriptor.clone();
        changed[field] = match field {
            "port" => json!(1),
            "pid" => json!(std::process::id() + 1),
            "socket" => json!("/tmp/untrusted/control"),
            _ => json!("x".repeat(descriptor[field].as_str().unwrap().len())),
        };
        f.db.set("background_runtime", &changed)?;
        assert!(f.job.manage("stop", RAM).await.is_err());
        if field == "pid" {
            // Even matching persisted metadata and launchctl text must not
            // substitute for peer credentials on the actual socket.
            fs::write(
                f.job.root.join("identity"),
                identity.replace(
                    &format!("pid = {}", std::process::id()),
                    &format!("pid = {}", std::process::id() + 1),
                ),
            )?;
            assert!(f.job.manage("stop", RAM).await.is_err());
            fs::write(f.job.root.join("identity"), &identity)?;
        }
    }
    f.db.set("background_runtime", &descriptor)?;
    f.db.set("local_endpoint", &json!("http://127.0.0.1:1/v1"))?;
    assert!(f.job.manage("disable", RAM).await.is_err());
    f.db.set("local_endpoint", &json!(url))?;
    fs::write(f.job.root.join("api.key"), token::<32>())?;
    assert!(f.job.manage("stop", RAM).await.is_err());
    fs::write(f.job.root.join("api.key"), owner)?;
    assert!(!f.calls().contains("bootout"));
    assert!(f.job.plist.exists());
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    wait_open(&s).await?;
    f.job.manage("disable", RAM).await?;
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    assert!(!socket.exists());
    Ok(())
}

#[tokio::test]
async fn stop_blocks_racing_arrivals_and_releases_after_cancellation_or_refusal() -> Result<()> {
    let f = Fixture::new()?;
    let (s, task) = f
        .running(Endpoint::new(upstream::LOCAL, token::<32>())?)
        .await?;
    let queued = s.gate.register(true).unwrap();
    assert_eq!(s.gate.stats()["queued_requests"], 1);
    assert_eq!(
        f.job.manage("disable", RAM).await.unwrap_err().to_string(),
        startup::ACTIVE
    );
    assert!(!f.calls().contains("bootout"));
    drop(queued);
    let pause = stop::Permission::request(&f.db, std::process::id()).await?;
    assert!(s.gate.register(true).is_err());
    drop(pause);
    wait_open(&s).await?;
    let hold = f.job.root.join("hold");
    fs::write(&hold, b"")?;
    fs::write(f.job.root.join("busy"), b"")?;
    let check = async {
        tokio::time::timeout(Duration::from_secs(3), async {
            while !f.calls().contains("bootout") {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(s.gate.register(false).is_err());
        assert!(s.gate.register(true).is_err());
        fs::remove_file(hold).unwrap();
    };
    let (refused, ()) = tokio::join!(f.job.manage("disable", RAM), check);
    assert!(refused.is_err());
    wait_open(&s).await?;
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    fs::remove_file(f.job.root.join("busy"))?;
    assert_eq!(f.job.manage("disable", RAM).await?["enabled"], false);
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    assert_eq!(f.calls().matches("bootout").count(), 2);
    assert!(s.gate.register(false).is_err());
    Ok(())
}

#[tokio::test]
async fn rejected_bootstrap_does_not_unregister_a_competing_job() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    fs::write(f.job.root.join("competing"), b"")?;
    assert!(f.job.manage("start", RAM).await.is_err());
    assert_eq!(f.calls().matches("bootout").count(), 0);
    assert!(f.job.root.join("loaded").exists());
    assert!(f.job.plist.exists());
    assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
    Ok(())
}

#[tokio::test]
async fn controller_exit_in_another_process_releases_the_pause() -> Result<()> {
    const CHILD: &str = "EVONWORK_TEST_STOP_CHILD";
    if let Ok(pid) = env::var(CHILD) {
        // Only the parent test supplies this private working directory.
        let db = Store::open(&env::current_dir()?)?;
        let pause = stop::Permission::request(&db, pid.parse()?).await?;
        pause.check(&db)?;
        fs::write("paused", b"")?;
        tokio::time::sleep(Duration::from_secs(10)).await;
        anyhow::bail!("Controller was not terminated");
    }
    let f = Fixture::new()?;
    let (s, task) = f
        .running(Endpoint::new(upstream::LOCAL, token::<32>())?)
        .await?;
    let mut child = tokio::process::Command::new(env::current_exe()?)
        .args([
            "--exact",
            concat!(
                module_path!(),
                "::controller_exit_in_another_process_releases_the_pause"
            )
            .split_once("::")
            .unwrap()
            .1,
        ])
        .current_dir(&f.job.root)
        .env_clear()
        .env(CHILD, std::process::id().to_string())
        .kill_on_drop(true)
        .stdout(std::process::Stdio::null())
        .spawn()?;
    tokio::time::timeout(Duration::from_secs(5), async {
        while !f.job.root.join("paused").exists() {
            assert!(child.try_wait().unwrap().is_none());
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert!(s.gate.register(false).is_err());
    child.kill().await?;
    wait_open(&s).await?;
    assert!(!f.calls().contains("bootout"));
    f.job.manage("stop", RAM).await?;
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    Ok(())
}

impl Fixture {
    async fn launch_input(&self) -> Result<(service::Binding, Value)> {
        self.review()?;
        self.job.manage("start", RAM).await?;
        let (_, mut profile, _) = self.job.login(RAM).await?;
        profile["background_service"] = json!(true);
        Ok((self.binding()?, profile))
    }
    fn prepared(&self) -> Result<worker::Prepared> {
        let path = self.job.root.join("models/evon-weights").join(RELEASE);
        let mut package = contract::Package::load()?;
        for (_, len, digest) in &mut package.files {
            *len = 2;
            *digest = state::hex(&Sha256::digest(b"xx"));
        }
        let script = self.job.root.join("reader");
        fs::write(
            &script,
            b"#!/bin/sh\necho $$ >> child.pid\nexec /bin/sleep 30\n",
        )?;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o700))?;
        Ok(worker::Prepared {
            install: install::Installation::open(path, package)?.into(),
            cache: self.job.root.clone(),
            binary: worker::Executable::Reader(script),
        })
    }
    fn assert_cancelled(&self) -> Result<()> {
        assert_eq!(self.calls().matches("bootout").count(), 1);
        assert_eq!(self.db.get("background_enabled", Value::Null)?, false);
        assert!(!self.job.plist.exists());
        let record = self.db.get("background_runtime", Value::Null)?;
        assert!(!Path::new(record["socket"].as_str().unwrap()).exists());
        let _released = std::net::TcpListener::bind(("127.0.0.1", self.port))?;
        Ok(())
    }
}

#[tokio::test]
async fn stop_before_listener_is_available() -> Result<()> {
    let f = Fixture::new()?;
    let (binding, profile) = f.launch_input().await?;
    let manager = Arc::new(Manager::default());
    let control = manager.clone();
    let prepared = f.prepared()?;
    let (started, ready) = tokio::sync::oneshot::channel();
    let task = tokio::spawn(async move {
        let verify = async {
            started.send(()).unwrap();
            control.cancelled().await;
            // A completed hash can race with cancellation. Never spawn.
            Ok(prepared)
        };
        serve::run_bound(&binding, profile, &manager, verify).await
    });
    tokio::time::timeout(Duration::from_secs(3), ready).await??;
    let result = f.job.manage("disable", RAM).await;
    eprintln!(
        "before-listener accepted={} bootout={} installed={}",
        result.is_ok(),
        f.calls().matches("bootout").count(),
        f.job.plist.exists()
    );
    result?;
    tokio::time::timeout(Duration::from_secs(3), task).await???;
    assert!(!f.job.root.join("child.pid").exists());
    f.assert_cancelled()
}

#[tokio::test]
async fn disable_during_warmup_reaps_the_exclusive_reader() -> Result<()> {
    let f = Fixture::new()?;
    let (binding, profile) = f.launch_input().await?;
    let prepared = f.prepared()?;
    let task = tokio::spawn(async move {
        serve::run_bound(&binding, profile, &Manager::default(), async {
            Ok(prepared)
        })
        .await
    });
    let path = f.job.root.join("child.pid");
    let pid = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(pid) = fs::read_to_string(&path)
                .ok()
                .and_then(|s| s.trim().parse::<i32>().ok())
            {
                break pid;
            }
            assert!(!task.is_finished(), "Mock reader exited before warmup");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert_eq!(unsafe { libc::kill(pid, 0) }, 0);
    fs::write(f.job.root.join("foreign"), b"")?;
    assert!(f.job.manage("disable", RAM).await.is_err());
    assert!(!f.calls().contains("bootout"));
    fs::remove_file(f.job.root.join("foreign"))?;
    f.job.manage("disable", RAM).await?;
    tokio::time::timeout(Duration::from_secs(7), task).await???;
    assert_eq!(fs::read_to_string(path)?.lines().count(), 1);
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
    eprintln!("warmup child starts=1 reaped=1 foreign unloads=0");
    f.assert_cancelled()
}

#[tokio::test]
async fn permanent_launch_error_needs_attention_and_allows_explicit_recovery() -> Result<()> {
    let f = Fixture::new()?;
    let (binding, profile) = f.launch_input().await?;
    let failure = serve::run_bound(&binding, profile, &Manager::default(), async {
        anyhow::bail!("private setup failure")
    })
    .await
    .unwrap_err();
    assert_eq!(
        failure.downcast_ref::<startup::Phase>(),
        Some(&startup::Phase::VERIFY)
    );
    assert!(!startup::Phase::receipt(&failure).contains("private"));
    login_exit(Err(failure))?;
    assert!(login_exit(Err(anyhow::anyhow!(startup::Phase::RUNTIME))).is_err());
    let identity = f.job.root.join("identity");
    let original = fs::read_to_string(&identity)?;
    let no_pid = original.split("pid = ").next().unwrap();
    for unknown in [
        "",
        "state = running\nlast exit code = 0",
        "state = not running\nlast exit code = 1",
    ] {
        fs::write(&identity, format!("{no_pid}{unknown}\n"))?;
        assert!(f.job.manage("disable", RAM).await.is_err());
        assert!(!f.calls().contains("bootout"));
    }
    fs::write(
        &identity,
        format!("{no_pid}state = not running\nlast exit code = 0\n"),
    )?;
    assert_eq!(f.job.manage("status", RAM).await?["needs_attention"], true);
    f.job.manage("disable", RAM).await?;
    f.assert_cancelled()?;
    fs::write(identity, original)?;
    assert_eq!(f.job.manage("start", RAM).await?["loaded"], true);
    assert_eq!(f.calls().matches("bootstrap").count(), 2);
    Ok(())
}

#[tokio::test]
async fn exited_during_registration_never_counts_as_started() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let identity = f.job.root.join("identity");
    let original = fs::read_to_string(&identity)?;
    let no_pid = original.split("pid = ").next().unwrap();
    fs::write(
        identity,
        format!("{no_pid}state = not running\nlast exit code = 0\n"),
    )?;
    assert!(f.job.manage("start", RAM).await.is_err());
    assert!(f.db.get("background_enabled", Value::Null)?.is_null());
    assert_eq!(f.calls().matches("bootout").count(), 1);
    assert!(!f.job.plist.exists());
    let h = desktop(&f, 0);
    f.db.set("background_enabled", &json!(true))?;
    let (status, body) = request(&h, START, Some(json!({}))).await;
    assert_eq!(status, 502);
    assert_eq!(body["error"]["message"], startup::BACKGROUND_EXIT);
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    assert_eq!(f.calls().matches("bootout").count(), 2);
    assert!(!f.job.plist.exists());
    Ok(())
}

fn desktop(f: &Fixture, port: u16) -> Arc<Host> {
    let (mut host, _) = super::super::tests::host(&f.job.root, f.port);
    let h = Arc::get_mut(&mut host).unwrap();
    h.desktop_owner = true;
    h.engine.login = Some(f.job.clone());
    h.port = port;
    host
}

async fn request(host: &Arc<Host>, path: &str, body: Option<Value>) -> (StatusCode, Value) {
    let mut r = Request::builder().uri(path);
    let payload = body.map(|v| v.to_string()).unwrap_or_default();
    if !payload.is_empty() {
        r = r
            .method(Method::POST)
            .header("content-type", "application/json")
            .header("content-length", payload.len());
    }
    let response =
        match crate::console::handle(host.clone(), r.body(Body::from(payload)).unwrap()).await {
            Ok(response) => response,
            Err(error) => error.into_response(),
        };
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), 65536)
        .await
        .unwrap();
    (status, serde_json::from_slice(&bytes).unwrap())
}

const ROUTE: &str = "/api/engine/background";
#[tokio::test]
async fn preference_does_not_register_until_next_start() -> Result<()> {
    let f = Fixture::new()?;
    let host = desktop(&f, 0);
    let (status, data) = request(&host, ROUTE, Some(json!({"enabled":true}))).await;
    eprintln!(
        "enable={} saved={} bootstrap={}",
        status.as_u16(),
        f.db.get("background_enabled", Value::Null)?,
        f.calls().matches("bootstrap").count()
    );
    assert_eq!(status, StatusCode::OK);
    assert_eq!(data["enabled"], true);
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    assert!(!f.job.plist.exists() && !f.calls().contains("bootstrap"));
    drop(host);
    let host = desktop(&f, 0);
    let calls = f.calls();
    assert_eq!(
        request(&host, "/api/settings", None).await.1["background"],
        json!({"available":true,"enabled":true})
    );
    assert_eq!(
        f.calls(),
        calls,
        "workspace snapshot must not run launchctl"
    );
    assert_eq!(
        request(&host, ROUTE, None).await.1,
        json!({"available":true,"installed":false,"loaded":false,"enabled":true})
    );
    fs::write(f.job.root.join("unknown"), b"")?;
    assert_eq!(
        request(&host, ROUTE, Some(json!({"enabled":false})))
            .await
            .0,
        409
    );
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    fs::remove_file(f.job.root.join("unknown"))?;
    assert_eq!(
        request(&host, ROUTE, Some(json!({"enabled":false})))
            .await
            .1["enabled"],
        false
    );
    assert_eq!(f.db.get("background_enabled", Value::Null)?, false);
    assert!(!f.calls().contains("bootout"));
    Ok(())
}

#[tokio::test]
async fn only_selected_local_desktop_owner_can_change_background() -> Result<()> {
    let f = Fixture::new()?;
    let mut host = desktop(&f, 0);
    for invalid in [
        json!({}),
        json!({"enabled":"true"}),
        json!({"enabled":true,"start":true}),
    ] {
        assert_eq!(request(&host, ROUTE, Some(invalid)).await.0, 400);
    }
    let owner = host.upstream.read().unwrap().clone();
    for (desktop_owner, url, key) in [
        (false, owner.url.clone(), owner.key.clone()),
        (true, "https://example.invalid/v1".into(), owner.key.clone()),
        (true, owner.url.clone(), token::<32>()),
        (true, owner.url.clone(), format!("evk_{}", token::<32>())),
    ] {
        Arc::get_mut(&mut host).unwrap().desktop_owner = desktop_owner;
        *host.upstream.write().unwrap() = Endpoint::new(&url, key)?;
        assert_eq!(
            request(&host, "/api/settings", None).await.1["background"]["available"],
            false
        );
        assert_eq!(
            request(&host, ROUTE, Some(json!({"enabled":true}))).await.0,
            403
        );
    }
    *host.upstream.write().unwrap() = owner;
    let lock = host.engine.current.lock().await;
    assert_eq!(
        request(&host, ROUTE, Some(json!({"enabled":true}))).await.0,
        409
    );
    drop(lock);
    Arc::get_mut(&mut host).unwrap().engine.login = None;
    assert_eq!(
        request(&host, ROUTE, Some(json!({"enabled":true}))).await.0,
        403
    );
    assert!(f.calls().is_empty() && !f.job.plist.exists());
    assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
    Ok(())
}

// Only this test binary injects the fake controller. No environment switch
// or browser request can substitute the command in a packaged application.
#[tokio::test]
#[ignore = "run by make rust-work-webkit with Node and WebKit installed"]
async fn desktop_background_switch_in_webkit() -> Result<()> {
    use std::future::IntoFuture;
    async fn click(
        f: &Fixture,
        phase: &str,
        saved: bool,
        installed: bool,
        expected: (usize, usize),
    ) -> Result<()> {
        let socket = TcpListener::bind("127.0.0.1:0").await?;
        let host = desktop(f, socket.local_addr()?.port());
        let url = host.launch();
        let router = Router::new().fallback(crate::serve).with_state(host);
        let server = tokio::spawn(axum::serve(socket, router).into_future());
        let result = tokio::time::timeout(
            Duration::from_secs(25),
            tokio::process::Command::new("node")
                .arg("tests/login.mjs")
                .arg(phase)
                .env("EVONWORK_FIXTURE_URL", url)
                .kill_on_drop(true)
                .status(),
        )
        .await;
        server.abort();
        ensure!(result??.success(), "WebKit background switch failed");
        let stored = Store::open(&f.job.root)?.get("background_enabled", Value::Null)?;
        let present = f.job.plist.exists();
        let starts = f.calls().matches("bootstrap").count();
        let stops = f.calls().matches("bootout").count();
        eprintln!("{phase} stored={stored} installed={present} starts={starts} stops={stops}");
        assert_eq!(stored, saved);
        assert_eq!(present, installed);
        assert_eq!((starts, stops), expected);
        Ok(())
    }
    let f = Fixture::new()?;
    f.db.set("studio_mode", &json!("server"))?;
    f.db.set("workspace_guide_seen", &json!(true))?;
    click(&f, "enable", true, false, (0, 0)).await?;
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    f.review()?;
    let mut previous = None;
    for (index, phase) in ["start", "relaunch"].into_iter().enumerate() {
        let login = async {
            f.registered().await?;
            f.listener(api.clone()).await
        };
        let (clicked, listener) =
            tokio::join!(click(&f, phase, true, true, (index + 1, index)), login);
        clicked?;
        let (service, task) = listener?;
        assert_ne!(previous.as_ref(), Some(&service.id));
        previous = Some(service.id.clone());
        let (service, task) = if index == 1 {
            let login = async {
                f.replacement(3).await?;
                assert!(!service.worker.lock().await.alive());
                f.listener(api.clone()).await
            };
            let ((), (new, next)) = tokio::time::timeout(Duration::from_secs(25), async {
                tokio::try_join!(click(&f, "restart", true, true, (3, 2)), login)
            })
            .await??;
            tokio::time::timeout(Duration::from_secs(4), task).await???;
            assert_ne!(new.id, service.id);
            let (settings, revision) = settings::desired(&f.db).unwrap();
            assert_eq!(revision, 8);
            assert_eq!(settings["context"], 65536);
            assert_eq!(new.profile["context"], 65536);
            let review = f.db.get("setup_last_ready", Value::Null)?;
            let recover = async {
                f.replacement(4).await?;
                assert!(!new.worker.lock().await.alive());
                f.failed_login(true, true).await?;
                f.replacement(5).await?;
                f.listener(api.clone()).await
            };
            let ((), (retried, last)) = tokio::time::timeout(Duration::from_secs(25), async {
                tokio::try_join!(click(&f, "recover", true, true, (5, 4)), recover)
            })
            .await??;
            tokio::time::timeout(Duration::from_secs(4), next).await???;
            assert_ne!(new.id, retried.id);
            assert_eq!(retried.profile["context"], 65536);
            assert_eq!(settings::desired(&f.db).unwrap().1, 8);
            assert_eq!(f.db.get("setup_last_ready", Value::Null)?, review);
            (retried, last)
        } else {
            (service, task)
        };
        let waiting = service.gate.register(true).unwrap();
        if index == 0 {
            click(&f, "stop-busy", true, true, (1, 0)).await?;
            drop(waiting);
            click(&f, "stop", true, false, (1, 1)).await?;
        } else {
            click(&f, "busy", true, true, (5, 4)).await?;
            drop(waiting);
            click(&f, "disable", false, false, (5, 5)).await?;
        }
        tokio::time::timeout(Duration::from_secs(4), task).await???;
        assert!(!service.worker.lock().await.alive());
        assert!(TcpListener::bind(("127.0.0.1", f.port)).await.is_ok());
    }
    eprintln!("five registrations, all readers closed, port reusable after Stop and Disable");
    Ok(())
}

const START: &str = "/api/engine/start";
#[tokio::test]
async fn quick_launch_never_prepares_foreground_when_enabled() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let h = desktop(&f, 0);
    let e = h.upstream.read().unwrap().clone();
    f.db.set("background_enabled", &json!(true))?;
    let calls = std::sync::atomic::AtomicUsize::new(0);
    let mut current = None;
    let body = json!({});
    let start = transition(&h, &mut current, &e, "start", &body, async |_, _| {
        calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        anyhow::bail!("Unexpected foreground start")
    });
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let login = async {
        f.registered().await?;
        f.listener(api).await
    };
    let (reply, listener) =
        tokio::time::timeout(Duration::from_secs(8), async { tokio::join!(start, login) }).await?;
    let (service, task) = listener?;
    let prepares = calls.into_inner();
    eprintln!(
        "foreground={prepares} registered={} success={}",
        f.calls().matches("bootstrap").count(),
        reply.is_ok()
    );
    assert_eq!(prepares, 0);
    assert!(current.is_none());
    let bytes = axum::body::to_bytes(reply.unwrap().into_body(), 4096).await?;
    let response: Value = serde_json::from_slice(&bytes)?;
    assert_eq!(
        response,
        json!({"background":true,"runtime_id":service.id,"online":true})
    );
    let summary = e.read(&h.client, "/nano/service-summary").await?;
    assert_eq!(summary["runtime_id"], response["runtime_id"]);
    assert_eq!(summary["background_service"], true);
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    assert_eq!(request(&h, START, Some(json!({}))).await.0, 409);
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    assert_eq!(
        request(&h, ROUTE, Some(json!({"enabled":false}))).await.0,
        200
    );
    tokio::time::timeout(Duration::from_secs(4), task).await???;
    f.assert_cancelled()
}

impl Fixture {
    async fn registered(&self) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(6), async {
            while !self.job.root.join("loaded").exists()
                || self.db.get("background_selection", Value::Null)?.is_null()
            {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            Ok::<_, anyhow::Error>(())
        })
        .await?
    }
}

#[tokio::test]
async fn disable_interrupts_quick_start_before_readiness() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let h = desktop(&f, 0);
    f.db.set("background_enabled", &json!(true))?;
    let caller = h.clone();
    let start = tokio::spawn(async move { request(&caller, START, Some(json!({}))).await });
    f.registered().await?;
    let (_, mut profile, _) = f.job.login(RAM).await?;
    profile["background_service"] = json!(true);
    let binding = f.binding()?;
    let prepared = f.prepared()?;
    let task = tokio::spawn(async move {
        let manager = Manager::default();
        serve::run_bound(&binding, profile, &manager, async {
            manager.cancelled().await;
            Ok(prepared)
        })
        .await
    });
    tokio::time::timeout(Duration::from_secs(3), async {
        while h.engine.login_wait.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert!(!start.is_finished());
    assert_eq!(request(&h, START, Some(json!({}))).await.0, 409);
    assert_eq!(
        request(&h, ROUTE, Some(json!({"enabled":false}))).await.0,
        200
    );
    let (status, receipt) = tokio::time::timeout(Duration::from_secs(3), start).await??;
    assert_eq!(status, 200);
    assert_eq!(receipt, json!({"cancelled":true}));
    tokio::time::timeout(Duration::from_secs(3), task).await???;
    assert!(h.engine.login_wait.lock().unwrap().is_none());
    assert!(!f.job.root.join("child.pid").exists());
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    f.assert_cancelled()?;
    eprintln!("pending start=cancelled bootstraps=1 bootouts=1 late children=0 port released");
    Ok(())
}

#[tokio::test]
async fn quick_start_refuses_unreviewed_stale_and_occupied() -> Result<()> {
    let f = Fixture::new()?;
    let h = desktop(&f, 0);
    f.db.set("background_enabled", &json!(true))?;
    let (_, review) = request(&h, START, Some(json!({}))).await;
    assert_eq!(review["review_required"], true);
    f.review()?;
    let path = f.job.root.join("api.key");
    let old = fs::read(&path)?;
    fs::write(&path, token::<32>())?;
    assert_eq!(request(&h, START, Some(json!({}))).await.0, 403);
    fs::write(&path, old)?;
    let other = TcpListener::bind(("127.0.0.1", f.port)).await?;
    assert_eq!(request(&h, START, Some(json!({}))).await.0, 409);
    assert!(
        tokio::time::timeout(Duration::from_millis(80), other.accept())
            .await
            .is_err()
    );
    assert!(!f.job.plist.exists() && !f.calls().contains("bootstrap"));
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    Ok(())
}

const LOCAL: &str = "/api/local-server";

#[tokio::test]
async fn desktop_stop_preserves_preference_and_rejects_duplicates() -> Result<()> {
    let f = Fixture::new()?;
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let (service, task) = f.running(api).await?;
    let h = desktop(&f, 0);
    let info = request(&h, LOCAL, None).await.1;
    assert_eq!(info["runtime_id"], service.id);
    let stop = json!({"action":"stop","runtime_id":service.id});
    let (status, receipt) = request(&h, LOCAL, Some(stop.clone())).await;
    eprintln!(
        "supported={} stop={} unloads={} preference={}",
        info["stop_supported"],
        status.as_u16(),
        f.calls().matches("bootout").count(),
        f.db.get("background_enabled", Value::Null)?
    );
    assert_eq!(status, 200);
    assert_eq!(info["stop_supported"], true);
    assert_eq!(receipt, json!({"stopped":true}));
    let port = TcpListener::bind(("127.0.0.1", f.port)).await?;
    tokio::time::timeout(Duration::from_secs(3), task).await???;
    assert!(!service.worker.lock().await.alive());
    assert_eq!(request(&h, LOCAL, Some(stop)).await.0, 409);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    assert!(!f.job.plist.exists());
    let reopened = desktop(&f, 0);
    let state = request(&reopened, ROUTE, None).await.1;
    assert_eq!(state["enabled"], true);
    assert_eq!(state["loaded"], false);
    assert!(
        tokio::time::timeout(Duration::from_millis(80), port.accept())
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn desktop_stop_protects_queued_foreign_and_replaced_readers() -> Result<()> {
    let f = Fixture::new()?;
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let (service, task) = f.running(api).await?;
    let mut h = desktop(&f, 0);
    let stop = json!({"action":"stop","runtime_id":service.id});
    let waiting = service.gate.register(true).unwrap();
    let (code, error) = request(&h, LOCAL, Some(stop.clone())).await;
    assert_eq!(code, 409);
    assert_eq!(error["error"]["message"], startup::ACTIVE);
    drop(waiting);
    for invalid in [
        json!({"action":"stop"}),
        json!({"action":"stop","runtime_id":"previous"}),
    ] {
        assert_eq!(request(&h, LOCAL, Some(invalid)).await.0, 409);
    }
    Arc::get_mut(&mut h).unwrap().desktop_owner = false;
    assert_eq!(request(&h, LOCAL, None).await.1["stop_supported"], false);
    assert_eq!(request(&h, LOCAL, Some(stop.clone())).await.0, 403);
    Arc::get_mut(&mut h).unwrap().desktop_owner = true;
    let original = f.db.get("background_runtime", Value::Null)?;
    let mut replaced = original.clone();
    replaced["runtime"] = json!("replacement");
    f.db.set("background_runtime", &replaced)?;
    assert_eq!(request(&h, LOCAL, None).await.1["stop_supported"], false);
    assert_eq!(request(&h, LOCAL, Some(stop.clone())).await.0, 409);
    f.db.set("background_runtime", &original)?;
    fs::write(f.job.root.join("foreign"), "")?;
    assert_eq!(request(&h, LOCAL, Some(stop.clone())).await.0, 409);
    fs::remove_file(f.job.root.join("foreign"))?;
    assert!(service.worker.lock().await.alive() && f.job.plist.exists());
    assert!(!f.calls().contains("bootout"));
    eprintln!("queued=409 missing=409 stale=409 unowned=403 replaced=409 foreign=409 unloads=0");
    assert_eq!(request(&h, LOCAL, Some(stop)).await.0, 200);
    tokio::time::timeout(Duration::from_secs(3), task).await???;
    Ok(())
}

#[tokio::test]
async fn desktop_stop_never_contacts_a_reused_port_or_removes_an_exited_job() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    f.job.manage("start", RAM).await?;
    let h = desktop(&f, 0);
    let foreign = TcpListener::bind(("127.0.0.1", f.port)).await?;
    let stale = json!({"action":"stop","runtime_id":"stale"});
    f.db.set(
        "background_runtime",
        &json!({"runtime":"stale","pid":std::process::id(),"port":f.port}),
    )?;
    assert_eq!(request(&h, LOCAL, Some(stale.clone())).await.0, 409);
    let identity = f.job.root.join("identity");
    let original = fs::read_to_string(&identity)?;
    let prefix = original.split("pid = ").next().unwrap();
    fs::write(
        identity,
        format!("{prefix}state = not running\nlast exit code = 0\n"),
    )?;
    assert_eq!(request(&h, LOCAL, Some(stale)).await.0, 409);
    assert!(
        tokio::time::timeout(Duration::from_millis(80), foreign.accept())
            .await
            .is_err()
    );
    assert!(f.job.plist.exists() && !f.calls().contains("bootout"));
    eprintln!("reused port connections=0 inactive unloads=0");
    Ok(())
}

impl Fixture {
    fn approval(&self) -> Result<Value> {
        let choice = super::super::tests::choice();
        self.db.set(
            "model_profiles_v1",
            &json!({"items":[{"id":"trial","revision":1,"name":"Trial","choice":choice}]}),
        )?;
        let plan = json!({"token":"review","choice":choice,"settings_revision":7,"confirmation":"Start reviewed IQ1","download":0,"blocks":[]});
        let body = json!({"token":"review","profile_id":"trial","profile_revision":1,"choice":choice,"confirmation":"Start reviewed IQ1","accept_trial":true});
        setup::approve(&self.db, &plan, &body, None).map_err(|err| anyhow::anyhow!(err.1))
    }
}
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
impl Fixture {
    // Simulate a desktop that exits after approval without sending Stop.
    async fn lose_desktop(&self, approved: &Value, warmup: bool) -> Result<()> {
        use super::super::tests::process;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            time::timeout,
        };
        let root = &self.job.root;
        let dir = tempfile::Builder::new()
            .prefix("evon-trial-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let path = dir.path().join("setup");
        let server = tokio::net::UnixListener::bind(&path)?;
        let trial = json!({"socket":path,"pid":std::process::id(),"approved":approved});
        let ram = settings::physical_bytes();
        self.job
            .checked("quick", ram, &self.db, Some(&trial), |_| Ok(()))
            .await?;
        let (folder, mut profile, pending) = self.job.login(ram).await?;
        let mut binding = self.binding()?;
        binding.trial = pending;
        let id = binding.id.clone();
        profile["background_service"] = json!(true);
        fs::write(root.join("deadline"), b"")?;
        let prepared = process::prepare(root, folder).await?;
        let manager = Arc::new(Manager::default());
        let ctrl = manager.clone();
        let (started, ready) = tokio::sync::oneshot::channel();
        let mut task = tokio::spawn(async move {
            serve::run_bound(&binding, profile, &ctrl, async {
                started.send(()).unwrap();
                if !warmup {
                    ctrl.cancelled().await;
                }
                Ok(prepared)
            })
            .await
        });
        let (mut link, _) = timeout(Duration::from_secs(3), server.accept()).await??;
        let mut received = vec![0; link.read_u8().await? as usize];
        link.read_exact(&mut received).await?;
        assert_eq!(received, id.as_bytes());
        link.write_u8(1).await?;
        timeout(Duration::from_secs(3), ready).await??;
        if warmup {
            timeout(Duration::from_secs(5), async {
                while fs::read(root.join("starts")).unwrap_or_default() != b"x" {
                    assert!(!task.is_finished());
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await?;
        }
        drop(link);
        drop(server);
        let result = timeout(Duration::from_secs(3), &mut task).await;
        if result.is_err() {
            eprintln!(
                "disconnect warmup={warmup} job pending reader_started={} port_busy={}",
                root.join("starts").exists(),
                TcpListener::bind(("127.0.0.1", self.port)).await.is_err()
            );
            manager.interrupt();
            timeout(Duration::from_secs(5), task).await???;
            anyhow::bail!("Login still running after desktop disconnected");
        }
        result???;
        assert!(manager.interrupted());
        let descriptor = self.db.get("background_runtime", Value::Null)?;
        assert!(!Path::new(descriptor["socket"].as_str().unwrap()).exists());
        let mut stale = self.binding()?;
        stale.trial = self.db.get(trial::KEY, Value::Null)?;
        assert_eq!(stale.trial, trial);
        assert!(trial::connect(&stale).await.is_err());
        let saved = self.db.get("model_profiles_v1", Value::Null)?;
        assert_eq!(saved["items"][0]["choice"], approved["choice"]);
        assert!(saved["items"][0]["verified"].is_null());
        assert!(self.db.get("setup_last_ready", Value::Null)?.is_null());
        assert!(reports::history(&self.db)
            .unwrap()
            .as_array()
            .unwrap()
            .is_empty());
        assert_eq!(self.db.get("background_enabled", Value::Null)?, true);
        let _port = TcpListener::bind(("127.0.0.1", self.port)).await?;
        if warmup {
            let pid = fs::read_to_string(root.join("child.pid"))?.parse::<i32>()?;
            assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
            fs::File::open(root.join("reader.lock"))?.try_lock()?;
        } else {
            assert!(!root.join("starts").exists());
        }
        fs::remove_file(root.join("deadline"))?;
        self.mark_exited().await?;
        eprintln!(
            "disconnect warmup={warmup} starts={} login_exited=true live=0 port released ready=false replay=false",
            usize::from(warmup)
        );
        Ok(())
    }
}

#[tokio::test]
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
async fn first_background_setup_honors_preference() -> Result<()> {
    use super::super::tests::process;
    use tokio::time::timeout;
    for mode in ["pass", "stale", "stall", "retry-warmup", "retry-check"] {
        let mut f = Fixture::new()?;
        Arc::get_mut(&mut f.job).unwrap().package = process::tiny()?;
        let root = &f.job.root;
        fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
        process::install_reader(root);
        let retry = mode.starts_with("retry-");
        if matches!(mode, "stale" | "stall") {
            fs::write(root.join(mode), b"")?;
        }
        let h = desktop(&f, 0);
        let e = h.upstream.read().unwrap().clone();
        f.db.set("background_enabled", &json!(true))?;
        let approval = f.approval()?;
        if retry {
            f.lose_desktop(&approval, mode == "retry-warmup").await?;
        }
        let job = setup::begin(&h, &approval);
        let calls = std::sync::atomic::AtomicUsize::new(0);
        let current = h.engine.current.clone().lock_owned().await;
        let run = setup::run(h.clone(), current, e.clone(), approval, async |_, _| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            anyhow::bail!("Unexpected foreground launch")
        });
        let login = async {
            if retry {
                while root.join("restarted").exists() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            }
            f.registered().await?;
            let (dir, mut p, trial) = f.job.login(settings::physical_bytes()).await?;
            assert_eq!(p["context"], 32768);
            assert!(!trial.is_null());
            assert!(f.db.get("setup_last_ready", Value::Null)?.is_null());
            p["background_service"] = json!(true);
            let mut binding = f.binding()?;
            binding.trial = trial;
            let prepared = process::prepare(root, dir).await?;
            let task = tokio::spawn(async move {
                serve::run_bound(&binding, p, &Manager::default(), async { Ok(prepared) }).await
            });
            if mode == "stall" {
                while !root.join("waiting").exists() {
                    ensure!(!task.is_finished(), "Worker exited before check");
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                assert_eq!(h.engine.job()["state"], "running");
                assert!(f.db.get("setup_last_ready", Value::Null)?.is_null());
                assert!(
                    timeout(Duration::from_millis(80), e.read(&h.client, "/v1/models"))
                        .await
                        .is_err()
                );
                h.engine.pause(&job["id"]).unwrap();
            }
            Ok::<_, anyhow::Error>(task)
        };
        let ((), listener) =
            timeout(Duration::from_secs(20), async { tokio::join!(run, login) }).await?;
        let listener = listener?;
        let job = h.engine.job();
        let ready = f.db.get("setup_last_ready", Value::Null)?;
        let library = f.db.get("model_profiles_v1", Value::Null)?;
        let reports = reports::history(&f.db).unwrap();
        let prepares = calls.into_inner();
        eprintln!("mode={mode} foreground={prepares} registrations={} state={} ready={} report={} detail={}",f.calls().matches("bootstrap").count(),job["state"],!ready.is_null(),reports[0]["status"],job["detail"]);
        assert_eq!(prepares, 0);
        let attempts = 1 + usize::from(retry);
        assert_eq!(f.calls().matches("bootstrap").count(), attempts);
        assert!(f.db.get(trial::KEY, Value::Null)?.is_null());
        assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
        assert_eq!(library["items"][0]["id"], "trial");
        if mode == "pass" || retry {
            assert_eq!(reports.as_array().unwrap().len(), 1);
            assert_eq!(job["state"], "ready");
            assert_eq!(reports[0]["status"], "pass");
            assert_eq!(reports[0], job["selfcheck"]);
            assert_eq!(ready["result"]["text"], "42");
            assert_eq!(ready["result"]["tool_requests"], 2);
            assert_eq!(
                f.db.get("background_selection", Value::Null)?,
                f.job.selected(&f.db, settings::physical_bytes())?.2
            );
            assert!(f.job.login(settings::physical_bytes()).await?.2.is_null());
            assert_eq!(library["items"][0]["verified"]["fingerprint"], "review");
            let summary = timeout(
                Duration::from_secs(3),
                e.read(&h.client, "/nano/service-summary"),
            )
            .await??;
            assert_eq!(summary["background_service"], true);
            assert_eq!(summary["runtime_id"], ready["result"]["runtime_id"]);
            assert_eq!(
                request(
                    &h,
                    LOCAL,
                    Some(json!({"action":"stop","runtime_id":summary["runtime_id"]}))
                )
                .await
                .0,
                200
            );
            timeout(Duration::from_secs(3), listener).await???;
        } else {
            assert_eq!(
                job["state"],
                if mode == "stale" {
                    "failed"
                } else {
                    "cancelled"
                }
            );
            assert_eq!(
                reports.as_array().unwrap().len(),
                usize::from(mode == "stale")
            );
            if mode == "stale" {
                assert_eq!(reports[0]["status"], "fail");
            }
            assert!(ready.is_null() && library["items"][0]["verified"].is_null());
            let _ = timeout(Duration::from_secs(3), listener).await??;
        }
        let starts = 1 + usize::from(mode == "retry-warmup");
        assert_eq!(fs::read(root.join("starts"))?, vec![b'x'; starts]);
        assert_eq!(f.calls().matches("bootout").count(), attempts);
        assert!(!f.job.plist.exists());
        let lock = fs::File::open(root.join("reader.lock"))?;
        lock.try_lock()?;
        let _port = TcpListener::bind(("127.0.0.1", f.port)).await?;
        eprintln!("mode={mode} starts={starts} unloads={attempts} reader released port released");
    }
    Ok(())
}

#[tokio::test]
async fn first_background_setup_rejects_stale_review_and_disconnected_controller() -> Result<()> {
    let f = Fixture::new()?;
    let h = desktop(&f, 0);
    let e = h.upstream.read().unwrap().clone();
    let mut approved = f.approval()?;
    f.db.set("background_enabled", &json!(true))?;
    approved["profile_revision"] = json!(0);
    setup::begin(&h, &approved);
    let current = h.engine.current.clone().lock_owned().await;
    setup::run(h.clone(), current, e, approved, async |_, _| {
        panic!("unexpected foreground")
    })
    .await;
    assert_eq!(h.engine.job()["state"], "failed");
    assert!(!f.calls().contains("bootstrap"));
    let mut binding = f.binding()?;
    let dir = tempfile::Builder::new()
        .prefix("evon-trial-")
        .tempdir_in("/tmp")?;
    let path = dir.path().join("setup");
    let listener = tokio::net::UnixListener::bind(&path)?;
    binding.trial = json!({"socket":path,"pid":std::process::id()+1});
    assert!(trial::connect(&binding).await.is_err());
    drop(listener);
    binding.trial["pid"] = json!(std::process::id());
    assert!(trial::connect(&binding).await.is_err());
    assert!(f.db.get("setup_last_ready", Value::Null)?.is_null());
    eprintln!("stale review registrations=0 wrong peer rejected disconnected peer rejected");
    Ok(())
}

const RESTART: &str = "/api/engine/restart";

#[tokio::test]
async fn background_restart_drains_the_owned_reader_before_replacement() -> Result<()> {
    use tokio::time::{sleep, timeout};
    let f = Fixture::new()?;
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let (old, listener) = f.running(api.clone()).await?;
    let mut h = desktop(&f, 0);
    let before = request(&h, LOCAL, None).await.1;
    let body = json!({"runtime_id":old.id,"revision":7});
    for invalid in [
        json!({"runtime_id":"previous","revision":7}),
        json!({"revision":7}),
        json!({"runtime_id":old.id,"revision":6}),
    ] {
        assert_eq!(request(&h, RESTART, Some(invalid)).await.0, 409);
    }
    let registered = f.db.get("background_review", Value::Null)?;
    f.db.set("background_review", &json!(["another", "verified"]))?;
    assert_eq!(request(&h, LOCAL, None).await.1["restart_supported"], false);
    assert_eq!(request(&h, RESTART, Some(body.clone())).await.0, 409);
    f.db.set("background_review", &registered)?;
    let file = f
        .job
        .root
        .join("models/evon-weights")
        .join(RELEASE)
        .join(&f.job.package.files[0].0);
    fs::write(&file, b"x")?;
    assert_eq!(request(&h, RESTART, Some(body.clone())).await.0, 409);
    fs::write(&file, b"xx")?;
    let previous = f.db.get("engine_preferences", Value::Null)?;
    f.db.set(
        "engine_preferences",
        &json!({"revision":7,"profile":{"port":if f.port==20400 {20401} else {20400}}}),
    )?;
    assert_eq!(request(&h, RESTART, Some(body.clone())).await.0, 409);
    f.db.set("engine_preferences", &previous)?;
    eprintln!("profile_mismatch=409 incomplete_shard=409 port_change=409");
    let waiting = old.gate.register(true).unwrap();
    let (queued, reason) = request(&h, RESTART, Some(body.clone())).await;
    assert_eq!(queued, 409);
    drop(waiting);
    assert!(!f.calls().contains("bootout"));
    assert!(old.worker.lock().await.alive());
    eprintln!("stale=409 missing=409 stale_revision=409 queued=409 unloads=0");
    let mut held = old.worker.lock().await;
    let host = h.clone();
    let original = body.clone();
    let task = tokio::spawn(async move { request(&host, RESTART, Some(original)).await });
    timeout(Duration::from_secs(4), async {
        while !f.calls().contains("bootout") && !task.is_finished() {
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    // Even after the old listener closes the worker cleanup can still be pending.
    sleep(Duration::from_millis(100)).await;
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    assert!(held.alive());
    drop(held);
    if task.is_finished() {
        let (code, err) = task.await?;
        eprintln!(
            "supported={} idle={} unloads={} reason={}",
            before["restart_supported"],
            code.as_u16(),
            f.calls().matches("bootout").count(),
            err["error"]["message"]
        );
        anyhow::bail!("Restart returned before replacement");
    }
    timeout(Duration::from_secs(4), listener).await???;
    assert!(!old.worker.lock().await.alive());
    timeout(Duration::from_secs(4), async {
        while f.calls().matches("bootstrap").count() < 2 {
            assert!(!task.is_finished());
            sleep(Duration::from_millis(10)).await;
        }
    })
    .await?;
    assert!(!task.is_finished());
    let (new, listener) = f.listener(api).await?;
    let (status, reply) = timeout(Duration::from_secs(4), task).await??;
    assert_eq!(status, 200, "{reply}");
    assert_eq!(before["restart_supported"], true);
    assert_eq!(reason["error"]["message"], startup::ACTIVE);
    assert_ne!(old.id, new.id);
    let live = request(&h, LOCAL, None).await.1;
    assert_eq!(live["runtime_id"], new.id);
    assert_eq!(reply["runtime_id"], new.id);
    assert_eq!(reply["context"], 32768);
    let diagnostics = request(&h, "/api/diagnostics", None).await.1;
    assert_eq!(diagnostics["runtime_id"], new.id);
    assert_eq!(diagnostics["context"], reply["context"]);
    assert_eq!(request(&h, RESTART, Some(body)).await.0, 409);
    assert_eq!(f.calls().matches("bootstrap").count(), 2);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
    assert!(h.engine.current.lock().await.is_none());
    eprintln!("supported=true idle=200 held_bootstraps=0 unloads=1 replacement=1 new_runtime=true context=32768 duplicate=409");
    Arc::get_mut(&mut h).unwrap().desktop_owner = false;
    assert_eq!(request(&h, LOCAL, None).await.1["restart_supported"], false);
    assert_eq!(
        request(&h, RESTART, Some(json!({"runtime_id":new.id,"revision":7})))
            .await
            .0,
        403
    );
    Arc::get_mut(&mut h).unwrap().desktop_owner = true;
    assert_eq!(
        request(
            &h,
            LOCAL,
            Some(json!({"action":"stop","runtime_id":new.id}))
        )
        .await
        .0,
        200
    );
    timeout(Duration::from_secs(4), listener).await???;
    assert!(!new.worker.lock().await.alive());
    Ok(())
}

impl Fixture {
    async fn mark_exited(&self) -> Result<()> {
        let root = &self.job.root;
        // Model the clean login exit as observed by launchctl on the next start.
        let identity = fs::read_to_string(root.join("identity"))?;
        fs::write(root.join("restarted"), &identity)?;
        let prefix = identity.split("pid = ").next().unwrap();
        fs::write(
            root.join("identity"),
            format!("{prefix}state = not running\nlast exit code = 0\n"),
        )?;
        assert!(self.job.status().await?.finished);
        Ok(())
    }

    async fn replacement(&self, count: usize) -> Result<()> {
        tokio::time::timeout(Duration::from_secs(8), async {
            while self.calls().matches("bootstrap").count() < count {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            self.registered().await
        })
        .await?
    }

    async fn failed_login(&self, during_verify: bool, exited: bool) -> Result<()> {
        let (_, mut profile, _) = self.job.login(RAM).await?;
        if during_verify {
            profile["background_service"] = json!(true);
            let binding = self.binding()?;
            let failure = serve::run_bound(&binding, profile, &Manager::default(), async {
                tokio::time::sleep(Duration::from_millis(450)).await;
                anyhow::bail!("private verification error")
            })
            .await
            .unwrap_err();
            assert_eq!(
                failure.downcast_ref::<startup::Phase>(),
                Some(&startup::Phase::VERIFY)
            );
            login_exit(Err(failure))?;
            assert_eq!(
                self.db.get("background_runtime", Value::Null)?["runtime"],
                binding.id
            );
        } else {
            assert!(self.db.get("background_runtime", Value::Null)?.is_null());
        }
        let _free = TcpListener::bind(("127.0.0.1", self.port)).await?;
        if exited {
            self.mark_exited().await?;
        }
        Ok(())
    }
}

#[tokio::test]
async fn missing_control_socket_does_not_prove_a_login_exit() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let h = desktop(&f, 0);
    f.db.set("background_enabled", &json!(true))?;
    let fail = async {
        f.registered().await?;
        f.failed_login(true, false).await
    };
    let ((status, body), result) = tokio::time::timeout(Duration::from_secs(6), async {
        tokio::join!(request(&h, START, Some(json!({}))), fail)
    })
    .await?;
    result?;
    assert_eq!(status, 409);
    assert_ne!(body["error"]["message"], startup::BACKGROUND_EXIT);
    assert_eq!(request(&h, START, Some(json!({}))).await.0, 409);
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    assert!(!f.calls().contains("bootout"));
    eprintln!("socket gone but PID present http=409 second_start=409 registrations=1 unloads=0");
    Ok(())
}

#[tokio::test]
async fn failed_background_restart_keeps_review_for_one_explicit_retry() -> Result<()> {
    use tokio::time::timeout;
    for during_verify in [false, true] {
        let f = Fixture::new()?;
        let mock = TcpListener::bind("127.0.0.1:0").await?;
        let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
        let (old, listener) = f.running(api.clone()).await?;
        let h = desktop(&f, 0);
        let review = f.db.get("setup_last_ready", Value::Null)?;
        let restart = request(&h, RESTART, Some(json!({"runtime_id":old.id,"revision":7})));
        let fail = async {
            f.replacement(2).await?;
            assert!(!old.worker.lock().await.alive());
            f.failed_login(during_verify, true).await
        };
        let ((status, receipt), result) = timeout(Duration::from_secs(8), async {
            tokio::join!(restart, fail)
        })
        .await?;
        result?;
        timeout(Duration::from_secs(3), listener).await???;
        let err = &receipt["error"]["diagnostic"];
        eprintln!(
            "verify={during_verify} http={} code={} action={}",
            status.as_u16(),
            err["code"],
            err["action"]
        );
        assert_eq!(status, 502);
        assert_eq!(err["code"], "EVON-SRV-019");
        assert_eq!(err["action"], startup::BACKGROUND_EXIT);
        assert!(receipt["online"].is_null());
        assert!(!receipt.to_string().contains("private"));
        assert!(h.engine.login_wait.lock().unwrap().is_none());
        assert!(h.engine.current.lock().await.is_none());
        assert_eq!(f.db.get("setup_last_ready", Value::Null)?, review);
        let state = request(&h, ROUTE, None).await.1;
        assert_eq!(state["needs_attention"], true);
        assert_eq!(state["enabled"], true);
        assert_eq!(f.calls().matches("bootout").count(), 1);
        assert_eq!(f.calls().matches("bootstrap").count(), 2);
        let start = request(&h, START, Some(json!({})));
        let login = async {
            f.replacement(3).await?;
            f.listener(api).await
        };
        let ((status, reply), result) =
            timeout(Duration::from_secs(8), async { tokio::join!(start, login) }).await?;
        let (new, listener) = result?;
        assert_eq!(status, 200);
        assert_ne!(old.id, new.id);
        assert_eq!(reply["runtime_id"], new.id);
        assert_eq!(request(&h, LOCAL, None).await.1["runtime_id"], new.id);
        assert_eq!(f.calls().matches("bootout").count(), 2);
        assert_eq!(f.calls().matches("bootstrap").count(), 3);
        assert_eq!(
            request(&h, ROUTE, Some(json!({"enabled":false}))).await.0,
            200
        );
        timeout(Duration::from_secs(3), listener).await???;
        assert!(!new.worker.lock().await.alive());
        eprintln!("verify={during_verify} retry=200 review_preserved=true automatic_retries=0 new_runtime=true");
    }
    Ok(())
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod switching;
