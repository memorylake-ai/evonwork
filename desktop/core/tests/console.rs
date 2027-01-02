use reqwest::{Client, RequestBuilder, Response};
use serde_json::{json, Value};
use std::{path::Path, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, Command},
    time::timeout,
};

struct Console {
    child: Child,
    base: String,
    http: Client,
    cookie: String,
}
impl Console {
    async fn new(home: &Path, env: &[(&str, &str)]) -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_evoninfer-client-host"))
            .env_clear()
            .env("HOME", home)
            .env("PATH", "")
            .env("EVONWORK_WINDOW_LIFELINE_FD", "0")
            .envs(env.iter().copied())
            .current_dir(home)
            .args(["console", "--desktop", "--port", "0"])
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        timeout(
            Duration::from_secs(10),
            BufReader::new(child.stdout.take().unwrap()).read_line(&mut line),
        )
        .await
        .unwrap()
        .unwrap();
        let hello: Value = serde_json::from_str(&line).unwrap();
        let (base, ticket) = hello["launch_url"]
            .as_str()
            .unwrap()
            .split_once("/#ticket=")
            .unwrap();
        let http = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        let login = || {
            http.post(format!("{base}/api/session"))
                .header("x-nano-ui", "1")
                .json(&json!({"ticket":ticket}))
        };
        let res = login().send().await.unwrap().error_for_status().unwrap();
        let set = res.headers()["set-cookie"].to_str().unwrap();
        assert!(set.contains("HttpOnly") && set.contains("SameSite=Strict"));
        let cookie = set.split(';').next().unwrap().to_owned();
        assert_eq!(login().send().await.unwrap().status(), 401);
        Self {
            child,
            base: base.to_owned(),
            http,
            cookie,
        }
    }
    fn req(&self, m: &str, p: &str) -> RequestBuilder {
        self.http
            .request(m.parse().unwrap(), format!("{}{p}", self.base))
            .header("cookie", &self.cookie)
            .header("x-nano-ui", "1")
    }
    async fn get(&self, p: &str) -> Value {
        json_body(self.req("GET", p).send().await.unwrap()).await
    }
    async fn post(&self, p: &str, b: Value) -> Response {
        self.req("POST", p).json(&b).send().await.unwrap()
    }
    async fn stop(mut self) {
        drop(self.child.stdin.take());
        assert!(timeout(Duration::from_secs(4), self.child.wait())
            .await
            .unwrap()
            .unwrap()
            .success());
    }
}
async fn json_body(r: Response) -> Value {
    r.error_for_status().unwrap().json().await.unwrap()
}

#[tokio::test]
async fn desktop_login_origin_revision_restart_and_cleanup() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(tmp.path(), &[]).await;
    assert_eq!(
        c.http
            .get(format!("{}/api/workspace", c.base))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    for (k, v) in [
        ("origin", "http://127.0.0.1:1"),
        ("host", "example.net"),
        ("sec-fetch-site", "cross-site"),
    ] {
        assert_eq!(
            c.req("GET", "/api/workspace")
                .header(k, v)
                .send()
                .await
                .unwrap()
                .status(),
            403
        );
    }
    let mut s = c.get("/api/settings").await;
    s["profile"]["max_tokens"] = json!(8000);
    let (a, b) = tokio::join!(
        c.post("/api/settings", s.clone()),
        c.post("/api/settings", s)
    );
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    c.stop().await;
    assert!(std::fs::read_dir(tmp.path().join(".evoninfer"))
        .unwrap()
        .all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("console-")));
    let c = Console::new(tmp.path(), &[]).await;
    let data = c.get("/api/settings").await;
    assert_eq!(data["profile"]["max_tokens"], 8000);
    assert_eq!(data["revision"], 1);
    c.stop().await;
}

