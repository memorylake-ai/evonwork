//! Reviewed offline-to-online setup. A transfer alone never grants quick start.
use super::*;

impl Manager {
    pub(crate) fn job(&self) -> Value {
        let mut job = self.setup.lock().unwrap().clone().unwrap_or(Value::Null);
        if job["state"] == "running" && job["pausing"] != true {
            if let Some(status) = self.progress() {
                job["stage"] = status["stage"].clone();
            }
        }
        job
    }
    pub(crate) fn pause(&self, id: &Value) -> Reply {
        let mut guard = self.setup.lock().unwrap();
        let job = guard
            .as_mut()
            .filter(|j| j["id"] == *id && j["state"] == "running")
            .ok_or_else(|| conflict("Setup changed. Refresh Model setup."))?;
        job["pausing"] = json!(true);
        job["stage"] = json!("Pausing setup");
        job["detail"] = json!("Waiting for the current check to stop.");
        self.cancel.notify_one();
        ok(job.clone())
    }
    pub(super) async fn cancelled(&self) {
        while !self.interrupted() {
            self.cancel.notified().await
        }
    }
    pub(super) fn interrupted(&self) -> bool {
        self.shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
            || self
                .setup
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|v| v["pausing"] == true)
    }
}

pub(super) fn approve(db: &Store, plan: &Value, b: &Value) -> Result<Value, Fault> {
    if b["accept_trial"] != true
        || !b["switch_runtime"].is_null()
        || plan["choice"]["intent"] != "serve"
        || !plan["token"].is_string()
        || b["token"] != plan["token"]
        || b["confirmation"] != plan["confirmation"]
        || plan["download"] != 0
        || plan["blocks"] != json!([])
        || b["choice"] != plan["choice"]
    {
        return Err(conflict(
            "Review the IQ1 files and confirm the trial before starting.",
        ));
    }
    let lib = db.get("model_profiles_v1", Value::Null)?;
    let item = lib["items"]
        .as_array()
        .and_then(|items| {
            items.iter().find(|i| {
                i["id"].is_string()
                    && i["id"] == b["profile_id"]
                    && i["choice"] == plan["choice"]
                    && i["revision"].is_u64()
                    && (b["profile_revision"].is_null() || i["revision"] == b["profile_revision"])
            })
        })
        .ok_or_else(|| conflict("Profile changed. Review it again."))?;
    Ok(
        json!({"choice":item["choice"],"profile_id":item["id"],"profile_revision":item["revision"],
        "launch_fingerprint":plan["token"],"name":item["name"],"settings_revision":plan["settings_revision"]}),
    )
}

pub(crate) async fn start(h: Arc<Host>, e: Endpoint, body: Value) -> Reply {
    let current = h
        .engine
        .current
        .clone()
        .try_lock_owned()
        .map_err(|_| conflict("Server operation already in progress"))?;
    if current.is_some()
        || h.engine
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(conflict(
            "Stop the local engine before starting another profile.",
        ));
    }
    let root = h.root.clone();
    let endpoint = e.clone();
    let host = h.clone();
    let approved = tokio::task::spawn_blocking(move || -> Result<_, Fault> {
        snapshot(&host, &endpoint)?;
        let db = Store::open(&root)?;
        let plan = profiles::review(&db, &root, &body["choice"])?;
        approve(&db, &plan, &body)
    })
    .await
    .map_err(|_| upstream::unavailable())??;
    let job = begin(&h, &approved);
    tokio::spawn(run(h, current, e, approved, worker::Prepared::new));
    ok(job)
}

pub(super) fn begin(h: &Host, approved: &Value) -> Value {
    let now = state::now() / 1000;
    let job = json!({"id":token::<16>(),"state":"running","stage":"Starting profile","started":now,
        "detail":"Checking the selected model and engine.","choice":approved["choice"],"profile_id":approved["profile_id"]});
    *h.engine.progress.lock().unwrap() = Some(
        json!({"state":"starting","name":approved["name"],"started":now,"stage":job["stage"]}),
    );
    *h.engine.setup.lock().unwrap() = Some(job.clone());
    job
}

pub(super) async fn run(
    h: Arc<Host>,
    mut current: tokio::sync::OwnedMutexGuard<Option<Running>>,
    e: Endpoint,
    approved: Value,
    prepare: impl AsyncFn(&std::path::Path, PathBuf) -> Result<worker::Prepared>,
) {
    let outcome = transition(&h, &mut current, &e, "setup", &approved, prepare).await;
    let mut guard = h.engine.setup.lock().unwrap();
    let job = guard.as_mut().unwrap();
    if let Err(error) = outcome {
        job["state"] = json!(if job["pausing"] == true {
            "cancelled"
        } else {
            "failed"
        });
        job["stage"] = json!("Setup stopped");
        job["detail"] = json!(if job["pausing"] == true {
            "Setup stopped. Your profile and files are saved."
        } else {
            error.1
        });
    }
    *h.engine.progress.lock().unwrap() = None;
}

// Called under the same SQLite write transaction as the endpoint and quick-start record.
pub(super) fn mark_verified(db: &Store, saved: &Value) -> Result<(), Fault> {
    let mut lib = db.get("model_profiles_v1", Value::Null)?;
    let item = lib["items"]
        .as_array_mut()
        .and_then(|items| {
            items.iter_mut().find(|i| {
                i["id"] == saved["profile_id"]
                    && i["revision"] == saved["profile_revision"]
                    && i["choice"] == saved["choice"]
            })
        })
        .ok_or_else(|| conflict("Profile changed during verification. Review it again."))?;
    item["prepared"] = json!(true);
    item["verified"] = json!({"time":saved["time"],"fingerprint":saved["launch_fingerprint"],
        "ttft_ms":saved["result"]["ttft_ms"],"peak_bytes":saved["result"]["peak_bytes"]});
    db.set("model_profiles_v1", &lib)?;
    Ok(())
}
