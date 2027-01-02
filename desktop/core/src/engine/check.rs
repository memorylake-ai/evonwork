//! Setup-only checks on the private child, before the public gateway opens.
use super::*;
use anyhow::bail;

#[derive(Default)]
struct Digits {
    content: String,
    stopped: bool,
    done: bool,
    first: Option<Duration>,
}
impl Digits {
    fn line(&mut self, raw: &[u8], elapsed: Duration) -> Result<()> {
        let Some(data) = std::str::from_utf8(raw)?.strip_prefix("data:") else {
            return Ok(());
        };
        ensure!(!self.done);
        if data.trim() == "[DONE]" {
            ensure!(self.stopped && self.content.trim() == "42");
            self.done = true;
            return Ok(());
        }
        let event: Value = serde_json::from_str(data)?;
        ensure!(event["error"].is_null());
        let choices = event["choices"].as_array().context("Missing choices")?;
        if choices.is_empty() {
            return Ok(());
        }
        ensure!(choices.len() == 1 && !self.stopped);
        let delta = &choices[0]["delta"];
        ensure!(delta["tool_calls"].is_null() && delta["function_call"].is_null());
        if !delta["content"].is_null() {
            let chunk = delta["content"].as_str().context("Invalid text")?;
            if !chunk.trim().is_empty() {
                self.first.get_or_insert(elapsed);
            }
            self.content.push_str(chunk);
        }
        if !choices[0]["finish_reason"].is_null() {
            ensure!(choices[0]["finish_reason"] == "stop");
            self.stopped = true;
        }
        Ok(())
    }
}
async fn digits(mut response: reqwest::Response, start: Instant) -> Result<Duration> {
    ensure!(
        one(response.headers(), "content-type").and_then(|s| s.split(';').next())
            == Some("text/event-stream")
    );
    let mut answer = Digits::default();
    let mut buf = Vec::new();
    let mut offset = 0;
    while let Some(chunk) = response.chunk().await? {
        ensure!(buf.len() + chunk.len() <= 65536);
        buf.extend_from_slice(&chunk);
        while let Some(n) = buf[offset..].iter().position(|b| *b == b'\n') {
            answer.line(&buf[offset..offset + n], start.elapsed())?;
            offset += n + 1;
        }
        if answer.done {
            ensure!(buf[offset..].iter().all(u8::is_ascii_whitespace));
            return answer.first.context("Missing visible output");
        }
    }
    bail!("Incomplete answer")
}

struct Probe<'a> {
    api: &'a Endpoint,
    client: &'a reqwest::Client,
    profile: &'a Value,
    scope: String,
}
impl Probe<'_> {
    async fn post(&self, mut payload: Value) -> Result<reqwest::Response> {
        payload["reasoning_effort"] = json!("off");
        let body = service::adapt(&payload, self.profile, &self.scope, false)
            .map_err(|_| anyhow::anyhow!("Invalid setup request"))?;
        let response = self
            .api
            .request(self.client, Method::POST, "/v1/chat/completions")
            .timeout(Duration::from_secs(180))
            .json(&body)
            .send()
            .await?;
        ensure!(response.status() == StatusCode::OK);
        Ok(response)
    }
    async fn turn(&self, messages: &Value, tools: &Value, finish: &str) -> Result<Value> {
        let body = json!({"messages":messages,"tools":tools,"user":"agent","max_tokens":512});
        let result = worker::read(self.post(body).await?).await?;
        ensure!(
            result["error"].is_null() && result["choices"].as_array().is_some_and(|a| a.len() == 1)
        );
        let choice = &result["choices"][0];
        ensure!(choice["finish_reason"] == finish && choice["message"]["role"] == "assistant");
        Ok(choice["message"].clone())
    }
    async fn agent(&self) -> Result<()> {
        let dataset: Value = serde_json::from_str(include_str!(
            "../../../../src/evoninfer/data/datasets/agent-tools.json"
        ))?;
        let case = &dataset["cases"][0];
        ensure!(
            case["kind"] == "receipt" && case["ticket"].is_string() && case["status"].is_string()
        );
        let prompt=format!("{} Use read_ci_run. After the tool returns, reply only with JSON containing \"status\" and \"receipt\".",case["prompt"].as_str().context("Missing prompt")?);
        let tools = json!([{"type":"function","function":{"name":"read_ci_run",
            "description":"Get CI state and receipt for the exact run ID.",
            "parameters":{"type":"object","properties":{"ticket":{"type":"string"}},"required":["ticket"]}}}]);
        let user = json!({"role":"user","content":prompt});
        let request = self.turn(&json!([user]), &tools, "tool_calls").await?;
        let calls = request["tool_calls"]
            .as_array()
            .context("Missing tool call")?;
        ensure!(
            calls.len() == 1
                && calls[0]["type"] == "function"
                && calls[0]["id"]
                    .as_str()
                    .is_some_and(|s| !s.trim().is_empty())
        );
        let f = &calls[0]["function"];
        ensure!(f["name"] == "read_ci_run");
        let args: Value =
            serde_json::from_str(f["arguments"].as_str().context("Invalid arguments")?)?;
        ensure!(args == json!({"ticket":case["ticket"]}));
        // Never execute model-provided commands. Only return this synthetic fixture.
        let expected =
            json!({"status":case["status"],"receipt":state::hex(&rand::random::<[u8;5]>())});
        let tool = json!({"role":"tool","tool_call_id":calls[0]["id"],"name":"read_ci_run","content":expected.to_string()});
        let answer = self
            .turn(&json!([user, request, tool]), &tools, "stop")
            .await?;
        ensure!(answer["tool_calls"].is_null() || answer["tool_calls"] == json!([]));
        let actual: Value =
            serde_json::from_str(answer["content"].as_str().context("Missing answer")?)?;
        ensure!(actual == expected);
        Ok(())
    }
}