#[tokio::test]
async fn library_and_application_keys() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(tmp.path(), &[]).await;
    let ws = c.get("/api/workspace").await;
    let fixed = ws["datasets"].as_array().unwrap();
    assert_eq!(fixed.len(), 4);
    assert_eq!(
        c.req(
            "DELETE",
            &format!("/api/datasets/{}", fixed[0]["id"].as_str().unwrap())
        )
        .send()
        .await
        .unwrap()
        .status(),
        403
    );
    let data = json!({"version":1,"id":"sample","name":"Test","cases":[{"id":"sum","prompt":"2+3","expected":"5","kind":"number"}]});
    assert_eq!(c.post("/api/datasets", data.clone()).await.status(), 200);
    assert_eq!(c.post("/api/datasets", data.clone()).await.status(), 409);
    assert_eq!(c.get("/api/datasets/sample").await["cases"], data["cases"]);
    assert_eq!(
        c.req("DELETE", "/api/datasets/sample")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let key = json_body(c.post("/api/keys", json!({"name":"test client"})).await).await;
    let list = c.get("/api/keys").await;
    assert_eq!(list["items"][0]["id"], key["id"]);
    assert!(!list.to_string().contains(key["key"].as_str().unwrap()));
    assert_eq!(
        c.req(
            "DELETE",
            &format!("/api/keys/{}", key["id"].as_str().unwrap())
        )
        .send()
        .await
        .unwrap()
        .status(),
        200
    );
    assert_eq!(c.get("/api/keys").await["items"], json!([]));
    c.stop().await;
}

#[tokio::test]
async fn stream_is_immediate_and_disconnect_cancels_upstream() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = tokio::spawn(async move {
        let (mut s, _) = listener.accept().await.unwrap();
        let mut buf = Vec::new();
        while !buf.ends_with(b"\r\n\r\n") {
            buf.push(s.read_u8().await.unwrap());
            assert!(buf.len() < 8192);
        }
        let headers = String::from_utf8(buf).unwrap().to_lowercase();
        assert!(headers.starts_with("post /v1/chat/completions "));
        assert!(headers.contains("authorization: bearer mock-engine-access"));
        assert!(!headers.contains("cookie:") && !headers.contains("x-nano-ui"));
        let mut body = [0; 15];
        s.read_exact(&mut body).await.unwrap();
        assert_eq!(&body, br#"{"stream":true}"#);
        s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nSet-Cookie: untrusted=yes\r\nConnection: close\r\n\r\ndata: first\n\n").await.unwrap();
        assert_eq!(s.read(&mut body).await.unwrap(), 0);
    });
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(
        tmp.path(),
        &[
            ("EVONINFER_API_URL", &url),
            ("EVONINFER_API_KEY", "mock-engine-access"),
        ],
    )
    .await;
    let mut r = c
        .post("/api/playground/chat/completions", json!({"stream":true}))
        .await;
    assert_eq!(r.status(), 200);
    assert!(!r.headers().contains_key("set-cookie"));
    assert_eq!(&r.chunk().await.unwrap().unwrap()[..], b"data: first\n\n");
    drop(r);
    timeout(Duration::from_secs(4), server)
        .await
        .unwrap()
        .unwrap();
    c.stop().await;
}

async fn service() -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move {
        let router = axum::Router::new().fallback(|req: axum::extract::Request| async move {
            assert_eq!(req.headers()["authorization"], "Bearer mock-engine-access");
            axum::Json(match req.uri().path() {
                "/v1/models" => json!({"data":[{"id":"qwen4-35b-a3b","context_length":16384}]}),
                "/nano/diagnostics" => json!({"engine_profile":{"max_tokens":8192}}),
                other => panic!("Unexpected endpoint {other}"),
            })
        });
        axum::serve(listener, router).await.unwrap();
    });
    base
}

