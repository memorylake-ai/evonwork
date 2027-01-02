use super::*;
use crate::engine::tests::process;
use tokio::time::{sleep, timeout};
const SUBMIT: &str = "/api/setup/start";
const REVIEW: &str = "/api/setup/review";

async fn finished(h: &Arc<Host>) -> Result<Value> {
    timeout(Duration::from_secs(12), async {
        while h.engine.job()["state"] == "running" || h.engine.current.try_lock().is_err() {
            sleep(Duration::from_millis(10)).await;
        }
        h.engine.job()
    })
    .await
    .map_err(Into::into)
}

#[tokio::test]
#[ignore = "run by make rust-work-webkit with Node and WebKit installed"]
async fn desktop_background_switch_in_webkit_retry() -> Result<()> {
    switch_case("webkit").await
}

async fn click_retry(h: &Arc<Host>, socket: TcpListener) -> Result<()> {
    use std::future::IntoFuture;
    let router = Router::new().fallback(crate::serve).with_state(h.clone());
    let server = tokio::spawn(axum::serve(socket, router).into_future());
    let result = tokio::process::Command::new("node")
        .arg("tests/profile-retry.mjs")
        .env("EVONWORK_FIXTURE_URL", h.launch())
        .kill_on_drop(true)
        .status()
        .await;
    server.abort();
    ensure!(result?.success(), "WebKit retry failed");
    Ok(())
}

#[tokio::test]
async fn refused_registration() -> Result<()> {
    switch_case("competing").await?;
    switch_case("denied").await
}

#[tokio::test]
async fn reviewed_background_switch() -> Result<()> {
    for mode in [
        "pass",
        "settings",
        "selection",
        "disabled",
        "no-proof",
        "restore",
    ] {
        switch_case(mode).await?;
    }
    Ok(())
}