pub(super) async fn verify(h: &Host, s: &Service) -> Result<Value, Fault> {
    let mut worker = s.worker.lock().await;
    if !worker.alive() {
        return Err(upstream::unavailable());
    }
    let api = worker.api.clone();
    // A live check shares the decoder ticket, not the lock used by status requests.
    drop(worker);
    let probe = Probe {
        api: &api,
        client: &h.client,
        profile: &s.profile,
        scope: format!("setup-{}", token::<16>()),
    };
    h.engine.stage("Testing first response");
    let body = json!({"messages":[{"role":"user","content":"Reply only with the digits 42."}],
        "stream":true,"max_tokens":32,"user":"digits"});
    let start = Instant::now();
    let first = digits(
        probe
            .post(body)
            .await
            .map_err(|_| upstream::unavailable())?,
        start,
    )
    .await
    .map_err(|_| {
        Fault(
            StatusCode::BAD_GATEWAY,
            "The engine did not finish the expected streamed answer.",
        )
    })?;
    h.engine.stage("Testing agent tools");
    probe.agent().await.map_err(|_| {
        Fault(
            StatusCode::BAD_GATEWAY,
            "The engine did not return the expected tool call and fresh receipt.",
        )
    })?;
    let mut worker = s.worker.lock().await;
    let peak = worker.peak();
    if !worker.alive() {
        return Err(upstream::unavailable());
    }
    Ok(
        json!({"text":"42","ttft_ms":first.as_millis(),"agent":"Verified tool, status and receipt",
        "tool_requests":2,"peak_bytes":peak,"kernel":s.profile["kernel"]}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_committed_digits_stop_and_end_marker() {
        let mut d = Digits::default();
        d.line(
            br#"data: {"choices":[{"delta":{"reasoning_content":"42","content":" "}}]}"#,
            Duration::ZERO,
        )
        .unwrap();
        assert!(d.first.is_none());
        assert!(d.line(b"data: [DONE]", Duration::ZERO).is_err());
        d.line(
            br#"data: {"choices":[{"delta":{"content":"4"}}]}"#,
            Duration::from_millis(12),
        )
        .unwrap();
        assert_eq!(d.first, Some(Duration::from_millis(12)));
        assert!(d
            .line(
                br#"data: {"choices":[{"delta":{},"finish_reason":"length"}]}"#,
                Duration::ZERO
            )
            .is_err());
        d.line(
            br#"data: {"choices":[{"delta":{"content":"3"},"finish_reason":"stop"}]}"#,
            Duration::ZERO,
        )
        .unwrap();
        assert!(d.line(b"data: [DONE]", Duration::ZERO).is_err());
    }
}