#[tokio::test]
#[ignore = "requires packaged EVONINFER_BOT_RUNTIME, no model required"]
async fn packaged_work_login_and_reconnect() {
    let tmp = tempfile::tempdir().unwrap();
    let runtime = std::env::var("EVONINFER_BOT_RUNTIME").unwrap();
    let url = service().await;
    let c = Console::new(
        tmp.path(),
        &[
            ("EVONINFER_API_URL", &url),
            ("EVONINFER_API_KEY", "mock-engine-access"),
            ("EVONINFER_BOT_RUNTIME", &runtime),
        ],
    )
    .await;
    let status = c.get("/api/bot").await;
    assert_eq!(status["available"], true);
    let (a, b) = tokio::join!(
        c.post("/api/bot/start", json!({})),
        c.post("/api/bot/start", json!({}))
    );
    assert_eq!(a.status(), 200);
    assert_eq!(b.status(), 200);
    let mut status = c.get("/api/bot/ready").await;
    for _ in 0..22 {
        if status["starting"] != true {
            break;
        }
        status = c.get("/api/bot/ready").await;
    }
    assert_eq!(status["ready"], true, "{status}");
    let s =
        std::fs::read_to_string(tmp.path().join(".evoninfer/work/evoninfer-model.json")).unwrap();
    assert!(!s.contains("mock-engine-access"));
    let patch: Value = serde_json::from_str(&s).unwrap();
    let model = &patch[4]["config"]["providers"]["evoninfer"]["models"][0];
    assert_eq!(model["contextWindow"], 16384);
    assert_eq!(model["maxTokens"], 8192);
    assert_eq!(
        patch[1]["insert"][0]["config"]["compaction"]["headroomTokens"],
        1024
    );
    assert_eq!(patch[11]["config"]["default"], "evon-essentials");
    let frame = c
        .req("GET", "/bot/frame")
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    let entry = frame
        .split("src=\"")
        .find(|s| s.starts_with("http://"))
        .unwrap()
        .split('"')
        .next()
        .unwrap();
    let base = entry.split("/_entry").next().unwrap();
    let r = c.http.get(entry).send().await.unwrap();
    assert_eq!(r.status(), 303);
    let cookie = r.headers()["set-cookie"]
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap();
    assert_eq!(c.http.get(entry).send().await.unwrap().status(), 401);
    assert_eq!(
        c.http
            .get(base)
            .header("cookie", &c.cookie)
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    let client = c.http.clone();
    let work = |p: &str| client.get(format!("{base}{p}")).header("cookie", cookie);
    assert_eq!(
        work("/_model/v1/models").send().await.unwrap().status(),
        401
    );
    assert_eq!(
        work("/_evoninfer/work-artifacts.js")
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    let html = work("/").send().await.unwrap().text().await.unwrap();
    assert!(html.contains("/_evoninfer/work-artifacts.js"));
    assert_eq!(
        c.post(
            "/api/connection",
            json!({"url":service().await,"key":"mock-engine-access"})
        )
        .await
        .status(),
        200
    );
    assert_eq!(c.get("/api/bot").await["conflict"], true);
    assert_eq!(work("/").send().await.unwrap().status(), 409);
    c.stop().await;
    assert!(work("/").send().await.is_err());
}

#[tokio::test]
async fn local_status_probes_do_not_hold_startup_on_an_unresponsive_listener() {
    let tmp = tempfile::tempdir().unwrap();
    // TCP connects but neither request can receive HTTP headers.
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let c = Console::new(tmp.path(), &[("EVONINFER_API_URL", &url)]).await;
    let (diagnostics, summary) = timeout(Duration::from_secs(2), async {
        tokio::join!(c.get("/api/diagnostics"), c.get("/api/local-server"))
    })
    .await
    .unwrap();
    assert_eq!(diagnostics["online"], false);
    assert!(diagnostics["reason"]
        .as_str()
        .unwrap()
        .contains("timed out"));
    assert_eq!(summary["online"], false);
    let app = axum::Router::new().route(
        "/nano/diagnostics",
        axum::routing::get(|| async { axum::Json(json!({"model":"recovered"})) }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    assert_eq!(c.get("/api/diagnostics").await["model"], "recovered");
    server.abort();
    c.stop().await;
}

#[tokio::test]
async fn offline_preflight_does_not_prepare_or_publish_a_profile() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(tmp.path(), &[]).await;
    let reports = "/api/setup/reports";
    let check = "/api/setup/selfcheck";
    assert_eq!(
        c.post(reports, json!({"context":16384})).await.status(),
        400
    );
    assert_eq!(c.post(check, json!([])).await.status(), 400);
    assert_eq!(c.get(reports).await["reports"], json!([]));
    let proposal = json!({"context":8192,"workload":"edit","intent":"download","total_mib":8192});
    let low = json_body(c.post(check, proposal).await).await;
    assert_eq!(low["status"], "fail");
    assert_eq!(low["selection"]["context"], 8192);
    assert_eq!(low["selection"]["use_case"], "Iterative coding");
    assert_eq!(low["resources"]["budget_bytes"], 8u64 << 30);
    assert_eq!(low["checks"][0]["status"], "fail");
    assert_eq!(low["checks"][2]["status"], "skipped");
    assert_eq!(low["checks"][3]["status"], "skipped");
    let unsupported = json_body(
        c.post(check, json!({"library":"/private/example-location"}))
            .await,
    )
    .await;
    assert_eq!(unsupported["status"], "fail");
    let basic = json_body(c.post(reports, json!({})).await).await;
    assert_eq!(basic["mode"], "preflight");
    assert_eq!(basic["selection"]["use_case"], "Everyday work");
    assert!(basic["resources"]["download_bytes"].as_u64().unwrap() > 0);
    assert!(basic.get("measurements").is_none());
    let history = c.get(reports).await;
    assert_eq!(history["reports"], json!([basic, unsupported, low]));
    assert_eq!(history["saved"], false);
    assert!(!history.to_string().contains("example-location"));
    assert!(!history.to_string().contains(tmp.path().to_str().unwrap()));
    assert_eq!(c.get("/api/setup/job").await, json!({"job":null}));
    assert_eq!(c.get("/api/setup/profiles").await["downloads"], json!([]));
    c.stop().await;
}

#[tokio::test]
async fn offline_profile_survives_reopen_and_rejects_stale_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(tmp.path(), &[]).await;
    let path = "/api/setup/profiles";
    let plan = json_body(
        c.post("/api/setup/review", json!({"workload":"agent"}))
            .await,
    )
    .await;
    assert!(plan["download"].as_u64().unwrap() > 0);
    assert_eq!(
        plan["storage_ready"],
        plan["snapshots"][0]["free_bytes"]
            .as_u64()
            .is_some_and(|n| n >= plan["download"].as_u64().unwrap() + (256 << 20))
    );
    let can_download =
        plan["storage_ready"] == true && plan["blocks"].as_array().unwrap().len() == 1;
    assert_eq!(plan["needs_weights"], can_download);
    for override_value in [
        json!({"total_mib":1024}),
        json!({"library":tmp.path()}),
        json!({"intent":"download"}),
    ] {
        let other = json_body(c.post("/api/setup/review", override_value).await).await;
        assert_eq!(other["needs_weights"], false);
        assert!(!other["blocks"].as_array().unwrap().is_empty());
    }
    let unapproved = json!({"action":"prepare","name":"未下载测试","choice":plan["choice"],"token":plan["profile_token"],"approved":0});
    assert_eq!(c.post(path, unapproved).await.status(), 409);
    assert_eq!(c.get(path).await["downloads"], json!([]));
    let mut save = json!({"action":"save","name":"未下载测试","choice":plan["choice"],"token":plan["profile_token"]});
    let mut wrong = save.clone();
    wrong["choice"]["context"] = json!(16384);
    assert_eq!(c.post(path, wrong).await.status(), 409);
    let created = json_body(c.post(path, save.clone()).await).await;
    assert_eq!(c.post(path, save.clone()).await.status(), 400);
    let id = &created["saved"];
    let start = json!({"profile_id":id,"choice":plan["choice"],"token":plan["token"],"accept_trial":true,"confirmation":plan["confirmation"]});
    assert_eq!(c.post("/api/setup/start", start).await.status(), 409);
    assert_eq!(
        c.post("/api/setup/pause", json!({"id":"missing"}))
            .await
            .status(),
        409
    );
    assert_eq!(c.get("/api/setup/job").await, json!({"job":null}));
    assert!(id.is_string());
    c.stop().await;
    let c = Console::new(tmp.path(), &[]).await;
    let lib = c.get(path).await;
    assert_eq!(lib, created["library"]);
    assert_eq!(lib["downloads"], json!([]));
    let item = &lib["items"][0];
    assert_eq!(item["id"], *id);
    assert_eq!(item["name"], "未下载测试");
    assert!(item["prepared"].is_null() && item["verified"].is_null());
    assert_eq!(
        c.post(path, json!({"action":"default","id":id,"revision":1}))
            .await
            .status(),
        400
    );
    save["id"] = id.clone();
    save["revision"] = item["revision"].clone();
    save["name"] = json!("新名字");
    let (a, b) = tokio::join!(c.post(path, save.clone()), c.post(path, save));
    let mut statuses = [a.status().as_u16(), b.status().as_u16()];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    let mut delete = json!({"action":"delete","id":id,"revision":1});
    assert_eq!(c.post(path, delete.clone()).await.status(), 409);
    delete["revision"] = json!(2);
    let removed = json_body(c.post(path, delete).await).await;
    assert_eq!(removed["library"]["items"], json!([]));
    c.stop().await;
}

#[tokio::test]
async fn local_setup_rejects_overrides_and_stale_connections() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let tmp = tempfile::tempdir().unwrap();
    let alternate = "https://example.invalid/v1";
    let c = Console::new(
        tmp.path(),
        &[
            ("EVONINFER_API_URL", alternate),
            ("EVONINFER_API_KEY", "temporary-connection-key"),
        ],
    )
    .await;
    let root = tmp.path().join(".evoninfer");
    let db = rusqlite::Connection::open(root.join("workspace.sqlite3")).unwrap();
    let set = |url: &str| {
        db.execute(
            "INSERT OR REPLACE INTO settings VALUES('local_endpoint',?)",
            [json!(url).to_string()],
        )
        .unwrap();
    };
    let route = "/api/setup/local";
    for url in [
        alternate,
        "http://127.0.0.1:1234/other",
        "http://127.0.0.1:1234/v1?q=1",
    ] {
        set(url);
        assert_eq!(c.post(route, json!({})).await.status(), 400);
        assert_eq!(c.get("/api/workspace").await["url"], alternate);
    }
    let offline = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let saved = format!("http://{}/v1", offline.local_addr().unwrap());
    set(&saved);
    assert_eq!(c.post(route, json!({"url":alternate})).await.status(), 400);
    assert_eq!(
        c.post(route, json!({"key":"temporary-connection-key"}))
            .await
            .status(),
        400
    );
    assert_eq!(c.get("/api/workspace").await["url"], alternate);

    // An older connection probe must not overwrite a newer selection.
    let probe = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/v1", probe.local_addr().unwrap());
    let pending = c.post(
        "/api/connection",
        json!({"url":url,"key":"temporary-probe-key"}),
    );
    let switch = async {
        let (mut stream, _) = probe.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            head.push(stream.read_u8().await.unwrap());
            assert!(head.len() < 8192);
        }
        assert_eq!(
            json_body(c.post(route, json!({})).await).await,
            json!({"url":saved})
        );
        stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: 11\r\nConnection: close\r\n\r\n{\"data\":[]}").await.unwrap();
    };
    let (stale, ()) = timeout(Duration::from_secs(5), async {
        tokio::join!(pending, switch)
    })
    .await
    .unwrap();
    assert_eq!(stale.status(), 409);
    assert_eq!(c.get("/api/workspace").await["url"], saved);
    assert!(timeout(Duration::from_millis(50), offline.accept())
        .await
        .is_err());
    c.stop().await;
}

