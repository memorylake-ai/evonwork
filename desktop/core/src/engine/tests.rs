use super::*;

pub(super) fn host(root: &std::path::Path, port: u16) -> (Arc<Host>, Endpoint) {
    let url = format!("http://127.0.0.1:{port}/v1");
    let db = Store::open(root).unwrap();
    db.set("local_endpoint", &json!(url)).unwrap();
    let e = Endpoint::new(&url, state::secret(root, "api.key").unwrap()).unwrap();
    let h = Arc::new(Host {
        desktop_owner: false,
        root: root.into(),
        port: 0,
        admin: token::<32>(),
        menu: token::<32>(),
        client: upstream::client().unwrap(),
        work: Default::default(),
        engine: Default::default(),
        updates: updates::Updates::new(false),
        sessions: Mutex::default(),
        tickets: Mutex::default(),
        upstream: std::sync::RwLock::new(e.clone()),
    });
    (h, e)
}
pub(super) fn choice() -> Value {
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
    assert!(publish(&h, &e, new.clone(), 0, &original, &json!({}), None).is_err());
    assert_eq!(db.get("setup_last_ready", Value::Null).unwrap(), other);
    assert!(same_endpoint(&h, &e));
    db.set("engine_preferences", &json!({"revision":1}))
        .unwrap();
    assert!(publish(&h, &e, new.clone(), 0, &other, &json!({}), None).is_err());
    publish(
        &h,
        &e,
        new.clone(),
        1,
        &other,
        &json!({"runtime_id":"valid"}),
        None,
    )
    .unwrap();
    assert_eq!(settings::local_endpoint(&db).unwrap(), new.url);
    assert!(same_endpoint(&h, &new));
}

