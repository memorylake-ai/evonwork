//! Preflight, reviewed startup and live checks share one bounded local history.
mod preflight;
use super::*;
pub(crate) use preflight::run as preflight;
use sha2::{Digest, Sha256};

const KEY: &str = "engine_live_checks_v1";

pub(crate) fn history(db: &Store) -> Result<Value, Fault> {
    Ok(db.get(KEY, json!([]))?)
}

fn append(db: &Store, report: &Value) -> Result<(), Fault> {
    // A live result can arrive while a separate window saves a preflight.
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)
        .map_err(anyhow::Error::from)?;
    insert(db, report)?;
    tx.commit().map_err(anyhow::Error::from)?;
    Ok(())
}

// The caller holds an immediate transaction. A successful setup must publish
// its profile, endpoint and check together, without a nested transaction.
pub(super) fn insert(db: &Store, report: &Value) -> Result<(), Fault> {
    let mut entries = history(db)?;
    let rows = entries
        .as_array_mut()
        .ok_or_else(|| conflict("Invalid check history"))?;
    rows.insert(0, report.clone());
    rows.truncate(10);
    db.set(KEY, &entries)?;
    Ok(())
}

pub(crate) fn verified_id(h: &Host, e: &Endpoint, runtime: &Value) -> Option<String> {
    let current = h.engine.current.try_lock().ok()?;
    let s = &current.as_ref()?.service;
    if runtime != &s.id || !same_endpoint(h, e) || !s.owns_endpoint(e) {
        return None;
    }
    let id = s.verified.lock().unwrap().clone();
    id
}

pub(crate) fn review(
    db: &Store,
    root: &std::path::Path,
    owned: Option<&str>,
) -> Result<Value, Fault> {
    let ready = db.get("setup_last_ready", Value::Null)?;
    let mut choice = json!({"intent":"verify"});
    let endpoint = settings::local_endpoint(db)?;
    let active =
        owned.filter(|id| switching::identifies(&ready, id) && ready["endpoint"] == endpoint);
    if active.is_some() {
        choice = ready["choice"].clone();
        choice["intent"] = json!("verify");
        for k in ["context", "slots"] {
            choice[k] = ready["result"]["profile"][k].clone();
        }
    }
    let mut plan = profiles::review(db, root, &choice)?;
    let blocks = if active.is_some() {
        json!([])
    } else {
        json!(["Start a local IQ1 profile before running a live check."])
    };
    let identity = json!([
        "verify",
        active,
        ready["profile_id"],
        plan["endpoint"],
        plan["choice"]
    ]);
    plan["token"] = json!(state::hex(&Sha256::digest(identity.to_string().as_bytes())));
    plan["confirmation"] = json!("Verify the running engine");
    plan["listening"] = json!(active.is_some());
    plan["experimental"] = json!(false);
    plan["download"] = json!(0);
    plan["disk_needed"] = json!(0);
    plan["blocks"] = blocks.clone();
    plan["admission_blocks"] = blocks;
    plan["block_reasons"] = if active.is_some() {
        json!([])
    } else {
        json!([7])
    };
    Ok(plan)
}

pub(super) async fn start(
    h: Arc<Host>,
    current: tokio::sync::OwnedMutexGuard<Option<Running>>,
    e: Endpoint,
    body: Value,
) -> Reply {
    let stale = || conflict("The running engine changed. Review the live check again.");
    let s = current.as_ref().ok_or_else(stale)?.service.clone();
    let host = h.clone();
    let endpoint = e.clone();
    let worker = s.clone();
    let approved = tokio::task::spawn_blocking(move || -> Result<Value, Fault> {
        let (ready, _, _) = snapshot(&host, &endpoint)?;
        let plan = review(&Store::open(&host.root)?, &host.root, Some(&worker.id))?;
        if !worker.owns_endpoint(&endpoint)
            || plan["blocks"] != json!([])
            || ready["result"]["profile"] != worker.profile
            || !body["switch_runtime"].is_null()
            || !body["profile_id"].is_null()
            || ["choice", "token", "confirmation"]
                .iter()
                .any(|k| body[*k] != plan[*k])
        {
            return Err(stale());
        }
        Ok(json!({"name":ready["name"],"profile_id":ready["profile_id"],"choice":plan["choice"]}))
    })
    .await
    .map_err(|_| upstream::unavailable())??;
    if !same_endpoint(&h, &e)
        || h.engine
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
    {
        return Err(stale());
    }
    let ticket = s.gate.register(false)?;
    let job = setup::begin(&h, &approved);
    tokio::spawn(async move {
        let _current = current;
        let mut active = None;
        let result = tokio::select! {
            biased;
            _=h.engine.cancelled()=>None,
            result=async {
                active=Some(ticket.enter().await);
                if !same_endpoint(&h,&e) {return None;}
                Some(check::verify(&h,&s).await)
            }=>result,
        };
        finish(&h, &s, &e, result).await;
        drop(active);
        *h.engine.progress.lock().unwrap() = None;
    });
    ok(job)
}