#[tokio::test]
async fn rotate_owner_rejects_invalid_managed_and_unauthenticated_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let c = Console::new(tmp.path(), &[]).await;
    let file = tmp.path().join(".evoninfer/api.key");
    let read = || std::fs::read_to_string(&file).unwrap().trim().to_string();
    let old = read();
    let route = "/api/rotate-key";
    let new = json!({"key":"temporary-owner-for-console"});
    let unauth = c
        .http
        .post(format!("{}{route}", c.base))
        .header("x-nano-ui", "1")
        .json(&new)
        .send()
        .await
        .unwrap();
    assert_eq!(unauth.status(), 401);
    for invalid in [
        json!({}),
        json!({"key":"short"}),
        json!({"key":old}),
        json!({"key":"x".repeat(257)}),
        json!({"key":"invalid whitespace"}),
        json!({"key":"temporary-owner-for-console","url":"https://example.invalid/v1"}),
    ] {
        let res = c.post(route, invalid).await;
        assert_eq!(res.status(), 400);
        assert!(!res.text().await.unwrap().contains(&old));
    }
    assert!(read() == old);
    c.stop().await;
    let c = Console::new(tmp.path(), &[("EVONINFER_API_KEY", &old)]).await;
    assert_eq!(c.post(route, new).await.status(), 403);
    assert!(read() == old);
    c.stop().await;
}

