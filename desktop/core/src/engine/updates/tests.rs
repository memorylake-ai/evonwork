use super::*;
use std::fs;
use tokio::time::timeout;

const TOP: &str = "v2.10.0-lts";
const BYTES: &[u8] = b"fixture-archive";
fn release(tag: &str) -> Value {
    json!({"tag_name":tag,"draft":false,"prerelease":false,"assets":[{
        "name":name(tag),"digest":format!("sha256:{}",state::hex(&Sha256::digest(BYTES)))
    }]})
}

async fn fixture(
    second: Value,
    bytes: &'static [u8],
) -> (Source, Arc<Mutex<Vec<String>>>, JoinHandle<()>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let source = Source {
        list: format!("{url}/list"),
        files: format!("{url}/files"),
    };
    let calls = Arc::new(Mutex::new(Vec::new()));
    let record = calls.clone();
    let router = Router::new().fallback(move |req: Request| {
        let second = second.clone();
        let path = req.uri().to_string();
        record.lock().unwrap().push(path.clone());
        async move {
            assert_eq!(req.method(), Method::GET);
            assert!(req.headers().get("authorization").is_none());
            assert!(req.headers().get("cookie").is_none());
            match path.as_str() {
                "/list?per_page=100&page=1" => {
                    let mut rows = vec![release(TAG); 100];
                    rows[4] = release("v2.9.0-lts");
                    rows[0] = release("v4.0.0-lts");
                    rows[0]["draft"] = json!(true);
                    rows[1] = release("v5.0.0-lts");
                    rows[1]["prerelease"] = json!(true);
                    rows[2] = release("v6.0.0");
                    rows[3] = release("v07.0.0-lts");
                    Json(rows).into_response()
                }
                "/list?per_page=100&page=2" => Json(json!([second])).into_response(),
                _ if path == format!("/files/{TOP}/{}", name(TOP)) => bytes.into_response(),
                _ => StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (source, calls, server)
}

async fn wait(updates: &Updates) {
    let task = updates.task.lock().unwrap().take().unwrap();
    timeout(Duration::from_secs(5), task)
        .await
        .unwrap()
        .unwrap();
}

#[tokio::test]
async fn lts_preference_uses_only_newest_inert_archive_and_rechecks_cache() {
    let root = tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap();
    let root = root.path();
    let db = Store::open(root).unwrap();
    let (source, calls, server) = fixture(release(TOP), BYTES).await;
    let updates = Updates {
        source: Some(source),
        ..Default::default()
    };
    let request = |url, pref| updates.configure(&db, root, url, pref).unwrap();
    request("https://example.invalid/v1", None);
    request(upstream::LOCAL, Some(false));
    request(upstream::LOCAL, None);
    assert!(updates.task.lock().unwrap().is_none());
    assert!(calls.lock().unwrap().is_empty());
    request(upstream::LOCAL, Some(true));
    request(upstream::LOCAL, None);
    wait(&updates).await;
    assert_eq!(calls.lock().unwrap().len(), 3);
    let info = status(&db, true).unwrap();
    assert_eq!(info["tag"], TAG);
    assert_eq!(info["candidate"], TOP);
    assert_eq!(info["state"], "ready");
    let folder = root.join("engine-downloads");
    let file = folder.join(name(TOP));
    assert_eq!(fs::read(&file).unwrap(), BYTES);
    assert_eq!(file.metadata().unwrap().mode() & 0o777, 0o600);
    request(upstream::LOCAL, None);
    assert!(updates.task.lock().unwrap().is_none());
    assert_eq!(calls.lock().unwrap().len(), 3);
    db.set("engine_lts_checked_at", &json!(state::now() / 1000 - 86400))
        .unwrap();
    request(upstream::LOCAL, None);
    wait(&updates).await;
    assert_eq!(calls.lock().unwrap().len(), 5);
    fs::write(&file, b"damaged").unwrap();
    db.set("engine_lts_checked_at", &json!(0)).unwrap();
    request(upstream::LOCAL, None);
    wait(&updates).await;
    assert_eq!(calls.lock().unwrap().len(), 8);
    assert_eq!(fs::read(&file).unwrap(), BYTES);
    assert_eq!(fs::read_dir(folder).unwrap().count(), 1);
    assert!(!root.join("models").exists());
    server.abort();
}

#[tokio::test]
async fn lts_rejects_ambiguous_assets_and_corrupt_bytes_without_fallback() {
    for tag in [
        "v9.1.00-lts",
        "v9.0.1-lts-rc1",
        "main",
        "9.1.0-lts",
        "v+9.0.0-lts",
    ] {
        assert!(version(tag).is_none());
    }
    let mut duplicate = release(TOP);
    duplicate["assets"] = json!([duplicate["assets"][0], duplicate["assets"][0]]);
    let mut missing = release(TOP);
    missing["assets"] = json!([]);
    let mut malformed = release(TOP);
    malformed["assets"][0]["digest"] = json!("sha256:bogus");
    for (row, count) in [
        (release("v2.9.0-lts"), 2),
        (missing, 2),
        (duplicate, 2),
        (malformed, 2),
        (release(TOP), 3),
    ] {
        let root = tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap();
        let db = Store::open(root.path()).unwrap();
        let (source, calls, server) = fixture(row, b"altered").await;
        let result = source.stage(root.path()).await;
        assert!(result.is_err());
        publish(root.path(), result).unwrap();
        assert_eq!(calls.lock().unwrap().len(), count);
        let info = status(&db, true).unwrap();
        assert_eq!(info["state"], "unavailable");
        assert!(info["candidate"].is_null());
        assert!(db
            .get("engine_lts_checked_at", Value::Null)
            .unwrap()
            .is_null());
        let dir = root.path().join("engine-downloads");
        assert!(!dir.exists() || fs::read_dir(dir).unwrap().next().is_none());
        server.abort();
    }
}

#[tokio::test]
async fn lts_disable_cancels_inflight_and_discards_pending_publication() {
    let root = tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap();
    let db = Store::open(root.path()).unwrap();
    let (source, _, server) = fixture(release(TOP), BYTES).await;
    let result = source.stage(root.path()).await;
    assert!(matches!(result, Ok(Some(_))));
    server.abort();
    let pending = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let updates = Updates {
        source: Some(Source {
            list: format!("http://{}/list", pending.local_addr().unwrap()),
            files: String::new(),
        }),
        ..Default::default()
    };
    updates
        .configure(&db, root.path(), upstream::LOCAL, None)
        .unwrap();
    let (mut stream, _) = timeout(Duration::from_secs(5), pending.accept())
        .await
        .unwrap()
        .unwrap();
    updates
        .configure(&db, root.path(), upstream::LOCAL, Some(false))
        .unwrap();
    use tokio::io::AsyncReadExt;
    let mut body = Vec::new();
    timeout(Duration::from_secs(5), stream.read_to_end(&mut body))
        .await
        .unwrap()
        .unwrap();
    publish(root.path(), result).unwrap();
    assert!(fs::read_dir(root.path().join("engine-downloads"))
        .unwrap()
        .next()
        .is_none());
    let info = status(&db, true).unwrap();
    assert_eq!(info["enabled"], false);
    assert!(info["candidate"].is_null());
    assert_eq!(info["state"], "pending");
}

#[tokio::test]
async fn lts_no_newer_stable_clears_outdated_receipt_without_download() {
    let root = tempfile::tempdir_in(env::temp_dir().canonicalize().unwrap()).unwrap();
    let db = Store::open(root.path()).unwrap();
    db.set("engine_lts_staged", &json!(TAG)).unwrap();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let source = Source {
        list: format!("http://{}/list", listener.local_addr().unwrap()),
        files: String::new(),
    };
    let router = Router::new().route(
        "/list",
        axum::routing::get(|| async {
            Json(json!([
                release(TAG),
                release("v0.0.1-lts"),
                release("v99.9.9")
            ]))
        }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let result = source.stage(root.path()).await;
    assert!(matches!(result, Ok(None)));
    publish(root.path(), result).unwrap();
    let info = status(&db, true).unwrap();
    assert_eq!(info["state"], "current");
    assert!(info["candidate"].is_null());
    assert!(!root.path().join("engine-downloads").exists());
    server.abort();
}
