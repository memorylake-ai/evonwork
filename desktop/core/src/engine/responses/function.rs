//! Translate a single caller-owned function proposal. A proposal has no
//! executable effect here. Only the caller can supply the matching result.
use crate::*;
use std::collections::HashSet;

fn name(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| {
        (1..=64).contains(&s.len())
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    })
}
fn id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .filter(|s| (1..=256).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic()))
}
fn arguments(s: &str) -> bool {
    s.len() <= 65536 && serde_json::from_str::<Value>(s).is_ok_and(|v| v.is_object())
}

pub(super) fn tools(
    fields: &mut serde_json::Map<String, Value>,
    chat: &mut Value,
) -> Result<(), Fault> {
    if fields
        .remove("parallel_tool_calls")
        .is_some_and(|v| v != false)
    {
        return Err(bad("Only one function call per response is supported"));
    }
    if let Some(choice) = fields.remove("tool_choice") {
        match choice.as_str() {
            Some("auto") => {}
            // Playground replays the call and its result, then explicitly
            // disables further tools while it asks for a JSON answer.
            Some("none") => chat["tool_choice"] = choice,
            _ => return Err(bad("Choose automatic selection or disable tools")),
        }
    }
    let Some(tools) = fields.remove("tools") else {
        return Ok(());
    };
    let list = tools
        .as_array()
        .filter(|a| a.len() <= 256)
        .ok_or_else(|| bad("Invalid tools"))?;
    if list.is_empty() {
        return Ok(());
    }
    let mut names = HashSet::new();
    let mut reader = Vec::with_capacity(list.len());
    for tool in list {
        let key = name(&tool["name"]).ok_or_else(|| bad("Invalid function name"))?;
        if tool["type"] != "function"
            || !names.insert(key)
            || tool
                .get("parameters")
                .is_some_and(|v| v["type"] != "object")
            || tool.get("description").is_some_and(|v| !v.is_string())
            || tool.get("strict").is_some_and(|v| v != false)
            || !tool.as_object().unwrap().keys().all(|k| {
                matches!(
                    k.as_str(),
                    "type" | "name" | "description" | "parameters" | "strict"
                )
            })
        {
            return Err(bad("Expected distinct, non-strict function tools"));
        }
        let mut f = tool.clone();
        f.as_object_mut().unwrap().remove("type");
        reader.push(json!({"type":"function","function":f}));
    }
    chat["tools"] = Value::Array(reader);
    chat["parallel_tool_calls"] = json!(false);
    Ok(())
}

// A replay consumes the adjacent result. This prevents a result from
// attaching to a different request or being silently ignored.
pub(super) fn replay(
    call: &Value,
    result: &Value,
    seen: &mut HashSet<String>,
    messages: &mut Vec<Value>,
) -> Result<(), Fault> {
    let key = id(&call["call_id"]).ok_or_else(|| bad("Missing function call ID"))?;
    let f = name(&call["name"]).ok_or_else(|| bad("Invalid function name"))?;
    if !seen.insert(key.to_owned())
        || !call["arguments"].as_str().is_some_and(arguments)
        || call.get("status").is_some_and(|v| v != "completed")
        || result["type"] != "function_call_output"
        || result["call_id"] != key
        || !result["output"].is_string()
        || result.get("status").is_some_and(|v| v != "completed")
    {
        return Err(bad(
            "Replay each completed call with its matching result exactly once",
        ));
    }
    let c = json!({"id":key,"type":"function","function":{"name":f,"arguments":call["arguments"]}});
    if let Some(last) = messages
        .last_mut()
        .filter(|m| m["role"] == "assistant" && m["tool_calls"].is_null())
    {
        last["tool_calls"] = json!([c]);
    } else {
        messages.push(json!({"role":"assistant","content":"","tool_calls":[c]}));
    }
    messages.push(json!({"role":"tool","name":f,"tool_call_id":key,"content":result["output"]}));
    Ok(())
}

#[derive(Default)]
pub(super) struct Proposal {
    call_id: Option<String>,
    name: Option<String>,
    args: String,
}
impl Proposal {
    pub(super) fn append(&mut self, part: &Value, stream: bool) -> Result<()> {
        ensure!(part.is_object());
        ensure!(part.get("index").is_none_or(|v| v == 0) && (!stream || part["index"] == 0));
        ensure!(part.get("type").is_none_or(|v| v == "function"));
        if !part["id"].is_null() {
            ensure!(self.call_id.is_none());
            self.call_id = Some(id(&part["id"]).context("Invalid call ID")?.into());
        }
        let f = &part["function"];
        ensure!(f.is_object());
        if !f["name"].is_null() {
            ensure!(self.name.is_none());
            self.name = Some(name(&f["name"]).context("Invalid function")?.into());
        }
        if !f["arguments"].is_null() {
            let chunk = f["arguments"]
                .as_str()
                .context("Invalid function arguments")?;
            ensure!(self.args.len() + chunk.len() <= 65536);
            self.args.push_str(chunk);
        }
        Ok(())
    }
    pub(super) fn finish(&self, tools: &Value, prior: &[String]) -> Result<Value> {
        let id = self.call_id.as_ref().context("Missing call ID")?;
        let name = self.name.as_deref().context("Missing function")?;
        ensure!(!prior.contains(id) && arguments(&self.args));
        ensure!(tools
            .as_array()
            .is_some_and(|list| list.iter().any(|t| t["name"] == name)));
        Ok(
            json!({"type":"function_call","id":format!("fc_{}",token::<16>()),
            "status":"completed","name":name,"call_id":id,"arguments":self.args}),
        )
    }
}