#[tokio::test]
async fn lts_preference_requires_exact_local_boolean_and_preserves_profile() {
    let home = tempfile::tempdir().unwrap();
    let route = "/api/settings/engine-lts";
    let c = Console::new(home.path(), &[]).await;
    let prior = c.get("/api/settings").await;
    for bad in [
        json!({}),
        json!({"enabled":"false"}),
        json!({"enabled":0}),
        json!({"enabled":null}),
        json!({"enabled":false,"tag":"main"}),
    ] {
        assert_eq!(c.post(route, bad).await.status(), 400);
    }
    assert_eq!(c.get("/api/settings").await, prior);
    let off = json_body(c.post(route, json!({"enabled":false})).await).await;
    assert_eq!(off["enabled"], false);
    assert_eq!(off["tag"], prior["engine_lts"]["tag"]);
    c.stop().await;
    let c = Console::new(
        home.path(),
        &[
            ("EVONINFER_API_URL", "https://example.invalid/v1"),
            ("EVONINFER_API_KEY", "temporary-connection-key"),
        ],
    )
    .await;
    assert_eq!(c.post(route, json!({"enabled":true})).await.status(), 403);
    let data = c.get("/api/settings").await;
    assert_eq!(data["engine_lts"], off);
    assert_eq!(data["revision"], prior["revision"]);
    assert_eq!(data["profile"], prior["profile"]);
    c.stop().await;
}