async fn switch_case(mode: &str) -> Result<()> {
    let reject = mode != "pass";
    let mut f = Fixture::new()?;
    Arc::get_mut(&mut f.job).unwrap().package = process::tiny()?;
    let root = &f.job.root;
    fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
    let dir = process::install_reader(root);
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let (old, listener) = f.running(api.clone()).await?;
    let socket = TcpListener::bind("127.0.0.1:0").await?;
    let h = desktop(&f, socket.local_addr()?.port());
    let original = f.db.get("setup_last_ready", Value::Null)?;
    let selection = f.db.get("background_selection", Value::Null)?;
    let mut lib = f.db.get("model_profiles_v1", Value::Null)?;
    let plan =
        profiles::review_package(&f.db, root, &json!({"context":16384}), process::tiny()?).unwrap();
    assert_eq!(plan["download"], 0);
    assert_eq!(plan["blocks"], json!([]));
    lib["default"] = Value::Null;
    lib["items"].as_array_mut().unwrap().push(
        json!({"id":"b","name":"Second","revision":2,"prepared":true,"choice":plan["choice"]}),
    );
    f.db.set("model_profiles_v1", &lib)?;
    let (code, review) = request(&h, REVIEW, Some(plan["choice"].clone())).await;
    assert_eq!(code, 200);
    let body = json!({"accept_trial":true,"profile_id":"b","profile_revision":2,"choice":plan["choice"],"token":plan["token"],"confirmation":format!("Switch reviewed IQ1 from {}",old.id),"switch_runtime":old.id});
    if matches!(mode, "denied" | "competing" | "webkit") {
        let flag = if mode == "webkit" { "denied" } else { mode };
        fs::write(root.join(flag), b"")?;
        assert_eq!(request(&h, SUBMIT, Some(body)).await.0, 200);
        let failure = finished(&h).await?;
        timeout(Duration::from_secs(4), listener).await???;
        assert_eq!(failure["state"], "failed");
        assert_eq!(f.db.get("background_drained", Value::Null)?, old.id);
        assert!(!old.worker.lock().await.alive());
        assert_eq!(f.calls().matches("bootstrap").count(), 2);
        assert_eq!(f.calls().matches("bootout").count(), 1);
        assert_eq!(f.db.get("setup_last_ready", Value::Null)?, original);
        assert_eq!(f.db.get("background_selection", Value::Null)?, selection);
        assert!(f.db.get(trial::KEY, Value::Null)?.is_null());
        assert!(!root.join("starts").exists());
        assert!(f.db.get("model_profiles_v1", Value::Null)?["items"][1]["verified"].is_null());
        assert_eq!(reports::history(&f.db).unwrap()[0]["status"], "fail");
        eprintln!(
            "mode={mode} detail={} offer={} automatic_retry=0 attempted_registrations=2 unloads=1",
            failure["detail"], failure["retry_previous"]
        );
        if mode == "competing" {
            assert!(f.job.status().await?.loaded);
            assert_ne!(failure["retry_previous"], true);
            assert_eq!(request(&h, START, Some(json!({}))).await.0, 409);
            assert!(f.job.status().await?.loaded);
            assert_eq!(f.calls().matches("bootout").count(), 1);
            return Ok(());
        }
        assert!(!f.job.status().await?.installed);
        fs::remove_file(root.join(flag))?;
        let approval = json!({"retry_switch":failure["id"]});
        assert_eq!(failure["detail"], startup::SWITCH_REFUSED);
        assert_eq!(
            failure["selfcheck"]["checks"][0]["message"],
            failure["detail"]
        );
        assert_eq!(
            request(&h, START, Some(json!({"retry_switch":"old"})))
                .await
                .0,
            409
        );
        let prefs = f.db.get("engine_preferences", Value::Null)?;
        let mut changed = prefs.clone();
        changed["revision"] = json!(8);
        f.db.set("engine_preferences", &changed)?;
        assert_eq!(request(&h, START, Some(approval.clone())).await.0, 409);
        f.db.set("engine_preferences", &prefs)?;
        let mut edited = lib.clone();
        edited["items"][0]["verified"] = Value::Null;
        f.db.set("model_profiles_v1", &edited)?;
        assert_eq!(request(&h, START, Some(approval.clone())).await.0, 409);
        f.db.set("model_profiles_v1", &lib)?;
        f.db.set("background_enabled", &json!(false))?;
        assert_eq!(request(&h, START, Some(approval.clone())).await.0, 409);
        f.db.set("background_enabled", &json!(true))?;
        assert_eq!(f.calls().matches("bootstrap").count(), 2);
        let retry = async {
            if mode == "webkit" {
                f.db.set("studio_mode", &json!("server"))?;
                f.db.set("workspace_guide_seen", &json!(true))?;
                click_retry(&h, socket).await?;
                Ok::<_, anyhow::Error>(request(&h, LOCAL, None).await)
            } else {
                Ok(request(&h, START, Some(approval.clone())).await)
            }
        };
        let serve = async {
            f.replacement(3).await?;
            f.listener(api).await
        };
        let (response, restored) = timeout(Duration::from_secs(24), async {
            tokio::join!(retry, serve)
        })
        .await?;
        let (status, reply) = response?;
        let (new, task) = restored?;
        assert_eq!(status, 200);
        assert_ne!(new.id, old.id);
        assert_eq!(reply["runtime_id"], new.id);
        assert_eq!(request(&h, LOCAL, None).await.1["runtime_id"], new.id);
        assert_eq!(
            request(&h, "/api/diagnostics", None).await.1["context"],
            32768
        );
        assert_eq!(f.calls().matches("bootstrap").count(), 3);
        assert_eq!(f.calls().matches("bootout").count(), 1);
        assert!(h.engine.job().is_null());
        assert_eq!(reports::history(&f.db).unwrap()[0]["status"], "fail");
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
        timeout(Duration::from_secs(4), task).await???;
        assert_eq!(request(&h, START, Some(approval)).await.0, 409);
        assert_eq!(f.calls().matches("bootstrap").count(), 3);
        eprintln!("stale=409 revision=409 edited=409 disabled=409 replay=409");
        eprintln!("manual=200 attempts=3 before_stop_unloads=1 fresh=true context=32768 failed_report=true");
        assert_eq!(failure["retry_previous"], true);
        return Ok(());
    }
    for (field, value) in [
        ("switch_runtime", Value::Null),
        ("switch_runtime", json!("stale")),
        ("accept_trial", json!(false)),
        ("confirmation", json!("Start reviewed IQ1")),
        ("profile_revision", json!(1)),
        ("profile_revision", Value::Null),
    ] {
        let mut invalid = body.clone();
        invalid[field] = value;
        assert_eq!(request(&h, SUBMIT, Some(invalid)).await.0, 409);
    }
    let waiting = old.gate.register(true).unwrap();
    let (code, reply) = request(&h, SUBMIT, Some(body.clone())).await;
    eprintln!(
        "review_listening={} busy_submit={} error={}",
        review["listening"],
        code.as_u16(),
        reply["error"]["message"]
    );
    assert_eq!(code, 200);
    {
        let job = finished(&h).await?;
        assert_eq!(job["state"], "failed");
        assert_eq!(job["detail"], startup::ACTIVE);
    }
    drop(waiting);
    lib["default"] = json!("a");
    f.db.set("model_profiles_v1", &lib)?;
    assert_eq!(request(&h, SUBMIT, Some(body.clone())).await.0, 200);
    assert_eq!(finished(&h).await?["state"], "failed");
    lib["default"] = Value::Null;
    f.db.set("model_profiles_v1", &lib)?;
    let shard = dir.join(&f.job.package.files[0].0);
    let data = fs::read(&shard)?;
    fs::write(&shard, vec![9; data.len()])?;
    assert_eq!(request(&h, SUBMIT, Some(body.clone())).await.0, 200);
    let failed = finished(&h).await?;
    assert_eq!(failed["state"], "failed");
    assert_eq!(failed["detail"], startup::CHECK);
    fs::write(&shard, data)?;
    assert_eq!(f.db.get("setup_last_ready", Value::Null)?, original);
    eprintln!("invalid=6 busy_terminal=failed pinned=failed corrupt=failed unloads=0");
    assert!(!f.calls().contains("bootout"));
    assert!(old.worker.lock().await.alive());
    let (code, reply) = request(&h, SUBMIT, Some(body.clone())).await;
    eprintln!(
        "idle_submit={} error={} unloads={}",
        code.as_u16(),
        reply["error"]["message"],
        f.calls().matches("bootout").count()
    );
    assert_eq!(code, 200);
    assert_eq!(review["listening"], true);
    assert_eq!(review["confirmation"], body["confirmation"]);
    assert_eq!(review["token"], body["token"]);
    assert_eq!(review["download"], 0);
    assert_eq!(reply["switch_runtime"], old.id);
    f.replacement(2).await?;
    timeout(Duration::from_secs(4), listener).await???;
    assert!(!old.worker.lock().await.alive());
    assert_eq!(f.db.get("setup_last_ready", Value::Null)?, original);
    assert!(f.db.get("model_profiles_v1", Value::Null)?["items"][1]["verified"].is_null());
    let (path, mut p, trial) = f.job.login(settings::physical_bytes()).await?;
    assert_eq!(path, dir);
    assert_eq!(p["context"], 16384);
    assert_eq!(trial["approved"]["switch_runtime"], old.id);
    p["background_service"] = json!(true);
    let mut binding = f.binding()?;
    let id = binding.id.clone();
    binding.trial = trial;
    if reject {
        fs::write(root.join("bad-ticket"), b"")?;
        fs::write(root.join("hold"), b"")?;
    }
    let prepared = process::prepare(root, dir.clone()).await?;
    let next = tokio::spawn(async move {
        serve::run_bound(&binding, p, &Manager::default(), async { Ok(prepared) }).await
    });
    if reject {
        timeout(Duration::from_secs(5), async {
            while f.calls().matches("bootout").count() < 2 {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await?;
        assert_eq!(f.calls().matches("bootstrap").count(), 2);
        assert_ne!(f.db.get("background_selection", Value::Null)?, selection);
        assert_eq!(f.db.get("background_review", Value::Null)?[0], "b");
        if mode == "settings" {
            let mut prefs = f.db.get("engine_preferences", Value::Null)?;
            prefs["revision"] = json!(8);
            f.db.set("engine_preferences", &prefs)?;
        } else if mode == "no-proof" {
            // Leave the previous reader's cleanup marker in place, even
            // though the candidate will release its port and exit.
            f.db.0.execute_batch(
                "CREATE TRIGGER drop_cleanup BEFORE INSERT ON settings
                WHEN NEW.key = 'background_drained' BEGIN SELECT RAISE(IGNORE); END;",
            )?;
        } else if mode == "disabled" {
            f.db.set("background_enabled", &json!(false))?;
        } else if mode == "selection" {
            f.db.set("background_selection", &json!("changed"))?;
        }
        fs::remove_file(root.join("hold"))?;
        let _ = timeout(Duration::from_secs(4), next).await??;
        fs::File::open(root.join("reader.lock"))?.try_lock()?;
        assert_eq!(fs::read(root.join("starts"))?, b"x");
        if mode == "restore" {
            tokio::select! {
                ready = f.replacement(3) => ready?,
                failure = finished(&h) => {
                    let job = failure?;
                    eprintln!("failure={} restored={} registrations={} saved_review={} drained={}",job["state"],job["restored"],f.calls().matches("bootstrap").count(),f.db.get("background_review",Value::Null)?[0],f.db.get("background_drained",Value::Null)?==id);
                    anyhow::bail!("Missing recovery");
                }
            }
            // Bootstrap precedes the registration commit. Login waits on its lock.
            let (path, mut profile, pending) = f.job.login(settings::physical_bytes()).await?;
            assert_eq!(h.engine.job()["state"], "running");
            assert_eq!(f.db.get("background_drained", Value::Null)?, id);
            assert_eq!(f.db.get("background_selection", Value::Null)?, selection);
            assert!(restart_reviewed(&f.db, &original));

            assert_eq!(path, dir);
            assert!(pending.is_null());
            assert_eq!(profile["context"], 32768);
            profile["background_service"] = json!(true);
            let restored = f.binding()?;
            let fresh = restored.id.clone();
            assert_ne!(fresh, old.id);
            assert_ne!(fresh, id);
            let prepared = process::prepare(root, path).await?;
            let reader = tokio::spawn(async move {
                serve::run_bound(&restored, profile, &Manager::default(), async {
                    Ok(prepared)
                })
                .await
            });
            let job = finished(&h).await?;
            assert_eq!(job["state"], "failed");
            assert_eq!(job["restored"], true);
            assert_eq!(
                job["selfcheck"]["decision"],
                "The previous profile was restored."
            );
            assert_eq!(request(&h, LOCAL, None).await.1["runtime_id"], fresh);
            assert_eq!(
                request(&h, "/api/diagnostics", None).await.1["context"],
                32768
            );
            assert_eq!(f.calls().matches("bootstrap").count(), 3);
            assert_eq!(f.calls().matches("bootout").count(), 2);
            assert_eq!(fs::read(root.join("starts"))?, b"xx");
            eprintln!("restored=true context=32768 fresh_runtime=true registrations=3 before_stop_unloads=2 candidate=failed");
            assert_eq!(
                request(&h, LOCAL, Some(json!({"action":"stop","runtime_id":fresh})))
                    .await
                    .0,
                200
            );
            timeout(Duration::from_secs(4), reader).await???;
        } else {
            let job = finished(&h).await?;
            assert_eq!(job["state"], "failed");
            assert_eq!(job["restored"], false);
            if mode == "no-proof" {
                assert_eq!(f.db.get("background_drained", Value::Null)?, old.id);
            }
            if mode == "disabled" {
                assert_eq!(f.db.get("background_enabled", Value::Null)?, false);
            }
            assert_eq!(f.calls().matches("bootstrap").count(), 2);
            assert_eq!(f.calls().matches("bootout").count(), 2);
            assert_eq!(fs::read(root.join("starts"))?, b"x");
        }
        assert_eq!(reports::history(&f.db).unwrap()[0]["status"], "fail");
        assert_eq!(f.db.get("setup_last_ready", Value::Null)?, original);
        assert!(f.db.get("model_profiles_v1", Value::Null)?["items"][1]["verified"].is_null());
        assert!(f.db.get(trial::KEY, Value::Null)?.is_null());
        fs::File::open(root.join("reader.lock"))?.try_lock()?;
        let _port = TcpListener::bind(("127.0.0.1", f.port)).await?;
        eprintln!("mode={mode} bad_ticket=failed previous_preserved=true verified=false starts={} unloads={} released=true",fs::read(root.join("starts"))?.len(),f.calls().matches("bootout").count());
        return Ok(());
    }
    let job = finished(&h).await?;
    assert_eq!(job["state"], "ready", "{}", job["detail"]);
    let saved = f.db.get("setup_last_ready", Value::Null)?;
    assert_eq!(saved["profile_id"], "b");
    assert_eq!(saved["result"]["runtime_id"], id);
    assert_eq!(saved["result"]["text"], "42");
    assert_eq!(saved["result"]["tool_requests"], 2);
    assert_eq!(
        f.db.get("model_profiles_v1", Value::Null)?["items"][1]["verified"]["fingerprint"],
        plan["token"]
    );
    assert!(f.job.login(settings::physical_bytes()).await?.2.is_null());
    let live = request(&h, LOCAL, None).await.1;
    assert_eq!(live["runtime_id"], id);
    assert_eq!(
        request(&h, "/api/diagnostics", None).await.1["context"],
        16384
    );
    assert_eq!(request(&h, SUBMIT, Some(body)).await.0, 409);
    assert_eq!(f.calls().matches("bootstrap").count(), 2);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    assert_eq!(fs::read(root.join("starts"))?, b"x");
    assert_eq!(
        request(&h, LOCAL, Some(json!({"action":"stop","runtime_id":id})))
            .await
            .0,
        200
    );
    timeout(Duration::from_secs(4), next).await???;
    eprintln!("unloads=1 old_alive=false starts=1 verified=true new_runtime=true context=16384 text=42 tools=2 replay=409");
    Ok(())
}
