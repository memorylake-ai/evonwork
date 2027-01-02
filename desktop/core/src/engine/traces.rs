//! Owner-only inspection. Only allowlisted metadata crosses the storage boundary.
use crate::*;
use rusqlite::{params, OptionalExtension};
use std::{collections::HashMap, path::Path};
use tokio::sync::{oneshot, watch};

async fn database<T: Send + 'static>(
    root: &Path,
    op: impl FnOnce(&mut Store) -> Result<T> + Send + 'static,
) -> Result<T, Fault> {
    let root = root.to_owned();
    tokio::task::spawn_blocking(move || op(&mut Store::open(&root)?))
        .await
        .map_err(|_| upstream::unavailable())?
        .map_err(Into::into)
}

pub(super) async fn enabled(root: &Path) -> Result<bool, Fault> {
    database(root, |db| Ok(db.get("tracing", json!(false))? == true)).await
}

fn save(db: &mut Store, epoch: &Value, row: &Value) -> Result<()> {
    let tx =
        db.0.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
    // Clearing history also invalidates completions from before the clear.
    tx.execute("INSERT INTO traces(id,body) SELECT ?,? WHERE COALESCE((SELECT value FROM settings WHERE key='trace_epoch'),'null')=?",
        params![row["id"].as_str(),row.to_string(),epoch.to_string()])?;
    tx.execute("DELETE FROM traces WHERE seq <= (SELECT seq FROM traces ORDER BY seq DESC LIMIT 1 OFFSET 500)",[])?;
    tx.commit()?;
    Ok(())
}

fn clear(db: &mut Store) -> Result<Value> {
    let tx = db.0.transaction()?;
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES('trace_epoch',?)",
        [json!(token::<16>()).to_string()],
    )?;
    tx.execute("DELETE FROM traces", [])?;
    tx.commit()?;
    Ok(json!({"cleared":true}))
}

#[derive(Default)]
pub(super) struct Journal {
    pending: Mutex<HashMap<String, watch::Receiver<()>>>,
}

impl Journal {
    pub(super) async fn control(&self, root: &Path, path: String, req: Request) -> Reply {
        match (req.method().as_str(), path.as_str()) {
            ("PUT", "/nano/tracing") => {
                let enabled = read_json(req, 1024).await?["enabled"]
                    .as_bool()
                    .ok_or_else(|| bad("enabled must be a boolean"))?;
                database(root, move |db| db.set("tracing", &json!(enabled))).await?;
                ok(json!({"enabled":enabled}))
            }
            ("GET", "/nano/traces") => {
                let items = database(root, |db| {
                    db.rows("SELECT body FROM traces ORDER BY seq DESC LIMIT 100")
                })
                .await?;
                ok(json!({"items":items}))
            }
            ("DELETE", "/nano/traces") => ok(database(root, clear).await?),
            ("GET", path)
                if path
                    .strip_prefix("/nano/traces/req_")
                    .is_some_and(|v| console::hex(v, 32)) =>
            {
                let id = path.trim_start_matches("/nano/traces/").to_owned();
                let pending = self.pending.lock().unwrap().get(&id).cloned();
                if let Some(mut rx) = pending {
                    let _ = tokio::time::timeout(Duration::from_secs(2), rx.changed()).await;
                }
                let body = database(root, move |db| {
                    Ok(db
                        .0
                        .query_row("SELECT body FROM traces WHERE id=?", [id], |r| {
                            r.get::<_, String>(0)
                        })
                        .optional()?)
                })
                .await?;
                let text = body.ok_or(Fault(StatusCode::NOT_FOUND, "Trace not found"))?;
                ok(serde_json::from_str(&text).map_err(anyhow::Error::from)?)
            }
            _ => Err(Fault(StatusCode::NOT_FOUND, "Unsupported local route")),
        }
    }

    pub(super) async fn record(
        self: &Arc<Self>,
        root: &Path,
        headers: &HeaderMap,
        meter: &mut super::usage::Measurement,
        route: &'static str,
    ) -> Result<Recording, Fault> {
        let start = Instant::now();
        let time = state::now();
        let mut setting = None;
        for name in ["x-evoninfer-trace", "x-nano-trace"] {
            if headers.contains_key(name) {
                let Some(value @ ("on" | "off")) = one(headers, name) else {
                    return Err(bad("Invalid tracing option"));
                };
                if setting
                    .replace(value == "on")
                    .is_some_and(|v| v != (value == "on"))
                {
                    return Err(bad("Trace headers disagree"));
                }
            }
        }
        if headers.contains_key("x-evon-decode-mode") {
            return Err(bad("Unsupported decode override"));
        }
        let id = meter.id().to_owned();
        let mut recording = Recording { id, writer: None };
        if setting == Some(false) {
            return Ok(recording);
        }
        let epoch = database(root, move |db| {
            let epoch = db.get("trace_epoch", Value::Null)?;
            Ok(
                (setting == Some(true) || db.get("tracing", json!(false))? == true)
                    .then_some(epoch),
            )
        })
        .await
        .unwrap_or_else(|_| {
            // Optional diagnostics must not stop an otherwise valid request.
            eprintln!("Could not read trace settings. Recording disabled");
            None
        });
        if let Some(epoch) = epoch {
            let (tx, rx) = oneshot::channel();
            meter.trace(Capture {
                start,
                queued: None,
                tx,
                data: json!({"id":recording.id,"time":time,"route":route,"native":{},"spans":[]}),
            });
            recording.writer = Some(Writer {
                journal: self.clone(),
                root: root.to_owned(),
                epoch,
                rx,
            });
        }
        Ok(recording)
    }
}

