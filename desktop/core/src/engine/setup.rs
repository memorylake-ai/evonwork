//! Reviewed first start and confirmed profile switch. A transfer alone never grants quick start.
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
            .filter(|j| {
                j["id"] == *id
                    && j["state"] == "running"
                    && j["restoring"] != true
                    && j["finishing"] != true
            })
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

pub(super) fn approve(
    db: &Store,
    plan: &Value,
    b: &Value,
    owned: Option<&str>,
) -> Result<Value, Fault> {
    if b["accept_trial"] != true
        || b["switch_runtime"] != json!(owned)
        || (owned.is_some() && plan["listening"] != true)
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
    if owned.is_some() && item["prepared"] != true {
        return Err(conflict("Prepare the profile before switching."));
    }
    Ok(
        json!({"switch_runtime":owned,"choice":item["choice"],"profile_id":item["id"],"profile_revision":item["revision"],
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
    if body["choice"]["intent"] == "verify" {
        return reports::start(h, current, e, body).await;
    }
    let owned = current.as_ref().map(|live| live.service.id.clone());
    if owned.is_none() && body["switch_runtime"].is_string() && !body["profile_revision"].is_u64() {
        return Err(conflict(startup::CHANGED));
    }
    if h.engine
        .shutting_down
        .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(conflict(
            "The server changed. Review the active profile before switching.",
        ));
    }
    let root = h.root.clone();
    let endpoint = e.clone();
    let host = h.clone();
    let approved = tokio::task::spawn_blocking(move || -> Result<_, Fault> {
        snapshot(&host, &endpoint)?;
        let db = Store::open(&root)?;
        let (plan, owned) =
            switching::launch_review(&host, &db, &endpoint, &body["choice"], owned)?;
        approve(&db, &plan, &body, owned.as_deref())
    })
    .await
    .map_err(|_| upstream::unavailable())??;
    let job = begin(&h, &approved);
    tokio::spawn(run(h, current, e, approved, worker::Prepared::new));
    ok(job)
}

pub(super) fn begin(h: &Host, approved: &Value) -> Value {
    let now = state::now() / 1000;
    let verify = approved["choice"]["intent"] == "verify";
    let (stage, detail) = if verify {
        (
            "Waiting for the engine",
            "Checking the running engine without restarting it.",
        )
    } else {
        (
            "Starting profile",
            "Checking the selected model and engine.",
        )
    };
    let job = json!({"id":token::<16>(),"state":"running","stage":stage,"started":now,
        "switch_runtime":approved["switch_runtime"],"detail":detail,"choice":approved["choice"],"profile_id":approved["profile_id"]});
    *h.engine.progress.lock().unwrap() = Some(
        json!({"state":"starting","switching":approved["switch_runtime"].is_string(),"name":approved["name"],"started":now,"stage":job["stage"]}),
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
    if let Err(error) = outcome {
        let failure = {
            let mut guard = h.engine.setup.lock().unwrap();
            let job = guard.as_mut().unwrap();
            if job["pausing"] == true
                || h.engine
                    .shutting_down
                    .load(std::sync::atomic::Ordering::Acquire)
            {
                None
            } else {
                job["finishing"] = json!(true);
                let mut report = reports::startup(&approved, Err(&error));
                if let Some(restored) = job["restored"].as_bool() {
                    report["decision"] = json!(if restored {
                        "The previous profile was restored."
                    } else {
                        "The previous profile could not be restored."
                    });
                }
                Some(report)
            }
        };
        let cancelled = failure.is_none();
        let saved = match failure {
            Some(report) => reports::save_completed(&h, report).await,
            None => None,
        };
        let mut guard = h.engine.setup.lock().unwrap();
        let job = guard.as_mut().unwrap();
        job["finishing"] = json!(false);
        job["report_unavailable"] = json!(!cancelled && saved.is_none());
        if let Some(report) = saved {
            job["selfcheck"] = report;
        }
        job["state"] = json!(if cancelled { "cancelled" } else { "failed" });
        job["stage"] = json!(match job["restored"].as_bool() {
            Some(true) => "Previous profile restored",
            Some(false) => "Could not restore the previous profile",
            None => "Setup stopped",
        });
        if !cancelled && error.1 == startup::SWITCH_REFUSED {
            job["retry_previous"] = json!(true);
        }
        job["detail"] = json!(if cancelled {
            "Setup stopped. Your profile and files are saved."
        } else {
            error.1
        });
    }
    *h.engine.progress.lock().unwrap() = None;
}

pub(super) fn check_target(db: &Store, approved: &Value) -> Result<(), Fault> {
    let lib = db.get("model_profiles_v1", Value::Null)?;
    if !lib["items"].as_array().is_some_and(|items| {
        items.iter().any(|item| {
            item["id"] == approved["profile_id"]
                && item["revision"] == approved["profile_revision"]
                && item["prepared"] == true
                && item["choice"] == approved["choice"]
        })
    }) {
        return Err(conflict(
            "The selected profile changed. Review it before switching.",
        ));
    }
    Ok(())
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

pub(super) fn succeed(job: &mut Value, report: Value, receipt: &Value) {
    job["selfcheck"] = report;
    job["result"] = receipt.clone();
    job["state"] = json!("ready");
    job["stage"] = json!("Profile verified");
    job["detail"] = json!("The stream and tool check passed. Your server is ready.");
}
