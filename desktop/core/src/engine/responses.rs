//! Stateless text adapter. Keep the same admission ticket until the reader
//! finishes, fails, or the caller drops the body. No background stream pump.
use super::{admission::Ticket, contract::MODEL, usage::Measurement};
use crate::*;
use futures_util::StreamExt;

fn content(value: &Value) -> Result<String, Fault> {
    if let Some(text) = value.as_str() {
        return Ok(text.to_owned());
    }
    let parts = value
        .as_array()
        .filter(|p| !p.is_empty())
        .ok_or_else(|| bad("Expected text input"))?;
    let mut text = String::new();
    for part in parts {
        if !matches!(
            part["type"].as_str(),
            Some("input_text" | "output_text" | "text")
        ) {
            return Err(bad("Only text input is supported"));
        }
        text.push_str(
            part["text"]
                .as_str()
                .ok_or_else(|| bad("Expected text content"))?,
        );
    }
    Ok(text)
}

pub(super) fn chat(mut request: Value) -> Result<Value, Fault> {
    let fields = request
        .as_object_mut()
        .ok_or_else(|| bad("Expected a Responses request"))?;
    for key in ["store", "background"] {
        if fields.remove(key).is_some_and(|v| v != false) {
            return Err(bad("Use store=false and replay input messages"));
        }
    }
    if fields
        .remove("previous_response_id")
        .is_some_and(|v| !v.is_null())
    {
        return Err(bad(
            "Linked responses are unavailable. Replay input messages",
        ));
    }
    if fields.get("stream").is_some_and(|v| !v.is_boolean()) {
        return Err(bad("Expected a boolean stream option"));
    }
    if fields
        .remove("text")
        .is_some_and(|v| v != json!({"format":{"type":"text"}}))
    {
        return Err(bad("Only text output is supported"));
    }
    if fields.remove("tools").is_some_and(|v| v != json!([])) {
        return Err(bad("Use Chat Completions for function calls"));
    }
    for key in ["temperature", "top_p"] {
        if fields.get(key).is_some_and(|v| !v.is_number()) {
            return Err(bad("Expected numeric sampling parameters"));
        }
    }
    let mut messages = Vec::new();
    if let Some(instructions) = fields.remove("instructions").filter(|v| !v.is_null()) {
        messages.push(json!({"role":"system","content":content(&instructions)?}));
    }
    match fields.remove("input") {
        Some(Value::String(s)) => messages.push(json!({"role":"user","content":s})),
        Some(Value::Array(items)) if !items.is_empty() => {
            for item in items {
                if item.get("type").is_some_and(|v| v != "message") {
                    return Err(bad("Expected a text message"));
                }
                let role = match item["role"].as_str() {
                    Some("developer") => "system",
                    Some(role @ ("system" | "assistant" | "user")) => role,
                    _ => return Err(bad("Invalid message role")),
                };
                messages.push(json!({"role":role,"content":content(&item["content"])?}));
            }
        }
        _ => return Err(bad("Provide text or a nonempty input array")),
    }
    let mut chat = json!({});
    chat["messages"] = Value::Array(messages);
    if let Some(n) = fields.remove("max_output_tokens") {
        chat["max_completion_tokens"] = n;
    }
    if let Some(reason) = fields.remove("reasoning") {
        if !reason
            .as_object()
            .is_some_and(|o| o.len() == 1 && o.get("effort").is_some_and(Value::is_string))
        {
            return Err(bad("Only reasoning effort is supported"));
        }
        chat["reasoning_effort"] = match reason["effort"].as_str() {
            Some("none") => json!("off"),
            _ => reason["effort"].clone(),
        };
    }
    for key in [
        "stream",
        "model",
        "user",
        "prompt_cache_key",
        "temperature",
        "top_p",
    ] {
        if let Some(v) = fields.remove(key) {
            chat[key] = v;
        }
    }
    if !fields.is_empty() {
        return Err(bad("Unsupported option for local text responses"));
    }
    Ok(chat)
}