fn report(profile: &Value, result: Result<&Value, &Fault>) -> Value {
    let mut active = json!({});
    for k in [
        "context",
        "slots",
        "kernel",
        "weight_release",
        "engine_version",
        "engine_limit_bytes",
        "max_tokens",
        "dflash",
        "persistent_prefix",
    ] {
        active[k] = profile[k].clone();
    }
    let mut r = json!({"id":token::<16>(),"mode":"verify","created":state::now(),"model":MODEL,"active":active});
    match result {
        Ok(v) => {
            r["status"] = json!("pass");
            r["measurements"] = json!({"ttft_ms":v["ttft_ms"],"tool_requests":v["tool_requests"],"peak_bytes":v["peak_bytes"]});
            r["checks"] = json!([{"name":"Streaming answer","status":"pass","message":"Received the expected complete answer."},
                {"name":"Agent tools","status":"pass","message":"Verified the tool call and a fresh receipt."}]);
        }
        Err(err) => {
            r["status"] = json!("fail");
            r["checks"] = json!([{"name":"Live engine","status":"fail","message":err.1}]);
        }
    }
    r
}

pub(super) fn startup(approved: &Value, result: Result<&Value, &Fault>) -> Value {
    let mut record = match result {
        Ok(receipt) => report(&receipt["profile"], Ok(receipt)),
        Err(error) => {
            json!({"id":token::<16>(),"created":state::now(),"model":MODEL,"status":"fail",
            "checks":[{"name":"Profile startup","status":"fail","message":error.1}]})
        }
    };
    record["mode"] = json!("serve");
    record["schema"] = json!("evoninfer.selfcheck.v1");
    let choice = &approved["choice"];
    record["selection"] = json!({"variant":choice["variant"],"weight_release":choice["weight_release"],
        "context":choice["context"],"slots":choice["slots"],"kernel":choice["kernel"],
        "draft":choice["draft"],"workload":choice["workload"]});
    record
}

pub(super) async fn save_completed(h: &Host, record: Value) -> Option<Value> {
    let root = h.root.clone();
    tokio::task::spawn_blocking(move || {
        let db = Store::open(&root).ok()?;
        append(&db, &record).ok()?;
        Some(record)
    })
    .await
    .ok()
    .flatten()
}

async fn finish(h: &Host, s: &Service, e: &Endpoint, result: Option<Result<Value, Fault>>) {
    {
        let mut guard = h.engine.setup.lock().unwrap();
        let job = guard.as_mut().unwrap();
        if result.is_none() || job["pausing"] == true || !same_endpoint(h, e) {
            job["state"] = json!("cancelled");
            job["stage"] = json!("Live check cancelled");
            job["detail"] = json!("No new check was saved.");
            return;
        }
        job["finishing"] = json!(true);
    }
    let result = result.unwrap();
    let record = report(&s.profile, result.as_ref());
    *s.verified.lock().unwrap() = None;
    let saved = save_completed(h, record).await;
    let mut guard = h.engine.setup.lock().unwrap();
    let job = guard.as_mut().unwrap();
    job["finishing"] = json!(false);
    job["report_unavailable"] = json!(saved.is_none());
    if let Some(record) = saved {
        job["selfcheck"] = record;
    }
    match result {
        Ok(mut v) => {
            *s.verified.lock().unwrap() = job["selfcheck"]["id"].as_str().map(str::to_owned);
            v["profile"] = s.profile.clone();
            job["result"] = v;
            job["state"] = json!("ready");
            job["stage"] = json!("Live check passed");
            job["detail"] = json!("Streaming and tool use verified on the running engine.");
        }
        Err(err) => {
            job["state"] = json!("failed");
            job["stage"] = json!("Live check failed");
            job["detail"] = json!(err.1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_ten_redacted_reports_survive_reopen() {
        let home = tempfile::tempdir().unwrap();
        let root = &home.path().canonicalize().unwrap();
        let profile = json!({"context":32768,"library":"/private/test","key":"sensitive"});
        for n in 1..=11 {
            let result = Ok(json!({"text":"sensitive","ttft_ms":n,"agent":"sensitive"}));
            append(
                &Store::open(root).unwrap(),
                &report(&profile, result.as_ref()),
            )
            .unwrap();
        }
        let db = Store::open(root).unwrap();
        let records = history(&db).unwrap();
        assert_eq!(records.as_array().unwrap().len(), 10);
        assert_eq!(records[0]["measurements"]["ttft_ms"], 11);
        assert_eq!(records[9]["measurements"]["ttft_ms"], 2);
        assert!(!records.to_string().contains("sensitive"));
        assert!(!records.to_string().contains("/private"));
        let offline = review(&db, root, None).unwrap();
        assert!(!offline["blocks"].as_array().unwrap().is_empty());
    }
}