#[test]
fn startup_report_and_quick_start_roll_back_together() {
    let temp = tempfile::tempdir().unwrap();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), 12345);
    let db = Store::open(&h.root).unwrap();
    let target = Endpoint::new("http://127.0.0.1:12346/v1", e.key.clone()).unwrap();
    let item = json!({"id":"local","choice":choice(),"revision":1});
    let lib = json!({"items":[item]});
    db.set("model_profiles_v1", &lib).unwrap();
    let approved = json!({"choice":choice(),"profile_id":"local","profile_revision":1,
        "settings_revision":0,"launch_fingerprint":"private-fingerprint","name":"private-name"});
    let receipt = json!({"profile":{"context":32768,"private":"private-data"},"runtime_id":"private-id",
        "text":"private-text","ttft_ms":27,"peak_bytes":1024,"tool_requests":2});
    let commit = || {
        publish(
            &h,
            &e,
            target.clone(),
            0,
            &Value::Null,
            &receipt,
            Some(&approved),
        )
    };
    // Force failures both during report persistence and after it, before commit.
    for key in ["engine_live_checks_v1", "setup_last_ready"] {
        db.0.execute_batch(&format!("CREATE TRIGGER block_write BEFORE INSERT ON settings WHEN NEW.key='{key}' BEGIN SELECT RAISE(ABORT,'injected failure'); END;")).unwrap();
        assert!(commit().is_err());
        db.0.execute_batch("DROP TRIGGER block_write").unwrap();
        assert_eq!(reports::history(&db).unwrap(), json!([]));
        assert_eq!(db.get("model_profiles_v1", Value::Null).unwrap(), lib);
        assert!(db.get("setup_last_ready", Value::Null).unwrap().is_null());
        assert_eq!(settings::local_endpoint(&db).unwrap(), e.url);
        assert!(same_endpoint(&h, &e));
    }
    let report = commit().unwrap().unwrap();
    assert!(!report.to_string().contains("private-"));
    let reopened = Store::open(&h.root).unwrap();
    assert_eq!(reports::history(&reopened).unwrap(), json!([report]));
    assert_eq!(
        reopened.get("setup_last_ready", Value::Null).unwrap()["result"],
        receipt
    );
    assert_eq!(settings::local_endpoint(&reopened).unwrap(), target.url);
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
pub(super) mod process {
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
        // Every reader in the same temporary home must be reaped before the next launches.
        let sentinel = fs::File::create("reader.lock").unwrap();
        sentinel.try_lock().expect("reader processes overlapped");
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
        std::io::Write::write_all(
            &mut fs::OpenOptions::new()
                .append(true)
                .create(true)
                .open("starts")
                .unwrap(),
            b"x",
        )
        .unwrap();
        if Path::new("exit").exists() {
            return;
        }
        let app = Router::new().fallback(move |req: Request| {
            let auth = bearer(req.headers(), &key);
            async move {
                if !auth {
                    return Err(denied());
                }
                let (mut health, mut status, mut manifest) = contract::fixtures();
                if Path::new("health").exists() {
                    health["version"] = json!("private-mismatch");
                }
                if Path::new("preset").exists() {
                    status["warmup_ready"] = json!(false);
                }
                if Path::new("manifest").exists() {
                    manifest["package_id"] = json!("private-mismatch");
                }
                if Path::new("deadline").exists() {
                    std::future::pending::<()>().await;
                }
                if Path::new("reject").exists() {
                    status["warmup_ready"] = json!(false);
                }
                match req.uri().path() {
                    "/v1/chat/completions" => {
                        if Path::new("stall").exists() {
                            fs::write("waiting", b"").unwrap();
                            std::future::pending::<()>().await;
                        }
                        fake_completion(read_json(req, 16384).await?)
                    }
                    "/health" => ok(health),
                    "/v1/ttft/status" => ok(status),
                    "/v1/weights/manifest" => ok(manifest),
                    _ => Err(denied()),
                }
            }
        });
        axum::serve(listener, app).await.unwrap();
    }

    fn fake_completion(input: Value) -> Reply {
        assert_eq!(input["model"], MODEL);
        assert_eq!(input["reasoning_effort"], "off");
        assert_eq!(input["prompt_cache_key"].as_str().unwrap().len(), 64);
        if input["stream"] == true {
            assert_eq!(
                input["messages"][0]["content"],
                "Reply only with the digits 42."
            );
            let s=concat!(
                "data: {\"choices\":[{\"delta\":{\"role\":\"assistant\"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"4\"}}]}\r\n\r\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"2\"},\"finish_reason\":\"stop\"}]}\n\n",
                "data: {\"choices\":[],\"usage\":{}}\n\ndata: [DONE]\n\n");
            let bytes = s
                .as_bytes()
                .chunks(7)
                .map(|b| Ok::<_, std::io::Error>(b.to_vec()));
            return Ok(Response::builder()
                .header("content-type", "text/event-stream; charset=utf-8")
                .body(Body::from_stream(futures_util::stream::iter(bytes)))
                .unwrap());
        }
        assert_eq!(input["tools"][0]["function"]["name"], "read_ci_run");
        if input["messages"].as_array().unwrap().len() == 1 {
            let args = if Path::new("bad-ticket").exists() {
                "Q-218"
            } else {
                "Q-104"
            };
            return ok(
                json!({"choices":[{"finish_reason":"tool_calls","message":{"role":"assistant",
                "tool_calls":[{"id":"fixture","type":"function","function":{"name":"read_ci_run","arguments":json!({"ticket":args}).to_string()}}]}}]}),
            );
        }
        let tool = &input["messages"][2];
        assert_eq!(tool["role"], "tool");
        assert_eq!(tool["tool_call_id"], "fixture");
        let mut result: Value = serde_json::from_str(tool["content"].as_str().unwrap()).unwrap();
        assert_eq!(result["status"], "passed");
        assert_eq!(result["receipt"].as_str().unwrap().len(), 10);
        if Path::new("stale").exists() {
            result["receipt"] = json!("old")
        }
        ok(
            json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":result.to_string()}}]}),
        )
    }

    pub(in crate::engine) fn tiny() -> Result<contract::Package> {
        let mut package = contract::Package::load()?;
        for (i, (_, n, digest)) in package.files.iter_mut().enumerate() {
            *n = 16384;
            *digest = state::hex(&Sha256::digest(vec![i as u8; 16384]));
        }
        Ok(package)
    }
    pub(in crate::engine) async fn prepare(root: &Path, path: PathBuf) -> Result<worker::Prepared> {
        let package = tiny()?;
        Ok(worker::Prepared {
            install: install::Installation::open(path, package)?.into(),
            binary: worker::Executable::Reader(root.join("reader")),
            cache: root.to_owned(),
        })
    }

    async fn local_status(h: &Arc<Host>) -> Value {
        let req = Request::builder()
            .uri("/api/local-server")
            .body(Body::empty())
            .unwrap();
        let reply = console::handle(h.clone(), req).await.unwrap();
        serde_json::from_slice(
            &axum::body::to_bytes(reply.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap()
    }

    async fn switch_profiles(
        h: &Arc<Host>,
        e: &Endpoint,
        db: &Store,
        root: &Path,
        id: &str,
        original_pid: i32,
    ) -> (String, i32) {
        let first = local_status(h).await;
        assert_eq!(first["profile_id"], "first");
        assert_eq!(first["can_switch"], true);
        let mut library = db.get("model_profiles_v1", Value::Null).unwrap();
        let mut plan =
            profiles::review_package(db, root, &json!({"context":32768}), tiny().unwrap()).unwrap();
        library["items"].as_array_mut().unwrap().push(json!({"id":"second","revision":1,"prepared":true,"choice":plan["choice"],"name":"Another"}));
        db.set("model_profiles_v1", &library).unwrap();
        let approve = |plan: &mut Value, runtime: &str| {
            switching::bind_review(plan, Some(runtime));
            let request = json!({"profile_id":"second","profile_revision":1,"switch_runtime":runtime,"accept_trial":true,
                "token":plan["token"],"confirmation":plan["confirmation"],"choice":plan["choice"]});
            assert!(setup::approve(db, plan, &request, Some("stale")).is_err());
            let mut missing = request.clone();
            missing["switch_runtime"] = Value::Null;
            assert!(setup::approve(db, plan, &missing, Some(runtime)).is_err());
            setup::approve(db, plan, &request, Some(runtime)).unwrap()
        };
        let approved = approve(&mut plan, id);
        let payload = plan["choice"].to_string();
        let req = Request::builder()
            .method("POST")
            .uri("/api/setup/review")
            .header("Content-Type", "application/json")
            .header("Content-Length", payload.len())
            .body(Body::from(payload))
            .unwrap();
        let reply = console::handle(h.clone(), req).await.unwrap();
        let review: Value = serde_json::from_slice(
            &axum::body::to_bytes(reply.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap();
        assert_eq!(review["listening"], true);
        assert_eq!(review["confirmation"], plan["confirmation"]);
        assert_eq!(
            review["block_reasons"].as_array().unwrap().last(),
            Some(&json!(7))
        );
        let guard = h.engine.current.clone().try_lock_owned().unwrap();
        let gate = guard.as_ref().unwrap().service.gate.clone();
        let ticket = gate.register(false).unwrap().enter().await;
        let job = setup::begin(h, &approved);
        let task = tokio::spawn(setup::run(
            h.clone(),
            guard,
            e.clone(),
            approved.clone(),
            prepare,
        ));
        tokio::time::timeout(Duration::from_secs(5), async {
            while h.engine.job()["stage"] != "Waiting for active requests to finish" {
                tokio::time::sleep(Duration::from_millis(5)).await
            }
        })
        .await
        .unwrap();
        assert!(gate.register(false).is_err());
        h.engine.pause(&job["id"]).unwrap();
        task.await.unwrap();
        assert_eq!(h.engine.job()["state"], "cancelled");
        drop(ticket);
        assert!(gate.register(false).is_ok());
        assert_eq!(local_status(h).await["runtime_id"], id);
        let pid = || {
            fs::read_to_string(root.join("child.pid"))
                .unwrap()
                .parse::<i32>()
                .unwrap()
        };
        assert_eq!(pid(), original_pid);

        // The candidate returns the wrong tool arguments. The previous reader
        // must be restored with its own context and a new runtime identity.
        let attempt = |choice: Value| async move {
            let guard = h.engine.current.clone().try_lock_owned().unwrap();
            setup::begin(h, &choice);
            setup::run(h.clone(), guard, e.clone(), choice, prepare).await;
            h.engine.job()
        };
        let mut changed = library.clone();
        changed["items"][1]["revision"] = json!(2);
        db.set("model_profiles_v1", &changed).unwrap();
        assert_eq!(attempt(approved.clone()).await["state"], "failed");
        assert_eq!(pid(), original_pid);
        assert!(gate.register(false).is_ok());
        db.set("model_profiles_v1", &library).unwrap();

        let failed = attempt(approved.clone()).await;
        assert_eq!(failed["state"], "failed", "{failed}");
        assert_eq!(failed["restored"], true, "{failed}");
        assert_eq!(failed["selfcheck"]["status"], "fail");
        assert!(failed["selfcheck"]["measurements"].is_null());
        assert_eq!(failed["selfcheck"]["selection"]["context"], 32768);
        assert_eq!(reports::history(db).unwrap()[0], failed["selfcheck"]);
        let restored = local_status(h).await;
        assert_ne!(restored["runtime_id"], id);
        assert_eq!(restored["profile_id"], "first");
        assert_eq!(restored["can_switch"], true);
        assert_eq!(db.get("model_profiles_v1", Value::Null).unwrap(), library);
        assert_eq!(
            e.read(&h.client, "/nano/diagnostics").await.unwrap()["context"],
            16384
        );
        let recovered_pid = pid();
        assert_ne!(recovered_pid, original_pid);
        let stale = attempt(approved).await;
        assert_eq!(stale["state"], "failed");
        assert_eq!(pid(), recovered_pid);

        fs::remove_file(root.join("bad-ticket")).unwrap();
        let saved = reports::history(db).unwrap();
        let fresh = approve(&mut plan, restored["runtime_id"].as_str().unwrap());
        // Cancellation after the old worker exits must also restore service.
        fs::remove_file(root.join("waiting")).unwrap();
        fs::write(root.join("stall"), b"").unwrap();
        let guard = h.engine.current.clone().try_lock_owned().unwrap();
        let switching = setup::begin(h, &fresh);
        let task = tokio::spawn(setup::run(h.clone(), guard, e.clone(), fresh, prepare));
        tokio::time::timeout(Duration::from_secs(10), async {
            while !root.join("waiting").exists() {
                tokio::time::sleep(Duration::from_millis(5)).await
            }
        })
        .await
        .unwrap();
        h.engine.pause(&switching["id"]).unwrap();
        tokio::time::timeout(Duration::from_secs(10), task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(h.engine.job()["state"], "cancelled");
        assert_eq!(h.engine.job()["restored"], true);
        fs::remove_file(root.join("stall")).unwrap();
        assert_eq!(reports::history(db).unwrap(), saved);
        let after_cancel = local_status(h).await;
        assert_eq!(after_cancel["profile_id"], "first");
        let fresh = approve(&mut plan, after_cancel["runtime_id"].as_str().unwrap());
        let completed = attempt(fresh).await;
        assert_eq!(completed["state"], "ready", "{completed}");
        assert_eq!(reports::history(db).unwrap()[0], completed["selfcheck"]);
        assert_eq!(completed["selfcheck"]["status"], "pass");
        assert_eq!(completed["selfcheck"]["active"]["context"], 32768);
        assert_eq!(
            api(h, "/api/diagnostics", Value::Null).await.unwrap()["verified_report_id"],
            completed["selfcheck"]["id"]
        );
        let active = local_status(h).await;
        assert_eq!(active["profile_id"], "second");
        assert_eq!(active["profile_name"], "Another");
        assert_eq!(active["runtime_id"], completed["result"]["runtime_id"]);
        let live = e.read(&h.client, "/nano/diagnostics").await.unwrap();
        assert_eq!(live["context"], 32768);
        let memory = &live["memory_guard"];
        eprintln!("tiny_reader_guard={memory}");
        assert_eq!(memory["limit_bytes"], 12_884_901_888u64);
        assert_eq!(memory["blocked"], false);
        // The disposable reader maps the first 16 KiB shard only.
        let footprint = memory["peak_footprint_bytes"].as_u64().unwrap();
        let rss = memory["peak_resident_bytes"].as_u64().unwrap();
        let peak = (footprint + 16384).max(rss);
        assert!(footprint > 0 && rss > 0);
        assert_eq!(memory["peak_bytes"], peak);
        assert!(memory["accounted_bytes"].as_u64().unwrap() <= peak);
        assert!((1..=peak).contains(&completed["result"]["peak_bytes"].as_u64().unwrap()));
        assert_ne!(pid(), recovered_pid);
        // A failed switch away from a freshly checked worker must not copy its
        // measurements or report badge to the replacement process.
        fs::write(root.join("stale"), b"").unwrap();
        let mut back =
            profiles::review_package(db, root, &library["items"][0]["choice"], tiny().unwrap())
                .unwrap();
        let runtime = active["runtime_id"].as_str().unwrap();
        switching::bind_review(&mut back, Some(runtime));
        let request = json!({"profile_id":"first","profile_revision":2,"switch_runtime":runtime,"accept_trial":true,
            "token":back["token"],"confirmation":back["confirmation"],"choice":back["choice"]});
        let fresh = setup::approve(db, &back, &request, Some(runtime)).unwrap();
        let stale_receipt = attempt(fresh).await;
        fs::remove_file(root.join("stale")).unwrap();
        assert_eq!(stale_receipt["state"], "failed");
        assert_eq!(stale_receipt["restored"], true);
        let record = &stale_receipt["selfcheck"];
        assert_eq!(record["mode"], "serve");
        assert_eq!(record["status"], "fail");
        assert!(record["checks"][0]["message"]
            .as_str()
            .unwrap()
            .contains("fresh receipt"));
        assert!(record["decision"].as_str().unwrap().contains("restored"));
        assert_ne!(record["id"], failed["selfcheck"]["id"]);
        let saved = reports::history(&Store::open(root).unwrap()).unwrap();
        assert_eq!(saved[0], *record);
        let recovered = api(h, "/api/diagnostics", Value::Null).await.unwrap();
        assert!(recovered["verified_report_id"].is_null());
        let result = &db.get("setup_last_ready", Value::Null).unwrap()["result"];
        assert_eq!(result["runtime_id"], recovered["runtime_id"]);
        assert_eq!(result["context"], 32768);
        assert_ne!(result["runtime_id"], active["runtime_id"]);
        assert_eq!(saved[1], completed["selfcheck"]);
        assert!(result["ttft_ms"].is_null() && result["tool_requests"].is_null());
        (recovered["runtime_id"].as_str().unwrap().to_owned(), pid())
    }

    async fn api(h: &Arc<Host>, route: &str, body: Value) -> Result<Value, Fault> {
        let payload = if body.is_null() {
            vec![]
        } else {
            serde_json::to_vec(&body).unwrap()
        };
        let req = Request::builder()
            .method(if body.is_null() { "GET" } else { "POST" })
            .uri(route)
            .header("Content-Type", "application/json")
            .header("Content-Length", payload.len())
            .body(Body::from(payload))
            .unwrap();
        let reply = console::handle(h.clone(), req).await?;
        Ok(serde_json::from_slice(
            &axum::body::to_bytes(reply.into_body(), 65536)
                .await
                .unwrap(),
        )
        .unwrap())
    }
    async fn review_live(h: &Arc<Host>) -> Value {
        let plan = api(h, "/api/setup/review", json!({"intent":"verify"}))
            .await
            .unwrap();
        assert_eq!(plan["blocks"], json!([]));
        assert_eq!(plan["download"], 0);
        assert_eq!(plan["experimental"], false);
        json!({"choice":plan["choice"],"token":plan["token"],"confirmation":plan["confirmation"]})
    }

    async fn live_checks(h: &Arc<Host>, root: &Path, prior: Value, expected: &str) {
        let db = Store::open(root).unwrap();
        let ready = db.get("setup_last_ready", Value::Null).unwrap();
        let initial_history = reports::history(&db).unwrap();
        let current = review_live(h).await;
        let start = "/api/setup/start";
        let history = "/api/setup/reports";
        let diag = "/api/diagnostics";
        assert_ne!(current["token"], prior["token"]);
        fs::write(root.join("stall"), b"").unwrap();
        fs::remove_file(root.join("waiting")).unwrap();
        assert_eq!(api(h, start, prior).await.unwrap_err().0, 409);
        assert!(!root.join("waiting").exists());
        let wait = async || {
            drop(
                tokio::time::timeout(Duration::from_secs(5), h.engine.current.lock())
                    .await
                    .unwrap(),
            );
            h.engine.job()
        };
        let live = api(h, start, current.clone()).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            while !root.join("waiting").exists() {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert_eq!(api(h, history, Value::Null).await.unwrap()["running"], true);
        assert_eq!(
            api(h, diag, Value::Null).await.unwrap()["runtime_id"],
            expected
        );
        assert_eq!(api(h, start, current.clone()).await.unwrap_err().0, 409);
        h.engine.pause(&live["id"]).unwrap();
        assert_eq!(wait().await["state"], "cancelled");
        fs::remove_file(root.join("stall")).unwrap();
        assert_eq!(
            api(h, history, Value::Null).await.unwrap()["reports"],
            initial_history
        );

        let service = h
            .engine
            .current
            .lock()
            .await
            .as_ref()
            .unwrap()
            .service
            .clone();
        let busy = service.gate.register(false).unwrap().enter().await;
        api(h, start, current.clone()).await.unwrap();
        assert_eq!(service.gate.stats()["queued_requests"], 1);
        drop(busy);
        let job = wait().await;
        assert_eq!(job["state"], "ready", "{job}");
        assert_eq!(job["selfcheck"]["status"], "pass");
        assert_eq!(job["selfcheck"]["measurements"]["tool_requests"], 2);
        assert_eq!(
            api(h, diag, Value::Null).await.unwrap()["verified_report_id"],
            job["selfcheck"]["id"]
        );
        fs::write(root.join("stale"), b"").unwrap();
        api(h, start, current).await.unwrap();
        let failed = wait().await;
        fs::remove_file(root.join("stale")).unwrap();
        assert_eq!(failed["state"], "failed");
        assert_eq!(failed["selfcheck"]["status"], "fail");
        assert!(api(h, diag, Value::Null).await.unwrap()["verified_report_id"].is_null());
        let records = api(h, history, Value::Null).await.unwrap();
        let rows = records["reports"].as_array().unwrap();
        assert_eq!(rows[0], failed["selfcheck"]);
        assert_eq!(rows[1], job["selfcheck"]);
        assert_eq!(&rows[2..], initial_history.as_array().unwrap());
        assert_eq!(db.get("setup_last_ready", Value::Null).unwrap(), ready);
        assert_eq!(local_status(h).await["runtime_id"], expected);
        assert_eq!(service.gate.stats()["active_requests"], 0);
    }

    pub(in crate::engine) fn install_reader(root: &Path) -> PathBuf {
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
        path
    }
    #[tokio::test]
    async fn idle_release_shutdown_during_disconnected_reload() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let (h, e) = host(&root, 18767);
        let prepared = prepare(&root, install_reader(&root)).await.unwrap();
        let mut p = settings::defaults(&Value::Null);
        p["idle_seconds"] = json!(0);
        let worker = prepared.launch(&h.client, &p, None).await.unwrap();
        let service = Service::new(&h, p, worker, e.key, 18767);
        tokio::time::sleep(Duration::from_millis(650)).await;
        assert!(service.worker.lock().await.alive());
        let queued = service.gate.register(false).unwrap();
        assert_eq!(service.unload().await.into_response().status(), 409);
        drop(queued);
        assert!(service.gate.pause());
        assert_eq!(service.unload().await.into_response().status(), 409);
        service.gate.resume();
        assert_eq!(service.unload().await.into_response().status(), 200);
        fs::remove_file(root.join("child.pid")).unwrap();
        fs::write(root.join("deadline"), b"").unwrap();
        let reload = service.clone();
        let request = tokio::spawn(async move {
            let _ticket = reload.gate.register(false).unwrap().enter().await;
            reload.inference_endpoint().await
        });
        let pid = tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                if let Some(id) = fs::read_to_string(root.join("child.pid"))
                    .ok()
                    .and_then(|s| s.parse::<i32>().ok())
                {
                    break id;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        })
        .await
        .unwrap();
        request.abort();
        assert!(matches!(request.await,Err(err) if err.is_cancelled()));
        assert_eq!(service.unload().await.into_response().status(), 409);
        tokio::time::timeout(Duration::from_secs(8), service.close())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
        assert_eq!(
            std::io::Error::last_os_error().raw_os_error(),
            Some(libc::ESRCH)
        );
        assert!(service.inference_endpoint().await.is_err());
        assert_eq!(fs::read(root.join("starts")).unwrap(), b"xx");
    }

    #[tokio::test]
    async fn idle_release_and_verified_demand_reload() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        socket.set_nonblocking(true).unwrap();
        let port = socket.local_addr().unwrap().port();
        let (h, e) = host(&root, port);
        let prepared = prepare(&root, install_reader(&root)).await.unwrap();
        let mut p = settings::defaults(&Value::Null);
        p["port"] = json!(port);
        p["idle_seconds"] = json!(1);
        let worker = prepared.launch(&h.client, &p, None).await.unwrap();
        let service = Service::new(&h, p, worker, e.key.clone(), port);
        let live = Running::start(socket, service.clone()).unwrap();
        let pid = || {
            fs::read_to_string(root.join("child.pid"))
                .unwrap()
                .parse::<i32>()
                .unwrap()
        };
        let starts = || fs::read(root.join("starts")).unwrap().len();
        let exited = |id| {
            assert_eq!(unsafe { libc::kill(id, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
        };
        let unload = || {
            console::handle(
                h.clone(),
                Request::post("/api/unload").body(Body::empty()).unwrap(),
            )
        };
        let first = pid();
        let key = Store::open(&root).unwrap().issue("fixture").unwrap();
        let app = Endpoint::new(&e.url, key["key"].as_str().unwrap().to_owned()).unwrap();
        let denied = app
            .request(&h.client, Method::POST, "/nano/unload")
            .json(&json!({}))
            .send()
            .await
            .unwrap();
        assert_eq!(denied.status(), 401);
        let ticket = service.gate.register(false).unwrap().enter().await;
        tokio::time::sleep(Duration::from_millis(1400)).await;
        let busy = unload().await.into_response().status();
        assert_eq!(unsafe { libc::kill(first, 0) }, 0);
        drop(ticket);
        *service.verified.lock().unwrap() = Some("old".into());
        assert_eq!(unload().await.into_response().status(), 200);
        assert_eq!(busy, 409);
        exited(first);
        assert!(service.verified.lock().unwrap().is_none());
        assert_eq!(unload().await.into_response().status(), 200);
        assert!(app.read(&h.client, "/v1/models").await.is_ok());
        let status = e.read(&h.client, "/nano/diagnostics").await.unwrap();
        assert_eq!(status["runtime_id"], service.id);
        assert_eq!(status["online"], true);
        assert!(status["worker_pid"].is_null());
        assert_eq!(status["memory_guard"]["last_unload"], "manual");
        assert!(status["memory_guard"]["accounted_bytes"].is_null());
        assert_eq!(starts(), 1);

        let ask = || {
            app.request(&h.client,Method::POST,"/v1/chat/completions")
            .json(&json!({"stream":true,"reasoning_effort":"off","messages":[{"role":"user","content":"Reply only with the digits 42."}]}))
            .timeout(Duration::from_secs(10)).send()
        };
        fs::set_permissions(&root, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(ask().await.unwrap().status(), 503);
        assert_eq!(starts(), 1);
        fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
        let (a, b) = tokio::join!(ask(), ask());
        for reply in [a, b] {
            let r = reply.unwrap();
            assert_eq!(r.status(), 200);
            let text = r.text().await.unwrap();
            assert!(
                text.contains("\"content\":\"4\"")
                    && text.contains("\"content\":\"2\"")
                    && text.contains("[DONE]")
            );
        }
        let next = pid();
        assert_ne!(first, next);
        assert_eq!(starts(), 2);
        let status = e.read(&h.client, "/nano/diagnostics").await.unwrap();
        assert_eq!(status["worker_pid"], next);
        assert_eq!(status["worker_starts"], 2);
        assert_eq!(status["runtime_id"], service.id);
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let status = e.read(&h.client, "/nano/diagnostics").await.unwrap();
                if status["memory_guard"]["last_unload"] == "idle_timeout" {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .unwrap();
        exited(next);
        fs::write(root.join("reject"), b"").unwrap();
        assert_eq!(ask().await.unwrap().status(), 503);
        assert_eq!(starts(), 3);
        exited(pid());
        fs::remove_file(root.join("reject")).unwrap();
        assert!(ask()
            .await
            .unwrap()
            .text()
            .await
            .unwrap()
            .contains("[DONE]"));
        assert_eq!(starts(), 4);
        assert_eq!(unload().await.into_response().status(), 200);
        exited(pid());
        let file = prepared
            .install
            .path
            .join(&prepared.install.package.files[1].0);
        fs::write(file, vec![7; 16384]).unwrap();
        assert_eq!(ask().await.unwrap().status(), 503);
        assert_eq!(starts(), 4);
        live.close().await.unwrap();
        exited(pid());
    }

    #[tokio::test]
    async fn failed_readiness_reports_one_phase_and_reaps_the_reader() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let path = install_reader(&root);
        let prepared = prepare(&root, path).await.unwrap();
        let client = upstream::client().unwrap();
        let profile = settings::defaults(&Value::Null);
        for phase in ["health", "preset", "manifest", "exit", "deadline"] {
            fs::write(root.join(phase), b"").unwrap();
            let limit = Duration::from_secs(if phase == "deadline" { 2 } else { 10 });
            let error = prepared
                .launch_before(&client, &profile, None, limit)
                .await
                .err()
                .expect("bad reader accepted");
            let receipt = startup::Phase::receipt(&error);
            let lines = receipt.lines().collect::<Vec<_>>();
            assert_eq!(lines.len(), 2);
            assert_eq!(lines[0], format!("EVON_LTS_STARTUP={phase}"));
            assert!(lines[1].starts_with("evoninfer: "));
            assert!(!receipt.contains("private-mismatch"));
            let pid = fs::read_to_string(root.join("child.pid"))
                .unwrap()
                .parse::<i32>()
                .unwrap();
            // Signal zero checks existence only. Require a fresh PID file each time.
            assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
            assert_eq!(
                std::io::Error::last_os_error().raw_os_error(),
                Some(libc::ESRCH)
            );
            fs::remove_file(root.join("child.pid")).unwrap();
            fs::remove_file(root.join(phase)).unwrap();
            println!("reaped reader {} {receipt}", phase);
        }
        let mut healthy = prepared.launch(&client, &profile, None).await.unwrap();
        assert!(healthy.alive());
        healthy.close().await.unwrap();
        assert!(!healthy.alive());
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
        let path = install_reader(&root);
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
        let plan = profiles::review_package(&db, &root, &json!({"context":16384}), tiny().unwrap())
            .unwrap();
        assert_eq!(plan["blocks"], json!([]));
        let item = json!({"id":"first","revision":2,"choice":plan["choice"],"name":"Test"});
        let library = json!({"items":[item],"downloads":[],"default":null});
        db.set("model_profiles_v1", &library).unwrap();
        let request = json!({"profile_id":"first","profile_revision":2,"token":plan["token"],"choice":plan["choice"],
             "confirmation":plan["confirmation"],"accept_trial":true});
        for (k, v) in [
            ("profile_revision", json!(1)),
            ("accept_trial", json!(false)),
            ("switch_runtime", json!("other")),
            ("token", json!("stale")),
        ] {
            let mut invalid = request.clone();
            invalid[k] = v;
            assert!(setup::approve(&db, &plan, &invalid, None).is_err())
        }
        let approved = setup::approve(&db, &plan, &request, None).unwrap();
        for flag in ["bad-ticket", "stale"] {
            fs::write(root.join(flag), b"").unwrap();
            let err = transition(&h, &mut current, &e, "setup", &approved, prepare)
                .await
                .unwrap_err();
            assert_eq!(err.0, 502);
            assert!(err.1.contains("tool"), "{err:?}");
            assert!(current.is_none());
            reaped(pid());
            assert!(db.get("setup_last_ready", Value::Null).unwrap().is_null());
            assert_eq!(db.get("model_profiles_v1", Value::Null).unwrap(), library);
            fs::remove_file(root.join(flag)).unwrap();
        }
        let mut edited = library.clone();
        edited["items"][0]["revision"] = json!(3);
        db.set("model_profiles_v1", &edited).unwrap();
        assert_eq!(
            transition(&h, &mut current, &e, "setup", &approved, prepare)
                .await
                .unwrap_err()
                .0,
            409
        );
        assert!(current.is_none());
        reaped(pid());
        assert!(db.get("setup_last_ready", Value::Null).unwrap().is_null());
        assert_eq!(db.get("model_profiles_v1", Value::Null).unwrap(), edited);
        db.set("model_profiles_v1", &library).unwrap();
        fs::write(root.join("stall"), b"").unwrap();
        let guard = h.engine.current.clone().try_lock_owned().unwrap();
        let job = setup::begin(&h, &approved);
        let task = tokio::spawn(setup::run(
            h.clone(),
            guard,
            e.clone(),
            approved.clone(),
            prepare,
        ));
        tokio::time::timeout(Duration::from_secs(10), async {
            while !root.join("waiting").exists() {
                tokio::time::sleep(Duration::from_millis(10)).await
            }
        })
        .await
        .unwrap();
        assert_eq!(h.engine.job()["stage"], "Testing first response");
        assert!(h.engine.current.try_lock().is_err());
        assert_eq!(
            setup::start(h.clone(), e.clone(), request.clone())
                .await
                .unwrap_err()
                .0,
            409
        );
        assert!(h.engine.pause(&json!("wrong")).is_err());
        h.engine.pause(&job["id"]).unwrap();
        tokio::time::timeout(Duration::from_secs(8), task)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(h.engine.job()["state"], "cancelled");
        assert!(h.engine.progress().is_none());
        assert!(db.get("setup_last_ready", Value::Null).unwrap().is_null());
        reaped(pid());
        fs::remove_file(root.join("stall")).unwrap();
        let guard = h.engine.current.clone().try_lock_owned().unwrap();
        setup::begin(&h, &approved);
        assert_eq!(reports::history(&db).unwrap(), json!([]));
        setup::run(h.clone(), guard, e.clone(), approved, prepare).await;
        let report = &h.engine.job()["selfcheck"];
        assert_eq!(report["mode"], "serve");
        assert_eq!(report["status"], "pass");
        assert_eq!(report["measurements"]["tool_requests"], 2);
        assert_eq!(report["checks"].as_array().unwrap().len(), 2);
        assert_eq!(
            api(&h, "/api/setup/reports", Value::Null).await.unwrap()["reports"],
            json!([report])
        );
        assert_eq!(
            api(&h, "/api/diagnostics", Value::Null).await.unwrap()["verified_report_id"],
            report["id"]
        );
        current = h.engine.current.lock().await.take();
        assert_eq!(h.engine.job()["state"], "ready");
        let ready = db.get("setup_last_ready", Value::Null).unwrap();
        assert_eq!(ready["result"]["context"], 16384);
        assert_eq!(ready["result"]["tool_requests"], 2);
        assert_eq!(ready["result"]["text"], "42");
        let checked = db.get("model_profiles_v1", Value::Null).unwrap();
        assert_eq!(
            checked["items"][0]["verified"]["fingerprint"],
            plan["token"]
        );
        assert_eq!(checked["items"][0]["prepared"], true);
        let initial = pid();
        transition(
            &h,
            &mut current,
            &e,
            "stop",
            &json!({"runtime_id":ready["result"]["runtime_id"]}),
            prepare,
        )
        .await
        .unwrap();
        reaped(initial);
        fs::write(root.join("bad-ticket"), b"").unwrap();
        transition(&h, &mut current, &e, "start", &json!({}), prepare)
            .await
            .unwrap();
        assert_eq!(current.as_ref().unwrap().service.profile["context"], 16384);
        let first = pid();
        assert!(current
            .as_ref()
            .unwrap()
            .service
            .verified
            .lock()
            .unwrap()
            .is_none());
        assert_eq!(reports::history(&db).unwrap(), json!([report]));
        let id = current.as_ref().unwrap().service.id.clone();
        assert_eq!(
            e.read(&h.client, "/nano/diagnostics").await.unwrap()["runtime_id"],
            id
        );
        let restart = json!({"revision":1,"runtime_id":id});
        let name = path.join(&contract::Package::load().unwrap().files[1].0);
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
        *h.engine.current.lock().await = current.take();
        let prior = review_live(&h).await;
        let (next, second) = switch_profiles(&h, &e, &db, &root, &next, second).await;
        live_checks(&h, &root, prior, &next).await;
        assert_eq!(pid(), second);
        current = h.engine.current.lock().await.take();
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

#[tokio::test]
async fn playground_stateless_responses() {
    use futures_util::StreamExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let db = Store::open(&h.root).unwrap();
    let (profile, _) = settings::desired(&db).unwrap();
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let private = api.key.clone();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let release = Arc::new(tokio::sync::Notify::new());
    let wait = release.clone();
    let router=Router::new().route("/v1/chat/completions", axum::routing::post(move |headers: HeaderMap, Json(body): Json<Value>| {
        let wait=wait.clone();
        calls.fetch_add(1,Ordering::SeqCst);
        assert!(bearer(&headers,&private));
        assert_eq!(body["model"],MODEL);
        assert!(body.get("input").is_none() && body.get("user").is_none());
        async move {
            let usage=json!({"prompt_tokens":7,"completion_tokens":2,"total_tokens":9,"prompt_tokens_details":{"cached_tokens":3}});
            if body["stream"]!=true {
                assert_eq!(body["messages"],json!([{"role":"user","content":"hello"}]));
                return Json(json!({"choices":[{"message":{"content":"42"},"finish_reason":"stop"}],"usage":usage})).into_response();
            }
            assert_eq!(body["stream_options"]["include_usage"],true);
            assert_eq!(body["reasoning_effort"],"off");
            assert_eq!(body["max_tokens"],512);
            assert_eq!(body["messages"],json!([{"role":"system","content":"brief"},{"role":"user","content":"hello"}]));
            let first = "data: {\"choices\":[{\"delta\":{\"content\":\"你\"}}]}\r\n\r\n";
            let source=futures_util::stream::iter([Ok::<_,std::convert::Infallible>(first.to_owned())])
                .chain(futures_util::stream::once(async move {
                    wait.notified().await;
                    Ok(format!("data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                        json!({"choices":[{"delta":{"content":"好"},"finish_reason":"stop"}]}),
                        json!({"choices":[],"usage":usage})))
                }));
            Response::builder().header("content-type","text/event-stream").body(Body::from_stream(source)).unwrap()
        }
    }));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service.clone()).unwrap();
    let send = |value: Value| {
        let body = value.to_string();
        console::handle(
            h.clone(),
            Request::post("/api/playground/responses")
                .header("x-evoninfer-trace", "on")
                .header("content-type", "application/json")
                .header("content-length", body.len())
                .body(Body::from(body))
                .unwrap(),
        )
    };
    let basic = send(json!({"model":MODEL,"input":"hello","store":false}))
        .await
        .unwrap();
    assert_eq!(basic.status(), 200);
    let bytes = axum::body::to_bytes(basic.into_body(), 65536)
        .await
        .unwrap();
    let answer: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(answer["output"][0]["content"][0]["text"], "42");
    assert_eq!(answer["usage"]["input_tokens_details"]["cached_tokens"], 3);
    assert_eq!(answer["status"], "completed");
    assert_eq!(answer["store"], false);
    assert_eq!(count.load(Ordering::SeqCst), 1);
    let response=send(json!({"model":MODEL,"instructions":"brief","input":[{"role":"user","content":[{"type":"input_text","text":"hello"}]}],"stream":true,"temperature":0,"user":"studio-abc","reasoning":{"effort":"none"},"max_output_tokens":512,"store":false})).await.unwrap();
    assert_eq!(response.status(), 200);
    let mut stream = response.into_body().into_data_stream();
    let mut buffer = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        while !String::from_utf8_lossy(&buffer).contains("你") {
            buffer.extend_from_slice(&stream.next().await.unwrap().unwrap());
        }
    })
    .await
    .unwrap();
    assert!(!String::from_utf8_lossy(&buffer).contains("response.completed"));
    assert_eq!(service.gate.stats()["active_requests"], 1);
    let activity = e.read(&h.client, "/nano/activity").await.unwrap();
    assert_eq!(activity["items"][0]["route"], "/v1/responses");
    assert_eq!(activity["items"][0]["phase"], "inference");
    release.notify_one();
    while let Some(frame) = stream.next().await {
        buffer.extend_from_slice(&frame.unwrap());
    }
    let events: Vec<Value> = std::str::from_utf8(&buffer)
        .unwrap()
        .lines()
        .filter_map(|l| l.strip_prefix("data: "))
        .filter(|s| *s != "[DONE]")
        .map(|s| serde_json::from_str(s).unwrap())
        .collect();
    for (n, event) in events.iter().enumerate() {
        assert_eq!(event["sequence_number"], n);
    }
    let deltas: String = events
        .iter()
        .filter(|v| v["type"] == "response.output_text.delta")
        .map(|v| v["delta"].as_str().unwrap())
        .collect();
    assert_eq!(deltas, "你好");
    let final_event = events.last().unwrap();
    assert_eq!(final_event["type"], "response.completed");
    let out = &final_event["response"];
    assert_eq!(out["id"], events[0]["response"]["id"]);
    assert_eq!(out["output"][0]["content"][0]["text"], "你好");
    assert_eq!(out["usage"]["total_tokens"], 9);
    let trace = e
        .read(
            &h.client,
            &format!(
                "/nano/traces/{}",
                activity["items"][0]["id"].as_str().unwrap()
            ),
        )
        .await
        .unwrap();
    assert_eq!(trace["output_tokens"], 2);
    assert_eq!(trace["native"]["cached_tokens"], 3);
    assert_eq!(trace["error"], false);
    assert_eq!(service.gate.stats()["active_requests"], 0);
    let usage = e.read(&h.client, "/nano/usage/7").await.unwrap();
    assert_eq!(usage["totals"]["input_tokens"], 14);
    assert_eq!(usage["totals"]["output_tokens"], 4);
    assert_eq!(usage["totals"]["errors"], 0);
    for invalid in [
        json!({"store":true}),
        json!({"previous_response_id":"old"}),
        json!({"background":true}),
        json!({"tools":[{"type":"function"}]}),
        json!({"text":{"format":{"type":"json_schema"}}}),
        json!({"stream":"true"}),
    ] {
        let mut body = invalid;
        body["input"] = json!("hello");
        assert_eq!(send(body).await.unwrap().status(), 400);
    }
    let denied = Endpoint::new(&e.url, token::<32>())
        .unwrap()
        .request(&h.client, Method::POST, "/v1/responses")
        .json(&json!({"input":"hello"}))
        .send()
        .await
        .unwrap();
    assert_eq!(denied.status(), 401);
    assert!(service.gate.pause());
    assert_eq!(send(json!({"input":"hello"})).await.unwrap().status(), 503);
    service.gate.resume();
    assert_eq!(count.load(Ordering::SeqCst), 2);
    live.task.abort();
    server.abort();
}

#[tokio::test]
async fn stateless_function_receipt() {
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let (profile, _) = settings::desired(&Store::open(&h.root).unwrap()).unwrap();
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let received = Arc::new(Mutex::new(Vec::new()));
    let calls = received.clone();
    let private = api.key.clone();
    let handler = move |headers: HeaderMap, Json(body): Json<Value>| {
        assert!(bearer(&headers, &private));
        let index = calls.lock().unwrap().len();
        calls.lock().unwrap().push(body.clone());
        async move {
            let usage = json!({"prompt_tokens":12,"completion_tokens":4,"total_tokens":16});
            let id = format!("receipt-{index}");
            let args = r#"{"ticket":"Q-104"}"#;
            if body["stream"] == false {
                return Json(
                    json!({"usage":usage,"choices":[{"finish_reason":"tool_calls",
                    "message":{"role":"assistant","content":null,"tool_calls":[{
                        "id":id,"type":"function","function":{"name":"read_ci_run","arguments":args}
                    }]}}]}),
                )
                .into_response();
            }
            let mut frames = String::new();
            let mut push = |delta: Value, finish: Value| {
                let v = json!({"choices":[{"index":0,"delta":delta,"finish_reason":finish}]});
                frames.push_str(&format!("data: {v}\n\n"));
            };
            if body["messages"].as_array().unwrap().last().unwrap()["role"] == "tool" {
                let result = &body["messages"][2]["content"];
                push(json!({"content":result}), json!("stop"));
            } else {
                push(
                    json!({"role":"assistant","tool_calls":[{"index":0,"type":"function","id":id,
                    "function":{"name":"read_ci_run","arguments":&args[..8]}}]}),
                    Value::Null,
                );
                push(
                    json!({"tool_calls":[{"index":0,"function":{"arguments":&args[8..]}}]}),
                    json!("tool_calls"),
                );
            }
            let usage = json!({"choices":[],"usage":usage});
            frames.push_str(&format!("data: {usage}\n\ndata: [DONE]\n\n"));
            ([("content-type", "text/event-stream")], frames).into_response()
        }
    };
    let router = Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service).unwrap();
    let tool = json!({"type":"function","name":"read_ci_run","parameters":{"type":"object",
        "properties":{"ticket":{"type":"string"}},"required":["ticket"],"additionalProperties":false}});
    let question = json!({"role":"user","content":"Read run Q-104."});
    let send = |body: Value| {
        e.request(&h.client, Method::POST, "/v1/responses")
            .json(&body)
            .send()
    };
    let events = |wire: &str| {
        wire.lines()
            .filter_map(|l| l.strip_prefix("data: "))
            .filter(|s| *s != "[DONE]")
            .map(|s| serde_json::from_str::<Value>(s).unwrap())
            .collect::<Vec<_>>()
    };
    for (index, stream) in [(0, false), (2, true)] {
        let request = json!({"input":[question],"tools":[tool],"stream":stream,"store":false});
        let first = send(request.clone()).await.unwrap();
        assert_eq!(first.status(), 200);
        let proposal = if stream {
            let frames = events(&first.text().await.unwrap());
            assert_eq!(
                frames
                    .iter()
                    .filter(|f| f["type"] == "response.output_item.added")
                    .count(),
                1
            );
            let delta = frames
                .iter()
                .find(|v| v["type"] == "response.function_call_arguments.delta")
                .unwrap();
            let done = frames
                .iter()
                .find(|v| v["type"] == "response.function_call_arguments.done")
                .unwrap();
            assert_eq!(delta["delta"], done["arguments"]);
            let output = &frames.last().unwrap()["response"];
            assert_eq!(delta["item_id"], output["output"][0]["id"]);
            output.clone()
        } else {
            first.json::<Value>().await.unwrap()
        };
        assert_eq!(proposal["tools"], json!([tool]));
        let call = &proposal["output"][0];
        assert_eq!(call["type"], "function_call");
        assert_eq!(call["name"], "read_ci_run");
        assert_eq!(call["call_id"], format!("receipt-{index}"));
        assert_eq!(call["arguments"], r#"{"ticket":"Q-104"}"#);
        let receipt = token::<16>();
        let result =
            json!({"type":"function_call_output","call_id":call["call_id"],"output":receipt});
        let mut follow = request;
        follow["stream"] = json!(true);
        follow["input"] = json!([question, call, result]);
        let mut wrong = follow.clone();
        wrong["input"][2]["call_id"] = json!("unrelated");
        assert_eq!(send(wrong).await.unwrap().status(), 400);
        let mut duplicate = follow.clone();
        duplicate["input"] = json!([question, call, result, call, result]);
        assert_eq!(send(duplicate).await.unwrap().status(), 400);
        let final_reply = send(follow).await.unwrap();
        assert_eq!(final_reply.status(), 200);
        let frames = events(&final_reply.text().await.unwrap());
        let end = frames.last().unwrap();
        assert_eq!(end["type"], "response.completed");
        assert_eq!(end["response"]["output"][0]["content"][0]["text"], receipt);
        let calls = received.lock().unwrap();
        assert_eq!(calls.len(), index + 2);
        let reader = &calls[index + 1];
        assert_eq!(
            reader["tools"][0]["function"]["parameters"],
            tool["parameters"]
        );
        assert_eq!(
            reader["messages"][1]["tool_calls"][0]["id"],
            call["call_id"]
        );
        assert_eq!(reader["messages"][2]["tool_call_id"], call["call_id"]);
        assert_eq!(reader["messages"][2]["content"], receipt);
    }
    live.task.abort();
    server.abort();
}

#[tokio::test]
async fn rotate_owner_on_managed_listener_without_restarting_worker() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, old) = host(&temp.path().canonicalize().unwrap(), port);
    let db = Store::open(&h.root).unwrap();
    let file = h.root.join("api.key");
    let next = Endpoint::new(&old.url, token::<36>()).unwrap();
    let change = json!({"key":next.key});
    let rotate = |e: &Endpoint, body: &Value| rotate_key(&h, &db, e, body);
    // A local address alone is insufficient to establish ownership.
    assert_eq!(rotate(&old, &change).unwrap_err().0, 409);
    let other = Endpoint::new("https://example.invalid/v1", token::<36>()).unwrap();
    assert_eq!(rotate(&other, &change).unwrap_err().0, 403);
    let private = Endpoint::new(&old.url, token::<36>()).unwrap();
    let worker = worker::fixture(private).await;
    let service = Service::new(
        &h,
        settings::desired(&db).unwrap().0,
        worker,
        old.key.clone(),
        port,
    );
    let mut guard = h.engine.current.lock().await;
    *guard = Some(Running::start(socket, service.clone()).unwrap());
    assert_eq!(rotate(&old, &change).unwrap_err().0, 409);
    drop(guard);
    let issued = db.issue("consumer").unwrap();
    let app = Endpoint::new(&old.url, issued["key"].as_str().unwrap().to_owned()).unwrap();
    assert_eq!(rotate(&old, &json!({"key":app.key})).unwrap_err().0, 400);
    assert_eq!(rotate(&app, &change).unwrap_err().0, 409);
    assert!(same_endpoint(&h, &old));
    assert!(state::read_secret(&file).unwrap() == old.key);
    let status =
        |endpoint: &Endpoint, path: &str| endpoint.request(&h.client, Method::GET, path).send();
    assert_eq!(
        status(&old, "/nano/diagnostics").await.unwrap().status(),
        200
    );
    assert_eq!(status(&next, "/v1/models").await.unwrap().status(), 401);
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(rotate(&old, &change).is_err());
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o600)).unwrap();
    assert!(service.owns_endpoint(&old) && same_endpoint(&h, &old));
    assert!(state::read_secret(&file).unwrap() == old.key);
    assert_eq!(rotate(&old, &change).unwrap().status(), 200);
    assert!(same_endpoint(&h, &next) && service.owns_endpoint(&next));
    assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert!(Endpoint::load(&h.root, &db).unwrap().key == next.key);
    assert_eq!(
        rotate(&old, &json!({"key":token::<36>()})).unwrap_err().0,
        409
    );
    assert_eq!(
        status(&old, "/nano/diagnostics").await.unwrap().status(),
        401
    );
    assert_eq!(status(&old, "/v1/models").await.unwrap().status(), 401);
    assert_eq!(
        next.read(&h.client, "/nano/diagnostics").await.unwrap()["runtime_id"],
        service.id
    );
    assert_eq!(status(&next, "/v1/models").await.unwrap().status(), 200);
    assert_eq!(status(&app, "/v1/models").await.unwrap().status(), 200);
    assert_eq!(
        status(&app, "/nano/diagnostics").await.unwrap().status(),
        401
    );
    assert!(db.revoke(issued["id"].as_str().unwrap()).unwrap());
    assert_eq!(status(&app, "/v1/models").await.unwrap().status(), 401);
    assert!(state::read_secret(&file).unwrap() == next.key);
    h.engine.shutdown().await;
}

#[tokio::test]
async fn strict_chat_checks_the_worker_answer_before_success() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const GOOD: &str = r#" { "state": "ok", "items": [1,2] } "#;
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let db = Store::open(&h.root).unwrap();
    let (profile, _) = settings::desired(&db).unwrap();
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let private = api.key.clone();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    let format = json!({"type":"json_schema","json_schema":{"name":"result","strict":true,"schema":{
        "type":"object","properties":{"items":{"type":"array","items":{"type":"integer"}},
        "state":{"type":"string","enum":["ok","error"]}},"required":["items","state"],"additionalProperties":false
    }}});
    let expected = format.clone();
    let handler = move |headers: HeaderMap, Json(body): Json<Value>| {
        assert!(bearer(&headers, &private));
        calls.fetch_add(1, Ordering::SeqCst);
        let scenario = body["messages"][0]["content"].as_str().unwrap();
        if scenario == "object" {
            assert_eq!(body["response_format"], json!({"type":"json_object"}));
        } else {
            assert_eq!(body["response_format"], expected);
        }
        assert_eq!(body["stream"], false);
        assert!(body.get("tools").is_none());
        let mut reply = json!({"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":GOOD}}],
            "usage":{"prompt_tokens":8,"completion_tokens":2}});
        let choice = &mut reply["choices"][0];
        match scenario {
            "ok" | "object" => {}
            "missing" => choice["message"]["content"] = json!(r#"{"state":"ok"}"#),
            "duplicate" => {
                choice["message"]["content"] =
                    json!(r#"{"state":"private","st\u0061te":"ok","items":[]}"#)
            }
            "refusal" => choice["message"]["refusal"] = json!("private"),
            "length" => choice["finish_reason"] = json!("length"),
            "tools" => choice["message"]["tool_calls"] = json!([{"name":"private"}]),
            "second" => reply["choices"]
                .as_array_mut()
                .unwrap()
                .push(json!({"index":1,"message":{"content":"private"}})),
            "stream" => {}
            _ => panic!("invalid schema reached the worker"),
        }
        let stream = scenario == "stream";
        async move {
            if stream {
                return ([("content-type", "text/event-stream")], "data: private\n\n")
                    .into_response();
            }
            Json(reply).into_response()
        }
    };
    let router = Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service).unwrap();
    let payload =
        |s: &str| json!({"messages":[{"role":"user","content":s}],"response_format":format});
    let send = |body: Value| {
        e.request(&h.client, Method::POST, "/v1/chat/completions")
            .json(&body)
            .send()
    };
    for scenario in [
        "ok",
        "object",
        "missing",
        "duplicate",
        "refusal",
        "length",
        "tools",
        "second",
        "stream",
    ] {
        let mut body = payload(scenario);
        if scenario == "object" {
            body["response_format"] = json!({"type":"json_object"});
        }
        if scenario == "ok" {
            body["tools"] = json!([{"type":"function","function":{"name":"read"}}]);
            body["tool_choice"] = json!("none");
        }
        let res = send(body).await.unwrap();
        let status = res.status();
        let raw = res.text().await.unwrap();
        assert!(!raw.contains("private"));
        let result: Value = serde_json::from_str(&raw).unwrap();
        eprintln!(
            "structured {scenario} {status}, worker calls {}",
            count.load(Ordering::SeqCst)
        );
        if matches!(scenario, "ok" | "object") {
            assert_eq!(status, 200);
            assert_eq!(result["choices"][0]["message"]["content"], GOOD);
        } else {
            assert_eq!(status, 502);
            assert!(result.get("choices").is_none());
            assert_eq!(
                result["error"]["code"],
                if scenario == "refusal" {
                    "structured_output_refused"
                } else {
                    "structured_output_invalid"
                }
            );
        }
    }
    let mut body = payload("invalid");
    body["response_format"]["json_schema"]["strict"] = json!(false);
    let res = send(body).await.unwrap();
    assert_eq!(res.status(), 400);
    assert_eq!(
        res.json::<Value>().await.unwrap()["error"]["code"],
        "invalid_json_schema"
    );
    for (field, value) in [
        ("tools", json!([{}])),
        ("stream", json!("yes")),
        ("n", json!(2)),
    ] {
        let mut body = payload("invalid");
        body[field] = value;
        assert_eq!(send(body).await.unwrap().status(), 400);
    }
    assert_eq!(count.load(Ordering::SeqCst), 9);
    let totals = e.read(&h.client, "/nano/usage").await.unwrap()["totals"].clone();
    eprintln!("structured usage {totals}");
    assert_eq!(totals["requests"], 13);
    assert_eq!(totals["errors"], 11);
    assert_eq!(totals["input_tokens"], 64);
    assert_eq!(totals["output_tokens"], 16);
    live.close().await.unwrap();
    server.abort();
}