#[test]
#[cfg(target_os = "macos")]
fn standalone_serve_fails_closed_without_python() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().canonicalize().unwrap();
    let weights = home.join("iq1-research-v1");
    std::fs::create_dir(&weights).unwrap();
    // The child must bind the same port after the parent releases it.
    // Keep it outside the default macOS ephemeral pool used by parallel tests.
    let base = 30000 + std::process::id() as u16 % 8000;
    let socket = (base..base + 64)
        .find_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
        .expect("reserve a dedicated loopback test port");
    let addr = socket.local_addr().unwrap();
    let probe = |key: &str, label: &str, expected: &str| {
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_evoninfer-client-host"))
            .env_clear()
            .env("HOME", &home)
            .env("PATH", "")
            .env("EVONINFER_API_KEY", key)
            .current_dir(&home)
            .args(["serve", "--port", &addr.port().to_string(), "--gguf"])
            .arg(&weights)
            .args([
                "--gguf-release",
                "iq1-research-v1",
                "--context",
                "16384",
                "--slots",
                "1",
                "--total-mib",
                "12288",
                "--no-draft",
            ])
            .output()
            .unwrap();
        assert!(!result.status.success());
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(
            error.contains(expected),
            "expected {expected} on {addr}, got {error}"
        );
        assert_eq!(error.lines().count(), 2);
        assert_eq!(
            error.lines().next().unwrap(),
            format!("EVON_GATEWAY_STARTUP={label}")
        );
        assert!(!error.contains(home.to_str().unwrap()));
        assert!(!error.contains(key));
        assert!(result.stdout.is_empty());
    };
    let key = "standalone-fixture-owner";
    let ram = std::process::Command::new("/usr/sbin/sysctl")
        .args(["-n", "hw.memsize"])
        .output()
        .unwrap();
    assert!(ram.status.success());
    if String::from_utf8(ram.stdout)
        .unwrap()
        .trim()
        .parse::<u64>()
        .unwrap()
        < 16 << 30
    {
        probe(key, "engine-budget", "Allow 12 GiB for IQ1");
        return;
    }
    probe("evk_unsupported-owner", "owner-key", "Invalid owner key");
    probe(key, "port-busy", "Address already in use");
    drop(socket);
    probe(key, "verification", "Engine failed startup verification");
    assert!(std::net::TcpListener::bind(addr).is_ok());
    assert!(weights.read_dir().unwrap().next().is_none());
    assert!(!home.join(".evoninfer/api.key").exists());
}
