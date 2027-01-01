use super::*;

fn host(root: &std::path::Path, port: u16) -> (Arc<Host>, Endpoint) {
    let url = format!("http://127.0.0.1:{port}/v1");
    let db = Store::open(root).unwrap();
    db.set("local_endpoint", &json!(url)).unwrap();
    let e = Endpoint::new(&url, state::secret(root, "api.key").unwrap()).unwrap();
    let h = Arc::new(Host {
        root: root.into(),
        port: 0,
        admin: token::<32>(),
        menu: token::<32>(),
        client: upstream::client().unwrap(),
        work: Default::default(),
        engine: Default::default(),
        sessions: Mutex::default(),
        tickets: Mutex::default(),
        upstream: std::sync::RwLock::new(e.clone()),
    });
    (h, e)
}
fn choice() -> Value {
    json!({"intent":"serve","variant":"GGUF UD-IQ1_S","weight_release":RELEASE,
        "draft":false,"kernel":"auto","library":"","slots":1,"context":32768,"total_mib":0})
}
#[test]
fn exact_profile_and_memory_limits() {
    let p = json!({"context":32768,"slots":1,"total_mib":0,"metal_limit_mib":0});
    let root = std::path::Path::new("/test");
    let (path, profile) = plan(root, &choice(), p.clone(), 16 << 30).unwrap();
    assert_eq!(path, root.join("models/evon-weights").join(RELEASE));
    assert_eq!(profile["ttft_presets"], json!(["evonwork"]));
    assert!(plan(root, &choice(), p.clone(), 15 << 30).is_err());
    for (field, v) in [
        ("slots", 4),
        ("total_mib", 12289),
        ("context", 65537),
        ("metal_limit_mib", 8192),
    ] {
        let mut bad = p.clone();
        bad[field] = json!(v);
        assert!(plan(root, &choice(), bad, 16 << 30).is_err());
    }
    let mut old = choice();
    old["draft"] = json!(true);
    assert!(plan(root, &old, p, 96 << 30).is_err());
}
#[test]
fn publish_preserves_concurrent_edits() {
    let temp = tempfile::tempdir().unwrap();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), 12345);
    let db = Store::open(&h.root).unwrap();
    let original = json!({"choice":choice(),"settings_revision":0});
    let other = json!({"choice":choice(),"profile_id":"next"});
    let new = Endpoint::new("http://127.0.0.1:12346/v1", e.key.clone()).unwrap();
    db.set("setup_last_ready", &other).unwrap();
    assert!(publish(&h, &e, new.clone(), 0, &original, &json!({})).is_err());
    assert_eq!(db.get("setup_last_ready", Value::Null).unwrap(), other);
    assert!(same_endpoint(&h, &e));
    db.set("engine_preferences", &json!({"revision":1}))
        .unwrap();
    assert!(publish(&h, &e, new.clone(), 0, &other, &json!({})).is_err());
    publish(
        &h,
        &e,
        new.clone(),
        1,
        &other,
        &json!({"runtime_id":"valid"}),
    )
    .unwrap();
    assert_eq!(settings::local_endpoint(&db).unwrap(), new.url);
    assert!(same_endpoint(&h, &new));
}
#[tokio::test]
async fn isolated_service_routes_and_lifecycle() {
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let db = Store::open(&h.root).unwrap();
    let (mut profile, revision) = settings::desired(&db).unwrap();
    profile["port"] = json!(port);
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let private = api.key.clone();
    let router = Router::new().route(
        "/v1/chat/completions",
        axum::routing::post(
            move |headers: HeaderMap, Json(body): Json<Value>| async move {
                assert!(bearer(&headers, &private));
                assert_eq!(body["model"], MODEL);
                assert_eq!(body["stream"], true);
                assert!(body.get("user").is_none());
                (
                    [("content-type", "text/event-stream")],
                    "data: {\"choices\":[{\"delta\":{\"content\":\"ready\"}}]}\n\ndata: [DONE]\n\n",
                )
            },
        ),
    );
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let fake = worker::fixture(api).await;
    let service = Service::new(&h, profile, fake, e.key.clone(), port);
    let live = Running::start(socket, service.clone()).unwrap();
    *h.engine.current.lock().await = Some(live);
    let report = e.read(&h.client, "/nano/diagnostics").await.unwrap();
    assert_eq!(report["runtime_id"], service.id);
    let key = db.issue("integration").unwrap();
    let app = Endpoint::new(&e.url, key["key"].as_str().unwrap().to_owned()).unwrap();
    assert!(app.read(&h.client, "/v1/models").await.is_ok());
    assert!(app.read(&h.client, "/nano/diagnostics").await.is_err());
    let res = app
        .request(&h.client, Method::POST, "/v1/chat/completions")
        .json(&json!({"messages":[{"role":"user","content":"test"}],"user":"alice","stream":true}))
        .send()
        .await
        .unwrap();
    assert_eq!(res.status(), 200);
    assert!(res.text().await.unwrap().ends_with("data: [DONE]\n\n"));
    db.revoke(key["id"].as_str().unwrap()).unwrap();
    assert!(app.read(&h.client, "/v1/models").await.is_err());

    let usage = e.read(&h.client, "/nano/usage/7").await.unwrap();
    assert_eq!(usage["keys"][0]["requests"], 2);
    assert_eq!(usage["keys"][0]["revoked"], true);
    assert_eq!(usage["denied_requests"], 1);
    let op = |route: &'static str, body| action(h.clone(), e.clone(), route, body);
    let stop = json!({"action":"stop","runtime_id":service.id});
    let restart = json!({"revision":revision,"runtime_id":service.id});
    let lock = h.engine.current.lock().await;
    assert_eq!(op("/api/engine/start", json!({})).await.unwrap_err().0, 409);
    drop(lock);
    assert_eq!(op("/api/engine/start", json!({})).await.unwrap_err().0, 409);
    assert_eq!(
        op(
            "/api/local-server",
            json!({"action":"stop","runtime_id":"stale"})
        )
        .await
        .unwrap_err()
        .0,
        409
    );
    assert_eq!(
        op(
            "/api/engine/restart",
            json!({"revision":revision+1,"runtime_id":service.id})
        )
        .await
        .unwrap_err()
        .0,
        409
    );
    assert!(op("/api/engine/restart", restart).await.is_err());
    assert!(service.worker.lock().await.alive());
    let ticket = service.gate.register(false).unwrap();
    assert_eq!(
        op("/api/local-server", stop.clone()).await.unwrap_err().0,
        409
    );
    drop(ticket);
    op("/api/local-server", stop).await.unwrap();
    assert!(!service.worker.lock().await.alive());
    assert!(h.engine.current.lock().await.is_none());
    assert!(h.engine.progress().is_none());
    server.abort();
}

