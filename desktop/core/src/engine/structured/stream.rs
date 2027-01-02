//! Only a complete, independently verified JSON object can be delivered.
//! Rebuild the public frames so no unverified reader data gets forwarded.
use super::{check_text, verify_content, Error, Measurement, Unique};
use crate::{engine::contract::MODEL, json, state, Value};

#[derive(Default)]
pub(super) struct Answer {
    id: String,
    created: Option<u64>,
    content: String,
    reasoning: String,
    usage: Value,
    stopped: bool,
}

pub(super) fn collect(bytes: &[u8], meter: &mut Measurement) -> Result<Answer, Error> {
    let mut answer = Answer::default();
    let mut done = false;
    for line in std::str::from_utf8(bytes)
        .map_err(|_| Error::Invalid)?
        .lines()
    {
        if line.is_empty() || line.starts_with(':') {
            continue;
        }
        if done {
            return Err(Error::Invalid);
        }
        let data = line.strip_prefix("data:").ok_or(Error::Invalid)?.trim();
        if data == "[DONE]" {
            done = true;
            continue;
        }
        let Unique(frame) = serde_json::from_str(data).map_err(|_| Error::Invalid)?;
        answer.accept(&frame)?;
        meter.observe(&frame);
    }
    if !done || !answer.stopped || answer.usage.is_null() {
        return Err(Error::Invalid);
    }
    Ok(answer)
}

impl Answer {
    fn accept(&mut self, frame: &Value) -> Result<(), Error> {
        let id = frame["id"]
            .as_str()
            .filter(|id| {
                !id.is_empty()
                    && id.len() <= 160
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.:-".contains(&b))
            })
            .ok_or(Error::Invalid)?;
        if self.id.is_empty() {
            self.id = id.to_owned();
            self.created = frame["created"].as_u64();
        }
        if id != self.id || !frame["error"].is_null() {
            return Err(Error::Invalid);
        }
        let choices = frame["choices"].as_array().ok_or(Error::Invalid)?;
        if !choices.is_empty() {
            let [choice] = choices.as_slice() else {
                return Err(Error::Invalid);
            };
            if self.stopped
                || !choice.is_object()
                || !choice["message"].is_null()
                || choice.get("index").is_some_and(|index| *index != 0)
            {
                return Err(Error::Invalid);
            }
            if let Some(delta) = choice.get("delta") {
                check_text(delta)?;
                if let Some(text) = delta["content"].as_str() {
                    self.content.push_str(text);
                }
                if let Some(text) = delta["reasoning_content"].as_str() {
                    self.reasoning.push_str(text);
                }
            }
            if !choice["finish_reason"].is_null() {
                if choice["finish_reason"] != "stop" {
                    return Err(Error::Invalid);
                }
                self.stopped = true;
            }
        }
        let usage = &frame["usage"];
        if !usage.is_null() {
            let count = |key: &str| {
                usage[key]
                    .as_u64()
                    .filter(|n| *n <= u32::MAX as u64)
                    .ok_or(Error::Invalid)
            };
            let input = count("prompt_tokens")?;
            let output = count("completion_tokens")?;
            if !self.stopped
                || !self.usage.is_null()
                || usage
                    .get("total_tokens")
                    .is_some_and(|v| *v != input + output)
            {
                return Err(Error::Invalid);
            }
            self.usage = json!({"prompt_tokens":input,"completion_tokens":output,"total_tokens":input+output});
            for (field, key, limit) in [
                ("prompt_tokens_details", "cached_tokens", input),
                ("completion_tokens_details", "reasoning_tokens", output),
            ] {
                if let Some(n) = usage[field].get(key) {
                    if !n.as_u64().is_some_and(|v| v <= limit) {
                        return Err(Error::Invalid);
                    }
                    self.usage[field] = json!({(key):n});
                }
            }
        } else if choices.is_empty() {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    pub(super) fn events(self, fmt: &Value, include_usage: bool) -> Result<String, Error> {
        verify_content(&self.content, fmt)?;
        let mut chunk = json!({"object":"chat.completion.chunk","id":self.id,"created":self.created.unwrap_or_else(||(state::now()/1000) as u64),"model":MODEL});
        let mut out = String::new();
        let mut emit = |delta: Value, finish: Value| {
            chunk["choices"] = json!([{"index":0,"delta":delta,"finish_reason":finish}]);
            out.push_str(&format!("data: {chunk}\n\n"));
        };
        emit(json!({"role":"assistant"}), Value::Null);
        if !self.reasoning.is_empty() {
            emit(json!({"reasoning_content":self.reasoning}), Value::Null);
        }
        emit(json!({"content":self.content}), Value::Null);
        emit(json!({}), json!("stop"));
        if include_usage {
            chunk["choices"] = json!([]);
            chunk["usage"] = self.usage;
            out.push_str(&format!("data: {chunk}\n\n"));
        }
        out.push_str("data: [DONE]\n\n");
        Ok(out)
    }
}