pub(super) struct Capture {
    start: Instant,
    queued: Option<f64>,
    data: Value,
    tx: oneshot::Sender<Value>,
}
impl Capture {
    fn ms(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }
    pub fn phase(&mut self, phase: &str) {
        match phase {
            "queued" => self.queued = Some(self.ms()),
            "generating" => {
                if let Some(start) = self.queued.take() {
                    let end = self.ms();
                    self.data["queue_ms"] = json!(end - start);
                    self.data["spans"] = json!([{"phase":"queue","start_ms":start,"end_ms":end}]);
                }
            }
            _ => {}
        }
    }
    pub fn observe(&mut self, usage: &Value) {
        for (src, dst) in [
            ("prompt_tokens", "input_tokens"),
            ("completion_tokens", "output_tokens"),
        ] {
            if let Some(n) = usage[src].as_u64().filter(|v| *v <= u32::MAX as u64) {
                self.data[dst] = json!(n);
            }
        }
        if let Some(n) = usage["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .filter(|n| Some(*n) <= self.data["input_tokens"].as_u64())
        {
            self.data["native"]["cached_tokens"] = json!(n);
        }
    }
    pub fn finish(mut self, error: bool) {
        let elapsed = self.ms();
        self.data["total_ms"] = json!(elapsed);
        self.data["spans"].as_array_mut().unwrap().insert(
            0,
            json!({"phase":"request","start_ms":0.0,"end_ms":elapsed}),
        );
        self.data["error"] = json!(error);
        let _ = self.tx.send(self.data);
    }
}

pub(super) struct Recording {
    id: String,
    writer: Option<Writer>,
}
struct Writer {
    journal: Arc<Journal>,
    root: PathBuf,
    epoch: Value,
    rx: oneshot::Receiver<Value>,
}
impl Recording {
    pub(super) async fn complete(self, mut reply: Response) -> Response {
        let mode =
            axum::http::HeaderValue::from_static(if self.writer.is_some() { "on" } else { "off" });
        let headers = reply.headers_mut();
        headers.insert("x-request-id", self.id.parse().unwrap());
        headers.insert("x-evoninfer-trace", mode.clone());
        headers.insert("x-nano-trace", mode);
        if let Some(writer) = self.writer {
            let status = reply.status().as_u16();
            let id = self.id;
            let (done, wait) = watch::channel(());
            writer
                .journal
                .pending
                .lock()
                .unwrap()
                .insert(id.clone(), wait);
            // The body may own the meter. Never wait for it before returning a stream.
            let task = tokio::spawn(async move {
                if let Ok(mut row) = writer.rx.await {
                    row["status"] = json!(status);
                    if database(&writer.root, move |db| save(db, &writer.epoch, &row))
                        .await
                        .is_err()
                    {
                        eprintln!("Could not store request trace");
                    }
                }
                writer.journal.pending.lock().unwrap().remove(&id);
                drop(done);
            });
            if one(reply.headers(), "content-type") != Some("text/event-stream") {
                let _ = task.await;
            }
        }
        reply
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn request_traces_retention_and_clear_invalidate_old_writers() {
        let dir = tempfile::tempdir().unwrap();
        let mut db = Store::open(&dir.path().canonicalize().unwrap()).unwrap();
        db.0.execute_batch("WITH RECURSIVE records(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM records WHERE n<500) INSERT INTO traces(id,body) SELECT n,'{}' FROM records").unwrap();
        let row = json!({"id":"new"});
        save(&mut db, &Value::Null, &row).unwrap();
        let rows = db
            .rows("SELECT body FROM traces ORDER BY seq DESC")
            .unwrap();
        assert_eq!(rows.len(), 500);
        assert_eq!(rows[0], row);
        clear(&mut db).unwrap();
        save(&mut db, &Value::Null, &row).unwrap();
        assert!(db.rows("SELECT body FROM traces").unwrap().is_empty());
        let epoch = db.get("trace_epoch", Value::Null).unwrap();
        save(&mut db, &epoch, &row).unwrap();
        assert_eq!(db.rows("SELECT body FROM traces").unwrap(), vec![row]);
    }
}