// Exercise the actual process owner with a tiny mapped test file. Only this test
// binary can supply a stand-in worker. The desktop has no runtime override.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
mod process {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::{
        fs,
        os::unix::{
            fs::{DirBuilderExt, PermissionsExt},
            io::AsRawFd,
        },
        path::Path,
    };

    async fn fake_reader(port: u16, dir: PathBuf) {
        let key = env::var("EVON_ADMIN_KEY").unwrap();
        let pkg = contract::Package::load().unwrap();
        let first = fs::File::open(dir.join(&pkg.files[0].0)).unwrap();
        let _second = fs::File::open(dir.join(&pkg.files[1].0)).unwrap();
        // The fixture owns a 16 KiB regular file until the test process exits.
        let mapping = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                16384,
                libc::PROT_READ,
                libc::MAP_PRIVATE,
                first.as_raw_fd(),
                0,
            )
        };
        assert_ne!(mapping, libc::MAP_FAILED);
        drop(first);
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        fs::write("child.pid", std::process::id().to_string()).unwrap();
        let app = Router::new().fallback(move |req: Request| {
            let auth = bearer(req.headers(), &key);
            async move {
                if !auth {
                    return Err(denied());
                }
                let (health, mut status, manifest) = contract::fixtures();
                if Path::new("reject").exists() {
                    status["warmup_ready"] = json!(false);
                }
                match req.uri().path() {
                    "/health" => ok(health),
                    "/v1/ttft/status" => ok(status),
                    "/v1/weights/manifest" => ok(manifest),
                    _ => Err(denied()),
                }
            }
        });
        axum::serve(listener, app).await.unwrap();
    }

    async fn prepare(root: &Path, path: PathBuf) -> Result<worker::Prepared> {
        let mut package = contract::Package::load()?;
        for (i, (_, n, digest)) in package.files.iter_mut().enumerate() {
            *n = 16384;
            *digest = state::hex(&Sha256::digest(vec![i as u8; 16384]));
        }
        Ok(worker::Prepared {
            install: install::Installation::open(path, package)?,
            binary: root.join("reader"),
            cache: root.to_owned(),
        })
    }

    #[tokio::test]
    async fn managed_process() {
        if let Ok(port) = env::var("EVON_TEST_READER_PORT") {
            return fake_reader(
                port.parse().unwrap(),
                env::var_os("EVON_TEST_READER_DIR").unwrap().into(),
            )
            .await;
        }
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let (h, e) = host(&root, port);
        let db = Store::open(&root).unwrap();
        let (mut p, _) = settings::desired(&db).unwrap();
        p["port"] = json!(port);
        p["context"] = json!(32768);
        db.set("engine_preferences", &json!({"profile":p,"revision":1}))
            .unwrap();
        db.set(
            "setup_last_ready",
            &json!({"choice":choice(),"launch_fingerprint":"fixture","settings_revision":1}),
        )
        .unwrap();
        let path = root.join("models/evon-weights").join(RELEASE);
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&path)
            .unwrap();
        let package = contract::Package::load().unwrap();
        fs::write(path.join("evon-iq1.json"), package.marker).unwrap();
        for (i, (name, _, _)) in package.files.iter().enumerate() {
            fs::write(path.join(name), vec![i as u8; 16384]).unwrap()
        }
        let exe = env::current_exe().unwrap();
        std::os::unix::fs::symlink(exe, root.join("test-bin")).unwrap();
        fs::write(root.join("reader"),r#"#!/bin/sh
set -eu
test "$1" = --host && test "$2" = 127.0.0.1 && test "$7" = --model && test "$8" = qwen4-35b-a3b || exit 2
test "${11}" = --max-concurrent && test "${12}" = 1 && test "${13}" = --ttft-presets && test "${14}" = evonwork || exit 2
export EVON_TEST_READER_PORT="$4" EVON_TEST_READER_DIR="$6"
exec ./test-bin --exact engine::tests::process::managed_process
"#).unwrap();
        fs::set_permissions(root.join("reader"), fs::Permissions::from_mode(0o700)).unwrap();
        let mut current = None;
        let pid = || {
            fs::read_to_string(root.join("child.pid"))
                .unwrap()
                .parse::<i32>()
                .unwrap()
        };
        let reaped = |pid| {
            // Signal zero checks existence only.
            assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        };
        transition(&h, &mut current, &e, "start", &json!({}), prepare)
            .await
            .unwrap();
        let first = pid();
        let id = current.as_ref().unwrap().service.id.clone();
        assert_eq!(
            e.read(&h.client, "/nano/diagnostics").await.unwrap()["runtime_id"],
            id
        );
        let restart = json!({"revision":1,"runtime_id":id});
        let name = path.join(&package.files[1].0);
        fs::write(&name, vec![2; 16384]).unwrap();
        assert!(
            transition(&h, &mut current, &e, "restart", &restart, prepare)
                .await
                .is_err()
        );
        assert_eq!(pid(), first);
        assert!(current
            .as_ref()
            .unwrap()
            .service
            .worker
            .lock()
            .await
            .alive());
        fs::write(&name, vec![1; 16384]).unwrap();
        transition(&h, &mut current, &e, "restart", &restart, prepare)
            .await
            .unwrap();
        reaped(first);
        let second = pid();
        let next = current.as_ref().unwrap().service.id.clone();
        assert_ne!(next, id);
        assert_eq!(
            e.read(&h.client, "/nano/diagnostics").await.unwrap()["runtime_id"],
            next
        );
        transition(
            &h,
            &mut current,
            &e,
            "stop",
            &json!({"runtime_id":next}),
            prepare,
        )
        .await
        .unwrap();
        reaped(second);
        fs::write(root.join("reject"), b"").unwrap();
        assert!(
            transition(&h, &mut current, &e, "start", &json!({}), prepare)
                .await
                .is_err()
        );
        assert!(current.is_none());
        assert_ne!(pid(), second);
        reaped(pid());
    }
}
