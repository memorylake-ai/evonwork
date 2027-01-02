//! Daily, per-credential aggregates only. Never persist request or response text.
use crate::*;
use rusqlite::params;
use std::{collections::BTreeMap, path::Path};

const DAY: i64 = 86_400_000;
const FIELDS: [&str; 4] = ["requests", "errors", "input_tokens", "output_tokens"];
#[derive(Default)]
pub struct Usage(Mutex<BTreeMap<String, Live>>);
struct Live {
    traced: bool,
    route: &'static str,
    key: String,
    phase: &'static str,
    started: i64,
}
pub struct Measurement {
    capture: Option<super::traces::Capture>,
    usage: Arc<Usage>,
    id: String,
    root: PathBuf,
    key: String,
    done: bool,
    tokens: [i64; 2],
    line: Vec<u8>,
    skip: bool,
}
impl Usage {
    pub fn begin(self: &Arc<Self>, root: &Path, key: &str, route: &'static str) -> Measurement {
        let id = format!("req_{}", state::hex(&rand::random::<[u8; 16]>()));
        self.0.lock().unwrap().insert(
            id.clone(),
            Live {
                traced: false,
                route,
                key: key.into(),
                phase: "connected",
                started: state::now(),
            },
        );
        Measurement {
            capture: None,
            usage: self.clone(),
            id,
            key: key.to_owned(),
            root: root.to_owned(),
            done: false,
            tokens: [0, 0],
            line: vec![],
            skip: false,
        }
    }
    pub fn activity(&self) -> Value {
        let items: Vec<_> = self
            .0
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, v)| v.traced && v.phase != "connected")
            .map(|(id, v)| json!({"id":id,"route":v.route,"started":v.started,"elapsed_ms":(state::now()-v.started).max(0),"phase":if v.phase=="queued"{"queue"}else{"inference"}}))
            .collect();
        json!({"items":items})
    }
    pub async fn snapshot(self: &Arc<Self>, root: &Path, days: i64) -> Result<Value, Fault> {
        let root = root.to_owned();
        let usage = self.clone();
        tokio::task::spawn_blocking(move || usage.load(&root, state::now(), days))
            .await
            .map_err(|_| upstream::unavailable())?
            .map_err(Into::into)
    }
    fn load(&self, root: &Path, now: i64, days: i64) -> Result<Value> {
        ensure!(matches!(days, 1 | 7 | 30), "Unsupported period");
        let today = now / DAY;
        let start = today - days + 1;
        let mut db = Store::open(root)?;
        let tx = db.0.transaction()?;
        let mut keys = BTreeMap::new();
        let item = |key: &str, label: &str, revoked: bool| {
            json!({"id":key,"name":label,"revoked":revoked,"open_connections":0,
            "generating":0,"queued":0,"last_used":null,"requests":0,"errors":0,"input_tokens":0,"output_tokens":0})
        };
        keys.insert("owner".to_owned(), item("owner", "Owner key", false));
        let mut names = tx.prepare("SELECT id,name FROM api_keys")?;
        let mut rows = names.query([])?;
        while let Some(row) = rows.next()? {
            let key: String = row.get(0)?;
            keys.insert(key.clone(), item(&key, &row.get::<_, String>(1)?, false));
        }
        let mut daily = vec![];
        if days > 1 {
            for d in start..=today {
                daily.push(json!({"start_ms":d*DAY,"keys":[],"denied_requests":0}));
            }
        }
        let mut totals = [0i64; 4];
        let mut denied = 0;
        let mut history=tx.prepare("SELECT day,key_id,label,requests,errors,input_tokens,output_tokens,last_used FROM api_usage WHERE day BETWEEN ? AND ? ORDER BY day,key_id")?;
        let mut rows = history.query(params![start, today])?;
        while let Some(row) = rows.next()? {
            let day = row.get::<_, i64>(0)?;
            let key: String = row.get(1)?;
            let index = (day - start) as usize;
            if key == "denied" {
                let n = row.get::<_, i64>(3)?;
                denied += n;
                if days > 1 {
                    daily[index]["denied_requests"] = json!(n)
                }
                continue;
            }
            let label: String = row.get(2)?;
            let k = keys
                .entry(key.clone())
                .or_insert_with(|| item(&key, &label, true));
            let last: i64 = row.get(7)?;
            let mut record = json!({"id":key,"last_used":last});
            k["last_used"] = json!(last);
            for (i, field) in FIELDS.iter().enumerate() {
                let n = row.get::<_, i64>(i + 3)?;
                totals[i] += n;
                k[*field] = json!(k[*field].as_i64().unwrap() + n);
                record[*field] = json!(n);
            }
            if days > 1 {
                daily[index]["keys"].as_array_mut().unwrap().push(record)
            }
        }
        let mut result = json!({"as_of":now,"days":days,"from_ms":start*DAY,"daily":daily,"denied_requests":denied,
            "open_connections":0,"generating":0,"queued":0,"totals":{}});
        for (field, v) in FIELDS.iter().zip(totals) {
            result["totals"][*field] = json!(v)
        }
        for live in self.0.lock().unwrap().values() {
            if live.key == "denied" {
                continue;
            }
            let key = keys
                .entry(live.key.clone())
                .or_insert_with(|| item(&live.key, "Revoked key", true));
            for field in ["open_connections", live.phase] {
                if field == "connected" {
                    continue;
                }
                for row in [&mut result, &mut *key] {
                    row[field] = json!(row[field].as_u64().unwrap() + 1)
                }
            }
        }
        let mut keys: Vec<_> = keys.into_values().collect();
        keys.sort_by(|a, b| {
            b["requests"]
                .as_i64()
                .cmp(&a["requests"].as_i64())
                .then_with(|| a["name"].as_str().cmp(&b["name"].as_str()))
        });
        result["keys"] = json!(keys);
        Ok(result)
    }
}
impl Measurement {
    pub(super) fn id(&self) -> &str {
        &self.id
    }
    pub(super) fn trace(&mut self, capture: super::traces::Capture) {
        self.capture = Some(capture);
        if let Some(live) = self.usage.0.lock().unwrap().get_mut(&self.id) {
            live.traced = true
        }
    }
    pub fn phase(&mut self, phase: &'static str) {
        if let Some(c) = self.capture.as_mut() {
            c.phase(phase)
        }
        if let Some(live) = self.usage.0.lock().unwrap().get_mut(&self.id) {
            live.phase = phase
        }
    }
    pub fn observe(&mut self, body: &Value) {
        let usage = &body["usage"];
        if let Some(c) = self.capture.as_mut() {
            c.observe(usage)
        }
        for (i, k) in ["prompt_tokens", "completion_tokens"].iter().enumerate() {
            if let Some(v) = usage[*k].as_u64().filter(|n| *n <= u32::MAX as u64) {
                self.tokens[i] = v as i64
            }
        }
    }
    pub fn chunk(&mut self, bytes: &[u8]) {
        for part in bytes.split_inclusive(|b| *b == b'\n') {
            if self.line.len() + part.len() > 65536 {
                self.skip = true
            }
            if !self.skip {
                self.line.extend_from_slice(part)
            }
            if part.ends_with(b"\n") {
                if !self.skip {
                    if let Some(Ok(v)) = self
                        .line
                        .strip_prefix(b"data:")
                        .map(serde_json::from_slice::<Value>)
                    {
                        self.observe(&v)
                    }
                }
                self.line.clear();
                self.skip = false;
            }
        }
    }
    fn record(&mut self, error: bool) -> tokio::task::JoinHandle<()> {
        self.done = true;
        if let Some(c) = self.capture.take() {
            c.finish(error)
        }
        self.usage.0.lock().unwrap().remove(&self.id);
        let (key, root, tokens) = (self.key.clone(), self.root.clone(), self.tokens);
        let stamp = state::now();
        tokio::task::spawn_blocking(move || {
            if save(&root, &key, stamp, error, tokens).is_err() {
                eprintln!("Could not store local API usage")
            }
        })
    }
    pub async fn finish(mut self, error: bool) {
        let _ = self.record(error).await;
    }
}
impl Drop for Measurement {
    fn drop(&mut self) {
        if !self.done {
            drop(self.record(true))
        }
    }
}
fn save(root: &Path, key: &str, now: i64, error: bool, tokens: [i64; 2]) -> Result<()> {
    let mut db = Store::open(root)?;
    let tx = db.0.transaction()?;
    let day = now / DAY;
    let fallback = match key {
        "owner" => "Owner key",
        "denied" => "Unverified",
        _ => "Revoked key",
    };
    tx.execute("INSERT INTO api_usage VALUES (?1, ?2, COALESCE((SELECT name FROM api_keys WHERE id=?2),
        (SELECT label FROM api_usage WHERE key_id=?2 ORDER BY day DESC LIMIT 1),?3),1,?4,?5,?6,?7)
        ON CONFLICT(day,key_id) DO UPDATE SET requests=requests+1,errors=errors+excluded.errors,
        input_tokens=input_tokens+excluded.input_tokens,output_tokens=output_tokens+excluded.output_tokens,
        last_used=max(last_used,excluded.last_used)",params![day,key,fallback,error,tokens[0],tokens[1],now])?;
    tx.execute("DELETE FROM api_usage WHERE day < ?", [day - 29])?;
    tx.commit()?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn fragmented_usage_and_revoked_keys() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let db = Store::open(&root).unwrap();
        let issued = db.issue("client").unwrap();
        let key = issued["id"].as_str().unwrap();
        let usage = Arc::new(Usage::default());
        let mut m = usage.begin(&root, key, "/v1/chat/completions");
        m.phase("generating");
        assert_eq!(usage.activity()["items"], json!([]));
        assert_eq!(usage.snapshot(&root, 1).await.unwrap()["generating"], 1);
        m.chunk(&vec![b'x'; 70000]);
        m.chunk(b"\ndata: {\"us");
        m.chunk(b"age\":{\"prompt_tokens\":11,\"completion_tokens\":7}}\r\ndata: [DONE]\n\n");
        m.finish(false).await;
        db.revoke(key).unwrap();
        let now = state::now();
        save(&root, "denied", now, true, [0, 0]).unwrap();
        save(&root, key, now - DAY, true, [1, 0]).unwrap();
        let v = usage.load(&root, now, 7).unwrap();
        assert_eq!(v["keys"][0]["name"], "client");
        assert_eq!(v["keys"][0]["revoked"], true);
        assert_eq!(
            v["totals"],
            json!({"requests":2,"errors":1,"input_tokens":12,"output_tokens":7})
        );
        assert_eq!(v["denied_requests"], 1);
        assert_eq!(v["daily"][6]["keys"][0]["output_tokens"], 7);
        assert_eq!(v["open_connections"], 0);
    }
}