#[tokio::test]
async fn checked_chat_stream_holds_content_and_releases_admission() {
    use futures_util::StreamExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    const GOOD: &str = r#" {"answer":"private 校验"} "#;
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let (profile, _) = settings::desired(&Store::open(&h.root).unwrap()).unwrap();
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let key = api.key.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let release = Arc::new(tokio::sync::Notify::new());
    let wait = release.clone();
    let fmt = json!({"type":"json_schema","json_schema":{"name":"result","strict":true,"schema":{
        "type":"object","properties":{"answer":{"type":"string"}},"required":["answer"],"additionalProperties":false
    }}});
    let expected = fmt.clone();
    let handler = move |headers: HeaderMap, Json(input): Json<Value>| {
        assert!(bearer(&headers, &key));
        assert_eq!(input["stream"], true);
        assert_eq!(input["stream_options"]["include_usage"], true);
        counter.fetch_add(1, Ordering::SeqCst);
        let scenario = input["messages"][0]["content"].as_str().unwrap();
        if scenario == "object" {
            assert_eq!(input["response_format"], json!({"type":"json_object"}));
        } else {
            assert_eq!(input["response_format"], expected);
        }
        let frame = |choices: Value| {
            format!(
                "data: {}\r\n\r\n",
                json!({"id":"chatcmpl-fixture","created":1,"choices":choices})
            )
        };
        let mut first =
            frame(json!([{"index":0,"delta":{"role":"assistant","content":&GOOD[..12]}}]));
        first.push_str(&frame(json!([{"index":0,"delta":{"content":&GOOD[12..]}}])));
        let stop = frame(json!([{"index":0,"delta":{},"finish_reason":"stop"}]));
        let usage = format!(
            "data: {}\n\n",
            json!({"id":"chatcmpl-fixture","choices":[],"usage":{"prompt_tokens":5,"completion_tokens":3,"total_tokens":8,"prompt_tokens_details":{"cached_tokens":2}}})
        );
        let done = "data: [DONE]\n\n";
        let suffix = match scenario {
            "refusal" => {
                frame(json!([{"delta":{"refusal":"private refusal"},"finish_reason":"stop"}]))
            }
            "second" => {
                frame(json!([{"index":0,"delta":{}},{"index":1,"delta":{"content":"private"}}]))
            }
            "length" => frame(json!([{"delta":{},"finish_reason":"length"}])),
            "late" => format!("{stop}{}", frame(json!([{"delta":{"content":"private"}}]))),
            "broken" => format!("{}{stop}", frame(json!([{"delta":{"content":"oops"}}]))),
            "disconnect" => String::new(),
            "wrong-id" => stop.replace("chatcmpl-fixture", "other"),
            "tool" => {
                frame(json!([{"delta":{"tool_calls":[{"id":"private"}]},"finish_reason":"stop"}]))
            }
            "bad-index" => frame(json!([{"index":false,"delta":{},"finish_reason":"stop"}])),
            "missing-done" => format!("{stop}{usage}"),
            "missing-usage" => format!("{stop}{done}"),
            "bad-usage" => format!(
                "{stop}{}{done}",
                usage.replace("cached_tokens\":2", "cached_tokens\":9")
            ),
            "trailing" => format!(
                "{stop}{usage}{done}{}",
                frame(json!([{"delta":{"content":"private"}}]))
            ),
            "ok" | "object" | "cancel" => stop,
            _ => panic!("unexpected scenario"),
        };
        let tail = if matches!(
            scenario,
            "disconnect" | "bad-usage" | "missing-usage" | "missing-done" | "trailing"
        ) {
            suffix
        } else {
            format!("{suffix}{usage}{done}")
        };
        let block = matches!(scenario, "ok" | "cancel" | "refusal");
        let latch = wait.clone();
        async move {
            let source =
                futures_util::stream::once(async move { Ok::<_, std::convert::Infallible>(first) })
                    .chain(futures_util::stream::once(async move {
                        if block {
                            latch.notified().await;
                        }
                        Ok(tail)
                    }));
            Response::builder()
                .header("content-type", "text/event-stream; charset=utf-8")
                .body(Body::from_stream(source))
                .unwrap()
        }
    };
    let router = Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service.clone()).unwrap();
    for scenario in [
        "ok",
        "object",
        "refusal",
        "length",
        "second",
        "late",
        "broken",
        "disconnect",
        "trailing",
        "tool",
        "wrong-id",
        "bad-index",
        "missing-done",
        "missing-usage",
        "bad-usage",
        "cancel",
    ] {
        if scenario == "cancel" {
            let totals = e.read(&h.client, "/nano/usage").await.unwrap()["totals"].clone();
            eprintln!("stream usage before cancellation {totals}");
            assert_eq!(totals["requests"], 15);
            assert_eq!(totals["errors"], 13);
            assert_eq!(totals["input_tokens"], 25);
            assert_eq!(totals["output_tokens"], 15);
        }
        let mut body = json!({"messages":[{"role":"user","content":scenario}],"response_format":fmt,
             "stream":true,"stream_options":{"include_usage":true}});
        if scenario == "object" {
            body["response_format"] = json!({"type":"json_object"});
            body["stream_options"]["include_usage"] = json!(false);
        }
        let mut res = e
            .request(&h.client, Method::POST, "/v1/chat/completions")
            .json(&body)
            .send()
            .await
            .unwrap();
        eprintln!(
            "stream {scenario} HTTP {} calls {}",
            res.status(),
            calls.load(Ordering::SeqCst)
        );
        assert_eq!(res.status(), 200);
        assert_eq!(res.headers()["content-type"], "text/event-stream");
        if matches!(scenario, "ok" | "refusal" | "cancel") {
            assert!(tokio::time::timeout(Duration::from_millis(50), res.chunk())
                .await
                .is_err());
            assert_eq!(service.gate.stats()["active_requests"], 1);
            if scenario == "cancel" {
                drop(res);
                tokio::time::timeout(Duration::from_secs(2), async {
                    while service.gate.stats()["active_requests"] != 0 {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                })
                .await
                .unwrap();
                eprintln!("cancelled stream released admission");
                release.notify_one();
                continue;
            }
            release.notify_one();
        }
        let raw = res.text().await.unwrap();
        assert_eq!(service.gate.stats()["active_requests"], 0);
        let frames = raw
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .collect::<Vec<_>>();
        assert_eq!(frames.last(), Some(&"[DONE]"));
        eprintln!(
            "verified stream {scenario}, frames {}, private marker {}, admission {}",
            frames.len(),
            raw.contains("private"),
            service.gate.stats()["active_requests"]
        );
        let events = frames[..frames.len() - 1]
            .iter()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        if matches!(scenario, "ok" | "object") {
            let content = events
                .iter()
                .filter_map(|v| v["choices"][0]["delta"]["content"].as_str())
                .collect::<String>();
            assert_eq!(content, GOOD);
            assert_eq!(
                events
                    .iter()
                    .filter_map(|v| v["choices"][0]["finish_reason"].as_str())
                    .collect::<Vec<_>>(),
                ["stop"]
            );
            assert!(events
                .iter()
                .all(|v| v["id"] == "chatcmpl-fixture" && v["object"] == "chat.completion.chunk"));
            if scenario == "ok" {
                let usage = &events.last().unwrap()["usage"];
                assert_eq!(usage["total_tokens"], 8);
                assert_eq!(usage["prompt_tokens_details"]["cached_tokens"], 2);
            } else {
                assert!(events.iter().all(|v| v["usage"].is_null()));
            }
        } else {
            assert!(!raw.contains("private") && !raw.contains("finish_reason"));
            assert!(raw.starts_with("event: error\n"));
            assert_eq!(events.len(), 1);
            assert_eq!(
                events[0]["error"]["code"],
                if scenario == "refusal" {
                    "structured_output_refused"
                } else {
                    "structured_output_invalid"
                }
            );
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 16);
    live.close().await.unwrap();
    server.abort();
}

#[tokio::test]
async fn structured_responses_verify_before_delivery() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    const GOOD: &str = r#" { "result": "完成" } "#;
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let (profile, _) = settings::desired(&Store::open(&h.root).unwrap()).unwrap();
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let key = api.key.clone();
    let calls = Arc::new(AtomicUsize::new(0));
    let counter = calls.clone();
    let spec = json!({"name":"receipt","strict":true,"schema":{"type":"object","properties":{"result":{"type":"string"}},"required":["result"],"additionalProperties":false}});
    let mut schema = spec.clone();
    schema["type"] = json!("json_schema");
    let object = json!({"type":"json_object"});
    let handler = move |headers: HeaderMap, Json(body): Json<Value>| {
        assert!(bearer(&headers, &key));
        counter.fetch_add(1, Ordering::SeqCst);
        let scenario = body["messages"][0]["content"].as_str().unwrap();
        assert!(body.get("input").is_none() && body.get("text").is_none());
        if scenario == "followup" {
            assert!(body.get("tools").is_none());
            assert_eq!(body["tool_choice"], "none");
            assert_eq!(body["messages"][1]["tool_calls"][0]["id"], "read-1");
            assert_eq!(body["messages"][2]["role"], "tool");
            assert_eq!(body["messages"][2]["tool_call_id"], "read-1");
            assert_eq!(body["messages"][2]["content"], "ok");
        }
        if scenario == "object" {
            assert_eq!(body["response_format"], json!({"type":"json_object"}));
        } else {
            assert_eq!(
                body["response_format"],
                json!({"type":"json_schema","json_schema":spec})
            );
        }
        let mut part = json!({"role":"assistant","content":GOOD,"reasoning_content":"private"});
        let mut stop = "stop";
        match scenario {
            "schema" | "object" | "followup" | "missing_usage" | "wrong_total" => {}
            "wrong" => part["content"] = json!(r#"{"private":true}"#),
            "refusal" => part["refusal"] = json!("private"),
            "length" => stop = "length",
            "tool" => part["tool_calls"] = json!([{"id":"private"}]),
            "duplicate" => part["content"] = json!(r#"{"result":"private","resu\u006ct":"ok"}"#),
            _ => panic!("invalid request reached worker"),
        }
        let mut usage = json!({"prompt_tokens":5,"completion_tokens":3,"total_tokens":8});
        if scenario == "missing_usage" {
            usage = Value::Null;
        }
        if scenario == "wrong_total" {
            usage["total_tokens"] = json!(100);
        }
        let stream = body["stream"] == true;
        async move {
            if stream {
                let data = json!({"id":"reader","choices":[{"index":0,"delta":part,"finish_reason":stop}]});
                let counts = json!({"id":"reader","choices":[],"usage":usage});
                (
                    [("content-type", "text/event-stream")],
                    format!("data: {data}\n\ndata: {counts}\n\ndata: [DONE]\n\n"),
                )
                    .into_response()
            } else {
                Json(json!({"choices":[{"index":0,"message":part,"finish_reason":stop}],"usage":usage})).into_response()
            }
        }
    };
    let router = Router::new().route("/v1/chat/completions", axum::routing::post(handler));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service.clone()).unwrap();
    let send = |body: Value| {
        e.request(&h.client, Method::POST, "/v1/responses")
            .json(&body)
            .send()
    };
    for stream in [false, true] {
        for scenario in [
            "schema",
            "object",
            "followup",
            "wrong",
            "refusal",
            "length",
            "tool",
            "duplicate",
            "missing_usage",
            "wrong_total",
        ] {
            let fmt = if scenario == "object" {
                &object
            } else {
                &schema
            };
            let mut request =
                json!({"input":scenario,"store":false,"stream":stream,"text":{"format":fmt}});
            if scenario == "followup" {
                request["tool_choice"] = json!("none");
                request["tools"] = json!([{"type":"function","name":"read_ci_run"}]);
                request["input"] = json!([
                    {"role":"user","content":scenario},
                    {"type":"function_call","name":"read_ci_run","call_id":"read-1","arguments":"{}"},
                    {"type":"function_call_output","call_id":"read-1","output":"ok"}
                ]);
            }
            let reply = send(request).await.unwrap();
            let status = reply.status();
            let raw = reply.text().await.unwrap();
            eprintln!(
                "responses stream={stream} scenario={scenario} {status} calls={}",
                calls.load(Ordering::SeqCst)
            );
            let valid = matches!(scenario, "schema" | "object" | "followup");
            assert_eq!(status, if stream || valid { 200 } else { 502 });
            assert!(!raw.contains("private") && !raw.contains("chat.completion"));
            if !valid {
                assert!(
                    !raw.contains("完成")
                        && !raw.contains("response.completed")
                        && !raw.contains("output_text")
                );
                assert!(raw.contains(if scenario == "refusal" {
                    "structured_output_refused"
                } else {
                    "structured_output_invalid"
                }));
                if stream {
                    assert_eq!(raw.matches("event: response.failed\n").count(), 1);
                    assert!(raw.ends_with("data: [DONE]\n\n"));
                }
                continue;
            }
            let result: Value = if stream {
                let events: Vec<Value> = raw
                    .lines()
                    .filter_map(|l| l.strip_prefix("data: "))
                    .filter(|l| *l != "[DONE]")
                    .map(|l| serde_json::from_str(l).unwrap())
                    .collect();
                assert_eq!(events[0]["type"], "response.created");
                for (i, event) in events.iter().enumerate() {
                    assert_eq!(event["sequence_number"], i);
                }
                let deltas: Vec<_> = events
                    .iter()
                    .filter(|ev| ev["type"] == "response.output_text.delta")
                    .collect();
                assert_eq!(deltas.len(), 1);
                assert_eq!(deltas[0]["delta"], GOOD);
                let last = events.last().unwrap();
                assert_eq!(last["type"], "response.completed");
                assert_eq!(last["response"]["id"], events[0]["response"]["id"]);
                assert!(raw.ends_with("data: [DONE]\n\n"));
                last["response"].clone()
            } else {
                serde_json::from_str(&raw).unwrap()
            };
            assert_eq!(result["object"], "response");
            assert_eq!(result["status"], "completed");
            assert_eq!(
                result["tool_choice"],
                if scenario == "followup" {
                    "none"
                } else {
                    "auto"
                }
            );
            assert_eq!(&result["text"]["format"], fmt);
            assert_eq!(result["output"][0]["content"][0]["text"], GOOD);
            assert_eq!(result["usage"]["total_tokens"], 8);
        }
    }
    let totals = e.read(&h.client, "/nano/usage").await.unwrap()["totals"].clone();
    eprintln!("responses usage {totals}");
    // Eight complete usage records and five accepted streaming usage frames.
    assert_eq!(totals["input_tokens"], 65);
    assert_eq!(totals["output_tokens"], 39);
    assert_eq!(totals["requests"], 20);
    assert_eq!(totals["errors"], 14);
    let mut loose = schema.clone();
    loose["strict"] = json!(false);
    for options in [
        json!({"text":{"format":loose}}),
        json!({"text":{"format":object,"unknown":true}}),
        json!({"text":{"format":null}}),
        json!({"text":{"format":schema},"tools":[{"type":"function","name":"read"}]}),
        json!({"response_format":object}),
    ] {
        let mut body = options;
        body["input"] = json!("blocked");
        let loose_schema = body["text"]["format"]["strict"] == false;
        let reply = send(body).await.unwrap();
        assert_eq!(reply.status(), 400);
        if loose_schema {
            assert_eq!(
                reply.json::<Value>().await.unwrap()["error"]["code"],
                "invalid_json_schema"
            );
        }
    }
    assert_eq!(calls.load(Ordering::SeqCst), 20);
    assert_eq!(service.gate.stats()["active_requests"], 0);
    live.close().await.unwrap();
    server.abort();
}

#[tokio::test]
async fn request_traces_are_private_opt_in_and_redacted() {
    let temp = tempfile::tempdir().unwrap();
    let socket = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    socket.set_nonblocking(true).unwrap();
    let port = socket.local_addr().unwrap().port();
    let (h, e) = host(&temp.path().canonicalize().unwrap(), port);
    let db = Store::open(&h.root).unwrap();
    let (mut profile, _) = settings::desired(&db).unwrap();
    profile["port"] = json!(port);
    let mock = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let api = Endpoint::new(
        &format!("http://{}/v1", mock.local_addr().unwrap()),
        token::<32>(),
    )
    .unwrap();
    let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = calls.clone();
    let router=Router::new().route("/v1/chat/completions",axum::routing::post(move ||{
counter.fetch_add(1,std::sync::atomic::Ordering::SeqCst);
async {
        ([("x-request-id","private-secret")],Json(json!({"choices":[{"message":{"content":"answer-secret"}}],"usage":{"prompt_tokens":42,"completion_tokens":5,"prompt_tokens_details":{"cached_tokens":12},"private":"usage-secret"}})))
    }}));
    let server = tokio::spawn(async move { axum::serve(mock, router).await.unwrap() });
    let service = Service::new(&h, profile, worker::fixture(api).await, e.key.clone(), port);
    let live = Running::start(socket, service).unwrap();
    let list = || {
        console::handle(
            h.clone(),
            Request::get("/api/traces").body(Body::empty()).unwrap(),
        )
    };
    assert_eq!(list().await.into_response().status(), 200);
    let key = db.issue("client-secret").unwrap();
    let app = Endpoint::new(&e.url, key["key"].as_str().unwrap().into()).unwrap();
    let call = || {
        app.request(&h.client, Method::POST, "/v1/chat/completions")
            .json(&json!({"messages":[{"role":"user","content":"prompt-secret"}]}))
    };
    assert_eq!(
        call().send().await.unwrap().headers()["x-evoninfer-trace"],
        "off"
    );
    assert_eq!(
        e.read(&h.client, "/nano/traces").await.unwrap()["items"],
        json!([])
    );
    for request in [
        call().header("x-nano-trace", "yes"),
        call()
            .header("x-evoninfer-trace", "on")
            .header("x-nano-trace", "off"),
        call()
            .header("x-evoninfer-trace", "on")
            .header("x-evoninfer-trace", "on"),
    ] {
        assert_eq!(request.send().await.unwrap().status(), 400);
    }
    let reply = call().header("x-nano-trace", "on").send().await.unwrap();
    assert_eq!(reply.headers()["x-evoninfer-trace"], "on");
    assert_eq!(reply.headers()["x-nano-trace"], "on");
    let id = reply.headers()["x-request-id"].to_str().unwrap().to_owned();
    assert!(id.starts_with("req_") && id.len() == 36);
    assert!(reply.text().await.unwrap().contains("answer-secret"));
    let detail = format!("/nano/traces/{id}");
    let row = e.read(&h.client, &detail).await.unwrap();
    assert_eq!(
        e.read(&h.client, &format!("/evoninfer/traces/{id}"))
            .await
            .unwrap(),
        row
    );
    assert_eq!(row["id"], id);
    assert_eq!(row["input_tokens"], 42);
    assert_eq!(row["output_tokens"], 5);
    assert_eq!(row["native"]["cached_tokens"], 12);
    assert_eq!(row["status"], 200);
    assert!(row["total_ms"].as_f64().unwrap() >= row["queue_ms"].as_f64().unwrap());
    for (method, route) in [
        (Method::GET, detail.as_str()),
        (Method::GET, "/nano/traces"),
        (Method::PUT, "/nano/tracing"),
        (Method::DELETE, "/nano/traces"),
    ] {
        assert!(!app
            .request(&h.client, method, route)
            .json(&json!({"enabled":true}))
            .send()
            .await
            .unwrap()
            .status()
            .is_success());
    }
    let toggle = |v: Value| {
        e.request(&h.client, Method::PUT, "/nano/tracing")
            .json(&json!({"enabled":v}))
    };
    assert_eq!(toggle(json!(1)).send().await.unwrap().status(), 400);
    assert_eq!(toggle(json!(true)).send().await.unwrap().status(), 200);
    assert_eq!(db.get("tracing", Value::Null).unwrap(), true);
    assert_eq!(
        e.read(&h.client, "/nano/diagnostics").await.unwrap()["tracing"],
        true
    );
    assert_eq!(
        call()
            .header("x-evoninfer-trace", "off")
            .send()
            .await
            .unwrap()
            .headers()["x-nano-trace"],
        "off"
    );
    let err = app
        .request(&h.client, Method::GET, "/v1/path-secret?query=secret")
        .send()
        .await
        .unwrap();
    assert_eq!(err.status(), 404);
    let rows = db
        .rows("SELECT body FROM traces ORDER BY seq DESC")
        .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["status"], 404);
    assert_eq!(rows[0]["route"], "unknown");
    assert_eq!(rows[1], row);
    let raw = serde_json::to_string(&rows).unwrap();
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    println!("owner trace metadata {}", raw);
    let inspect = console::handle(
        h.clone(),
        Request::get(format!("/api/traces/{id}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await
    .unwrap();
    let data = axum::body::to_bytes(inspect.into_body(), 65536)
        .await
        .unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&data).unwrap(), row);
    assert!(db.revoke(key["id"].as_str().unwrap()).unwrap());
    assert_eq!(
        call()
            .header("x-evoninfer-trace", "on")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        db.rows("SELECT body FROM traces ORDER BY seq DESC")
            .unwrap(),
        rows
    );
    assert_eq!(calls.load(std::sync::atomic::Ordering::SeqCst), 3);
    for needle in ["secret", &app.key, &e.key] {
        assert!(!raw.contains(needle));
    }
    db.0.execute_batch("WITH RECURSIVE records(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM records WHERE n<101) INSERT INTO traces(id,body) SELECT n,n FROM records").unwrap();
    let recent = e.read(&h.client, "/nano/traces").await.unwrap();
    assert_eq!(recent["items"], json!((2..=101).rev().collect::<Vec<_>>()));
    assert_eq!(
        e.request(&h.client, Method::DELETE, "/nano/traces")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(db.rows("SELECT body FROM traces").unwrap().is_empty());
    assert_eq!(
        e.request(&h.client, Method::GET, &detail)
            .send()
            .await
            .unwrap()
            .status(),
        404
    );
    live.close().await.unwrap();
    server.abort();
}
