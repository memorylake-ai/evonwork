use super::*;
use crate::engine::tests::process;
use tokio::time::{sleep, timeout};
const SUBMIT: &str = "/api/setup/start";
const REVIEW: &str = "/api/setup/review";

async fn finished(h: &Arc<Host>) -> Result<Value> {
    timeout(Duration::from_secs(6), async {
        while h.engine.job()["state"] == "running" || h.engine.current.try_lock().is_err() {
            sleep(Duration::from_millis(10)).await;
        }
        h.engine.job()
    })
    .await
    .map_err(Into::into)
}

#[tokio::test]
async fn reviewed_background_switch() -> Result<()> {
    switch_case(false).await?;
    switch_case(true).await
}

async fn switch_case(reject: bool) -> Result<()> {
    let mut f = Fixture::new()?;
    Arc::get_mut(&mut f.job).unwrap().package = process::tiny()?;
    let root = &f.job.root;
    fs::set_permissions(root, fs::Permissions::from_mode(0o700))?;
    let dir = process::install_reader(root);
    let mock = TcpListener::bind("127.0.0.1:0").await?;
    let api = Endpoint::new(&format!("http://{}/v1", mock.local_addr()?), token::<32>())?;
    let (old, listener) = f.running(api).await?;
    let h = desktop(&f, 0);
    let original = f.db.get("setup_last_ready", Value::Null)?;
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
    }
    let prepared = process::prepare(root, dir).await?;
    let next = tokio::spawn(async move {
        serve::run_bound(&binding, p, &Manager::default(), async { Ok(prepared) }).await
    });
    let job = finished(&h).await?;
    if reject {
        assert_eq!(job["state"], "failed");
        let _ = timeout(Duration::from_secs(4), next).await??;
        assert_eq!(reports::history(&f.db).unwrap()[0]["status"], "fail");
        assert_eq!(f.db.get("setup_last_ready", Value::Null)?, original);
        assert!(f.db.get("model_profiles_v1", Value::Null)?["items"][1]["verified"].is_null());
        assert!(f.db.get(trial::KEY, Value::Null)?.is_null());
        assert_eq!(fs::read(root.join("starts"))?, b"x");
        assert_eq!(f.calls().matches("bootout").count(), 2);
        fs::File::open(root.join("reader.lock"))?.try_lock()?;
        let _port = TcpListener::bind(("127.0.0.1", f.port)).await?;
        eprintln!("bad_ticket=failed previous_preserved=true verified=false starts=1 unloads=2 released=true");
        return Ok(());
    }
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
