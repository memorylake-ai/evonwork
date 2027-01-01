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
