use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};
use std::path::Path;

pub struct Receipt {
    sid: String,
    seq: i64,
    refs: Vec<Value>,
    budget: usize,
    shortened: usize,
}
impl Receipt {
    pub fn save(self, root: &library::Library) -> Result<()> {
        open(root)?.execute(
            "UPDATE chats SET receipt=?,budget=?,shortened=? WHERE sid=? AND seq=? AND paused=0",
            params![
                serde_json::to_string(&self.refs)?,
                self.budget,
                self.shortened,
                self.sid,
                self.seq
            ],
        )?;
        Ok(())
    }
}

fn capture(db: &Connection, chat: &Chat, event: &Value, matched: bool) -> Result<()> {
    let seq = event["seq"].as_i64().context("Invalid event sequence")?;
    if seq <= chat.seq {
        return Ok(());
    }
    db.execute(
        "UPDATE chats SET seq=?,receipt='[]',budget=0,shortened=0 WHERE sid=?",
        params![seq, chat.sid],
    )?;
    if !matched || chat.paused || event["clipped"] == true || !automatic(db)? {
        return Ok(());
    }
    let text = event["text"].as_str().unwrap_or_default().trim();
    let Some((scope, topic)) = search::classify(text, &chat.scope, false) else {
        return Ok(());
    };
    if db
        .prepare_cached("SELECT 1 FROM notes WHERE scope=? AND text=?")?
        .exists(params![scope, text])?
    {
        return Ok(());
    }
    let old = if topic.is_empty() {
        None
    } else {
        db.query_row(
            "SELECT * FROM notes WHERE scope=? AND topic=? ORDER BY manual DESC,id DESC LIMIT 1",
            params![scope, topic],
            note,
        )
        .optional()?
    };
    if old
        .as_ref()
        .is_some_and(|n| n["manual"] == true || n["enabled"] == false)
    {
        return Ok(());
    }
    let id = put(
        db,
        &json!({"seq":seq,"manual":false,"topic":topic,"source":chat.sid,"scope":scope,"text":text}),
        old.as_ref(),
    )?;
    if let Some(turn) = event["turn"].as_u64().filter(|t| *t > 0 && *t < 1 << 53) {
        db.execute(
            "INSERT OR REPLACE INTO note_turn VALUES(?,?,?,?)",
            params![id, chat.sid, seq, turn],
        )?;
    }
    Ok(())
}
fn lookup(db: &Connection, chat: &Chat, function: &Value, budget: usize) -> Result<Vec<Value>> {
    if chat.paused || budget <= PREFIX.len() {
        return Ok(vec![]);
    }
    let args: Value =
        serde_json::from_str(function["arguments"].as_str().unwrap_or("")).unwrap_or_default();
    let action = args["action"].as_str().unwrap_or("");
    let q = args["query"].as_str().unwrap_or("");
    if !(1..=160).contains(&q.chars().count()) {
        return Ok(vec![]);
    }
    if action == "search" {
        return search::recall(db, chat, q, budget, false, None);
    }
    let digits = q.strip_prefix('#').unwrap_or(q);
    if digits.len() > 15 || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return Ok(vec![]);
    }
    let Ok(id) = digits.parse::<i64>() else {
        return Ok(vec![]);
    };
    let Some(n) = db
        .query_row("SELECT * FROM notes WHERE id=?", [id], note)
        .optional()?
        .filter(|v| chat.permits(v))
    else {
        return Ok(vec![]);
    };
    let text = match action {
        "read" => n["text"].clone(),
        "source" => json!(source(&n)),
        "related" => {
            return search::recall(
                db,
                chat,
                n["text"].as_str().unwrap(),
                budget,
                false,
                Some(id),
            )
        }
        _ => return Ok(vec![]),
    };
    let item = json!({"id":id,"rev":n["rev"],"text":text,"why":[action]});
    Ok(if line(&item).len() + PREFIX.len() <= budget {
        vec![item]
    } else {
        vec![]
    })
}
pub(crate) fn paired<'a>(call: &'a Value, result: &Value) -> Option<&'a str> {
    let calls = call["tool_calls"].as_array()?;
    if call["role"] != "assistant"
        || result["role"] != "tool"
        || calls.len() != 1
        || result["tool_call_id"].as_str()?.is_empty()
        || calls[0]["id"] != result["tool_call_id"]
    {
        return None;
    }
    calls[0]["function"]["name"].as_str()
}
pub(crate) fn fold(messages: &mut [Value], chars: usize, keep: usize) -> usize {
    let mut recent = 0;
    let mut shortened = 0;
    for i in (1..messages.len()).rev() {
        if !matches!(
            paired(&messages[i - 1], &messages[i]),
            Some("read" | "grep" | "glob" | "browser_read" | "browser_open")
        ) {
            continue;
        }
        recent += 1;
        if recent <= keep {
            continue;
        }
        let value = &messages[i]["content"];
        let text = if let Some(s) = value.as_str() {
            s.to_owned()
        } else if let Some(parts) = value.as_array() {
            if !parts
                .iter()
                .all(|p| p["type"] == "text" && p["text"].is_string())
            {
                continue;
            }
            parts.iter().filter_map(|p| p["text"].as_str()).collect()
        } else {
            continue;
        };
        if text.trim_start().starts_with("Error:") || text.chars().count() <= chars + 128 {
            continue;
        }
        let tail = 160.min(chars / 2);
        let head: String = text.chars().take(chars - tail).collect();
        let end: String = text
            .chars()
            .rev()
            .take(tail)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        messages[i]["content"]=json!(format!("{head}\n[Earlier observation shortened for this request. Use the original source to verify omitted details.]\n{end}"));
        shortened += 1;
    }
    shortened
}
fn allowance(context: usize, output: usize, size: usize, folded: bool) -> usize {
    let room = context
        .saturating_sub(output)
        .saturating_sub(512.max(context / 16));
    let available = room.saturating_sub(size.div_ceil(2));
    if folded && available == 0 {
        return (context / 24)
            .min(384)
            .min(room.saturating_sub(size.div_ceil(4)));
    }
    (context / 24).min(2048).min(available / 4)
}
pub fn prepare(
    root: &library::Library,
    header: &str,
    body: &mut Value,
    context: usize,
    output: usize,
) -> Result<Option<Receipt>> {
    ensure!(header.len() <= 6500, "Large memory header");
    let event: Value = serde_json::from_slice(&STANDARD.decode(header)?)?;
    let sid = event["sid"].as_str().context("No conversation")?;
    let seq = event["seq"]
        .as_i64()
        .filter(|s| (0..1 << 53).contains(s))
        .context("Invalid sequence")?;
    let text = event["text"]
        .as_str()
        .filter(|s| s.chars().count() <= 900)
        .context("Invalid memory text")?
        .trim();
    let cwd = Path::new(event["cwd"].as_str().context("No project")?);
    ensure!(cwd.is_absolute(), "Relative project");
    let path = cwd.canonicalize()?;
    let scope = if path == root.default {
        format!("chat/{sid}")
    } else {
        format!(
            "project/{}",
            state::hex(&Sha256::digest(path.as_os_str().as_encoded_bytes()))
        )
    };
    let mut budget = allowance(context, output, serde_json::to_vec(body)?.len(), false);
    let mut shortened = 0;
    if budget == 0 {
        if let Some(m) = body["messages"].as_array_mut() {
            shortened = fold(m, 1536, 3);
        }
        budget = allowance(context, output, serde_json::to_vec(body)?.len(), true);
    }
    let messages = body["messages"].as_array_mut().context("No messages")?;
    let pos = messages.iter().rposition(|m| {
        let v = &m["content"];
        m["role"] == "user"
            && !text.is_empty()
            && (v.as_str().is_some_and(|s| s.contains(text))
                || v.as_array().is_some_and(|parts| {
                    parts.iter().any(|p| {
                        p["type"] == "text" && p["text"].as_str().is_some_and(|s| s.contains(text))
                    })
                }))
    });
    let mut conn = open(root)?;
    let db = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let previous = Chat::load(&db, sid, None)?;
    if seq < previous.seq {
        return Ok(None);
    }
    let chat = Chat::load(&db, sid, Some(&scope))?;
    capture(&db, &chat, &event, pos.is_some())?;
    let Some(pos) = pos else {
        db.commit()?;
        return Ok(None);
    };
    let last = messages.len() - 1;
    let tool =
        last >= pos + 2 && paired(&messages[last - 1], &messages[last]) == Some("memory_lookup");
    let mut notes = if tool {
        lookup(
            &db,
            &chat,
            &messages[last - 1]["tool_calls"][0]["function"],
            budget,
        )?
    } else {
        search::recall(
            &db,
            &chat,
            text,
            budget.saturating_sub(REQUEST.len()),
            true,
            None,
        )?
    };
    db.commit()?;
    notes.retain(|n| n["text"] != text);
    if !notes.is_empty() {
        let mut extra = String::from(PREFIX);
        for n in &mut notes {
            extra.push_str(&line(n));
            n.as_object_mut().unwrap().remove("text");
        }
        let content = &mut messages[if tool { last } else { pos }]["content"];
        if !tool {
            extra.push_str(REQUEST)
        }
        match content {
            Value::String(s) => {
                if tool {
                    s.push_str(&extra)
                } else {
                    s.insert_str(0, &extra)
                }
            }
            Value::Array(a) => {
                let part = json!({"type":"text","text":extra});
                if tool {
                    a.push(part)
                } else {
                    a.insert(0, part)
                }
            }
            _ => return Ok(None),
        }
    }
    Ok(Some(Receipt {
        sid: sid.into(),
        seq,
        refs: notes,
        budget,
        shortened,
    }))
}