pub(super) struct Text {
    stream: bool,
    response: Value,
    item_id: String,
    text: String,
    status: Option<&'static str>,
    seq: u64,
    line: Vec<u8>,
}

impl Text {
    pub(super) fn new(wire: &Value) -> Self {
        let response = json!({"id":format!("resp_{}",token::<16>()),"object":"response",
            "created_at":state::now()/1000,"model":MODEL,"status":"in_progress",
            "output":[],"error":null,"incomplete_details":null,"usage":null,"store":false,
            "max_output_tokens":wire["max_tokens"],"tools":[],"tool_choice":"auto",
            "parallel_tool_calls":true,"metadata":{},"text":{"format":{"type":"text"}},
            "temperature":wire["temperature"],"top_p":wire.get("top_p").cloned().unwrap_or(json!(1))});
        Self {
            stream: wire["stream"] == true,
            response,
            item_id: format!("msg_{}", token::<16>()),
            text: String::new(),
            status: None,
            seq: 0,
            line: Vec::new(),
        }
    }
    fn accept(&mut self, chunk: &Value) -> Result<()> {
        ensure!(chunk["error"].is_null());
        if !chunk["usage"].is_null() {
            let u = &chunk["usage"];
            let count = |key: &str| {
                u[key]
                    .as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                    .context("Missing token usage")
            };
            let input = count("prompt_tokens")?;
            let output = count("completion_tokens")?;
            self.response["usage"] = json!({"input_tokens":input,"output_tokens":output,
                "total_tokens":input+output,"input_tokens_details":{"cached_tokens":u["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0)},
                "output_tokens_details":{"reasoning_tokens":u["completion_tokens_details"]["reasoning_tokens"].as_u64().unwrap_or(0)}});
        }
        let choices = chunk["choices"].as_array().context("Missing choices")?;
        if choices.is_empty() {
            ensure!(self.stream);
            return Ok(());
        }
        ensure!(choices.len() == 1 && self.status.is_none());
        let choice = &choices[0];
        ensure!(choice.is_object() && choice.get("index").is_none_or(|v| v == 0));
        let part = &choice[if self.stream { "delta" } else { "message" }];
        ensure!(
            part.is_object()
                && (part["tool_calls"].is_null()
                    || part["tool_calls"].as_array().is_some_and(Vec::is_empty))
                && part["function_call"].is_null()
                && part["refusal"].is_null()
        );
        if !part["content"].is_null() {
            let s = part["content"].as_str().context("Invalid output")?;
            ensure!(self.text.len() + s.len() <= 1024 * 1024);
            self.text.push_str(s);
        }
        if !choice["finish_reason"].is_null() {
            self.status = Some(match choice["finish_reason"].as_str() {
                Some("stop") => "completed",
                Some("length") => "incomplete",
                _ => anyhow::bail!("Unexpected finish"),
            });
        }
        Ok(())
    }
    fn part(&self) -> Value {
        json!({"type":"output_text","text":self.text,"annotations":[],"logprobs":[]})
    }
    fn item(&self) -> Value {
        json!({"type":"message","role":"assistant","id":self.item_id,"status":self.status.unwrap_or("in_progress"),"content":[]})
    }
    fn finish(&mut self) -> Result<()> {
        let status = self.status.context("No finish reason")?;
        ensure!(self.response["usage"].is_object());
        if status == "incomplete" {
            self.response["incomplete_details"] = json!({"reason":"max_output_tokens"});
        } else {
            ensure!(!self.text.trim().is_empty());
        }
        let mut item = self.item();
        item["content"] = json!([self.part()]);
        self.response["status"] = json!(status);
        self.response["output"] = json!([item]);
        Ok(())
    }
    fn emit(&mut self, out: &mut String, kind: &str, mut event: Value) {
        event["sequence_number"] = json!(self.seq);
        self.seq += 1;
        event["type"] = json!(kind);
        use std::fmt::Write;
        writeln!(out, "event: {kind}\ndata: {event}\n").unwrap();
    }
    fn start(&mut self, out: &mut String) {
        for kind in ["response.created", "response.in_progress"] {
            self.emit(out, kind, json!({"response":self.response}));
        }
        self.emit(
            out,
            "response.output_item.added",
            json!({"output_index":0,"item":self.item()}),
        );
        self.emit(
            out,
            "response.content_part.added",
            json!({"output_index":0,"content_index":0,"item_id":self.item_id,"part":self.part()}),
        );
    }
    fn end(&mut self, out: &mut String) -> Result<()> {
        self.finish()?;
        self.emit(out,"response.output_text.done",json!({"output_index":0,"content_index":0,"item_id":self.item_id,"text":self.text,"logprobs":[]}));
        self.emit(
            out,
            "response.content_part.done",
            json!({"output_index":0,"content_index":0,"item_id":self.item_id,"part":self.part()}),
        );
        self.emit(
            out,
            "response.output_item.done",
            json!({"output_index":0,"item":self.response["output"][0]}),
        );
        let kind = if self.status == Some("completed") {
            "response.completed"
        } else {
            "response.incomplete"
        };
        self.emit(out, kind, json!({"response":self.response}));
        out.push_str("data: [DONE]\n\n");
        Ok(())
    }
    // The private reader emits one JSON data line per event. A network
    // chunk may split a UTF-8 codepoint or contain several events.
    fn feed(&mut self, bytes: &[u8], out: &mut String, meter: &mut Measurement) -> Result<bool> {
        let mut done = false;
        for segment in bytes.split_inclusive(|b| *b == b'\n') {
            ensure!(self.line.len() + segment.len() <= 65536);
            self.line.extend_from_slice(segment);
            if !segment.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)?.trim();
            if let Some(data) = line.strip_prefix("data:") {
                ensure!(!done);
                if data.trim() == "[DONE]" {
                    done = true;
                } else {
                    let chunk: Value = serde_json::from_str(data)?;
                    let old = self.text.len();
                    self.accept(&chunk)?;
                    meter.observe(&chunk);
                    if old != self.text.len() {
                        self.emit(out,"response.output_text.delta",json!({"output_index":0,"content_index":0,"item_id":self.item_id,"delta":&self.text[old..],"logprobs":[]}));
                    }
                }
            } else {
                ensure!(line.is_empty() || line.starts_with(':'));
            }
            self.line.clear();
        }
        if done {
            ensure!(self.line.iter().all(u8::is_ascii_whitespace));
            self.end(out)?;
        }
        Ok(done)
    }
    pub(super) async fn convert(
        mut self,
        mut reply: Response,
        ticket: Ticket,
        mut meter: Measurement,
    ) -> Reply {
        if self.stream != (one(reply.headers(), "content-type") == Some("text/event-stream")) {
            return Err(upstream::unavailable());
        }
        let body = std::mem::take(reply.body_mut());
        if !self.stream {
            let bytes = axum::body::to_bytes(body, 8 * 1024 * 1024)
                .await
                .map_err(|_| upstream::unavailable())?;
            let data: Value =
                serde_json::from_slice(&bytes).map_err(|_| upstream::unavailable())?;
            self.accept(&data)
                .and_then(|_| self.finish())
                .map_err(|_| upstream::unavailable())?;
            meter.observe(&data);
            meter.finish(false).await;
            *reply.body_mut() = Body::from(self.response.to_string());
        } else {
            let state = Some((body.into_data_stream(), self, ticket, meter));
            *reply.body_mut() = Body::from_stream(futures_util::stream::unfold(
                state,
                |state| async move {
                    let (mut source, mut response, permit, mut meter) = state?;
                    let mut out = String::new();
                    if response.seq == 0 {
                        response.start(&mut out);
                    }
                    loop {
                        if !out.is_empty() {
                            return Some((
                                Ok::<_, std::convert::Infallible>(out),
                                Some((source, response, permit, meter)),
                            ));
                        }
                        let step = match source.next().await {
                            Some(Ok(bytes)) => response.feed(&bytes, &mut out, &mut meter),
                            _ => Err(anyhow::anyhow!("Reader interrupted")),
                        };
                        match step {
                            Ok(false) => continue,
                            Ok(true) => meter.finish(false).await,
                            Err(_) => {
                                response.response["status"] = json!("failed");
                                response.response["error"] = json!({"code":"server_error","message":"The local engine did not complete the response."});
                                response.emit(
                                    &mut out,
                                    "response.failed",
                                    json!({"response":response.response}),
                                );
                                meter.finish(true).await;
                            }
                        }
                        return Some((Ok(out), None));
                    }
                },
            ));
        }
        Ok(reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{admission::Gate, usage::Usage};

    #[tokio::test]
    async fn fragmented_incomplete_failed_and_cancelled_streams() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let _db = Store::open(&root).unwrap();
        let usage = Arc::new(Usage::default());
        let gate = Arc::new(Gate::default());
        let request = |body| {
            let reply = Response::builder()
                .header("content-type", "text/event-stream")
                .body(body)
                .unwrap();
            let ticket = gate.register(false).unwrap();
            let meter = usage.begin(&root, "owner", "/v1/responses");
            async move {
                Text::new(&json!({"stream":true}))
                    .convert(reply, ticket.enter().await, meter)
                    .await
                    .unwrap()
            }
        };
        let text="data: {\"choices\":[{\"delta\":{\"reasoning_content\":\"internal\",\"content\":\"字\"}}]}\n\n";
        let finish="data: {\"choices\":[{\"delta\":{},\"finish_reason\":\"length\"}],\"usage\":{\"prompt_tokens\":3,\"completion_tokens\":1}}\n\n";
        let done = "data: [DONE]\n\n";
        for (wire,expected) in [
            (format!("{text}{finish}{done}"),"response.incomplete"),
            (format!("{text}{finish}"),"response.failed"),
            (format!("{text}{done}"),"response.failed"),
            (format!("{text}data: {{\"error\":{{\"message\":\"internal\"}}}}\n\n{done}"),"response.failed"),
            (format!("{text}data: {{\"choices\":[{{\"delta\":{{\"tool_calls\":[{{}}]}}}}]}}\n\n{finish}{done}"),"response.failed"),
            (format!("{text}data: {{\"choices\":[{{\"delta\":{{}},\"finish_reason\":\"stop\"}}]}}\n\n{done}"),"response.failed"),
        ] {
            let bytes=wire.into_bytes().into_iter().map(|b|Ok::<_,std::convert::Infallible>(vec![b]));
            let reply=request(Body::from_stream(futures_util::stream::iter(bytes))).await;
            let bytes=axum::body::to_bytes(reply.into_body(),65536).await.unwrap();
            let result=std::str::from_utf8(&bytes).unwrap();
            assert!(result.contains("字"));
            assert!(result.contains(&format!("event: {expected}\n")));
            assert!(!result.contains("response.completed") && !result.contains("internal"));
            if expected=="response.incomplete"{assert!(result.contains("max_output_tokens"));}
            assert_eq!(gate.stats()["active_requests"],0);
        }
        let totals = usage.snapshot(&root, 1).await.unwrap();
        assert_eq!(totals["totals"]["errors"], 5);
        let pending = futures_util::stream::pending::<Result<String, std::io::Error>>();
        let mut stream = request(Body::from_stream(pending))
            .await
            .into_body()
            .into_data_stream();
        assert!(stream.next().await.unwrap().is_ok());
        assert_eq!(gate.stats()["active_requests"], 1);
        drop(stream);
        assert_eq!(gate.stats()["active_requests"], 0);
    }
}
