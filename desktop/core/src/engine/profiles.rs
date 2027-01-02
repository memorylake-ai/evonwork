//! A profile is durable independently of any download or running worker.
use super::{
    conflict,
    contract::{self, MODEL, RELEASE, TAG},
    download, reports,
};
use crate::*;

use sha2::{Digest, Sha256};
use std::{path::Path, sync::LazyLock};

const KEY: &str = "model_profiles_v1";
const VARIANT: &str = "GGUF UD-IQ1_S";
const NAME: &str = "MemoryLake-Agent-IQ1";
fn empty() -> Value {
    json!({"items":[],"default":null,"downloads":[]})
}
fn snapshot(mut lib: Value) -> Value {
    let mut notices = vec![];
    if let Some(jobs) = lib["downloads"].as_array_mut() {
        for job in jobs.iter_mut().filter_map(Value::as_object_mut) {
            if job.get("state").and_then(Value::as_str) == Some("ready")
                && job.contains_key("finished")
            {
                notices.push(
                    json!({"id":job.get("id"),"time":job.get("finished"),"name":job.get("name")}),
                );
            }
            for key in ["choice", "binding", "endpoint"] {
                job.remove(key);
            }
        }
    }
    lib["notices"] = json!(notices);
    if let Some(items) = lib["items"].as_array_mut() {
        for item in items {
            if item["choice"]["weight_release"] == RELEASE {
                item["weight_name"] = json!(NAME)
            }
        }
    }
    lib
}
fn command(binary: &str, args: &[&str]) -> String {
    std::process::Command::new(binary)
        .args(args)
        .env_clear()
        .output()
        .ok()
        .filter(|r| r.status.success())
        .and_then(|r| String::from_utf8(r.stdout).ok())
        .unwrap_or_default()
        .trim()
        .to_owned()
}
pub(super) static DEVICE: LazyLock<Value> = LazyLock::new(|| {
    let chip = command("/usr/sbin/sysctl", &["-n", "machdep.cpu.brand_string"]);
    let gpu = command(
        "/usr/sbin/ioreg",
        &["-r", "-c", "AGXAccelerator", "-d", "1"],
    );
    let cores = gpu.lines().find_map(|line| {
        line.split_once("\"gpu-core-count\" = ")
            .and_then(|(_, v)| v.trim().parse::<u32>().ok())
    });
    let os = command("/usr/bin/sw_vers", &["-productVersion"]);
    json!({"chip":if chip.is_empty(){env::consts::ARCH}else{&chip},"gpu_cores":cores,"ram_bytes":settings::physical_bytes(),
        "arch":if cfg!(target_arch="aarch64"){"arm64"}else{env::consts::ARCH},"os":if os.is_empty(){env::consts::OS.to_owned()}else{format!("macOS {os}")}})
});
fn budget(p: &Value) -> u64 {
    p["total_mib"]
        .as_u64()
        .filter(|n| *n > 0)
        .map(|n| n << 20)
        .unwrap_or(settings::physical_bytes() / 4 * 3)
}
pub(crate) fn overview(db: &Store, url: &str, job: Value) -> Reply {
    if settings::local_endpoint(db)? != url {
        return ok(json!({"local":false}));
    }
    let package = contract::Package::load()?;
    let (p, _) = settings::desired(db)?;
    let ready = db.get("setup_last_ready", Value::Null)?;
    let native = cfg!(all(target_os = "macos", target_arch = "aarch64"))
        && settings::physical_bytes() >= 16 << 30;
    let mut weight = package.entry;
    weight["compatible"] = json!(true);
    weight["name"] = json!(NAME);
    let pressure = command(
        "/usr/sbin/sysctl",
        &["-n", "kern.memorystatus_vm_pressure_level"],
    );
    let pressure = match pressure.as_str() {
        "1" => "Normal",
        "2" => "Warning",
        "4" => "Critical",
        _ => "Unavailable",
    };
    let updates = json!({"engine_tag":TAG,"serial":1,"reader":weight["reader"],"hub":"flyinweb/evoninfer-weights","mirror":"memorylake-ai/evoninfer-weights","weights":[weight]});
    let mut data = json!({"endpoint":url,"local":true,"model":MODEL,"native":native,"paged":true,"paged_metal":native,"paged_variants":[VARIANT],
        "engine_provider":"evonmaxinfer","recommended":VARIANT,"recommended_release":RELEASE,"draft_recommended":false,
        "reason":"MemoryLake-Agent-IQ1 uses one conversation slot and reads weights from SSD.",
        "host":&*DEVICE,"pressure":pressure,"weight_updates":updates,"transfer_connections":1,"reports":reports::history(db)?,"job":job,"runtime_dependencies":false});
    let extra = json!({"library_state":snapshot(db.get(KEY,empty())?),"budget_bytes":budget(&p),"budget_mib":p["total_mib"],
        "variants":[{"name":VARIANT,"reader":"EvonMaxInfer Metal","weight_bytes":package.files.iter().map(|f|f.1).sum::<u64>()}],
        "workloads":{"agent":[32768,1],"repo":[32768,1],"edit":[32768,1]},"last_ready":ready,"saved_choice":ready["choice"],"library_hint":ready["choice"]["library"]});
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    ok(data)
}
fn free_space(root: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(root.as_os_str().as_bytes()).ok()?;
    let mut info = std::mem::MaybeUninit::uninit();
    // statvfs writes the entire structure on success. name owns its terminator.
    let stat = unsafe {
        if libc::statvfs(name.as_ptr(), info.as_mut_ptr()) != 0 {
            return None;
        }
        info.assume_init()
    };
    u64::try_from(u128::from(stat.f_bavail) * u128::from(stat.f_frsize)).ok()
}
pub(crate) fn review(db: &Store, root: &Path, request: &Value) -> Result<Value, Fault> {
    review_package(db, root, request, contract::Package::load()?)
}
pub(super) fn review_package(
    db: &Store,
    root: &Path,
    request: &Value,
    package: contract::Package,
) -> Result<Value, Fault> {
    let (p, rev) = settings::desired(db)?;
    let mut c = json!({"variant":VARIANT,"weight_release":RELEASE,"intent":"serve","context":32768,"slots":1,"workload":"agent","draft":false,
        "total_mib":p["total_mib"],"kernel":"auto","agent_profile":"default","library":"","source_folder":"","download_workers":4});
    for (k, v) in request
        .as_object()
        .ok_or_else(|| bad("Missing profile options"))?
    {
        if c.get(k).is_none() {
            return Err(bad("Unknown profile option"));
        }
        c[k] = v.clone()
    }
    if c["variant"] != VARIANT
        || c["weight_release"] != RELEASE
        || c["draft"] != false
        || c["kernel"] != "auto"
        || c["agent_profile"] != "default"
        || !matches!(c["intent"].as_str(), Some("serve" | "download" | "verify"))
        || !c["context"]
            .as_u64()
            .is_some_and(|v| (128..=65536).contains(&v))
        || c["slots"] != 1
        || !c["total_mib"].as_u64().is_some_and(|v| v <= 1048576)
        || !c["download_workers"]
            .as_u64()
            .is_some_and(|v| (1..=8).contains(&v))
    {
        return Err(bad(
            "Review the IQ1 profile, use Automatic without a draft and one conversation slot.",
        ));
    }
    for field in ["library", "source_folder"] {
        c[field]
            .as_str()
            .filter(|s| s.is_empty() || (Path::new(s).is_absolute() && !s.contains('\0')))
            .ok_or_else(|| bad("Choose an absolute folder"))?;
    }
    let scenes:Vec<_>=[("agent","Everyday work","Chat, research and charts","Compare two products and draw a chart."),
        ("repo","Read a codebase","Trace a problem through a project","Find the failing check and explain why it failed."),
        ("edit","Iterative coding","Edit and verify a change","Fix the failing test and verify the result.")]
        .into_iter().map(|(key,title,task,example)|json!({"title":title,"task":task,"example":example,"description":"One conversation with a persistent Work cache.",
        "recipe":{"workload":key,"context":32768,"kernel":"auto","draft":false,"slots":1,"agent_profile":"default"}})).collect();
    let use_case = scenes
        .iter()
        .find(|s| s["recipe"]["workload"] == c["workload"])
        .ok_or_else(|| bad("Choose a supported workload"))?["title"]
        .clone();
    let library = c["library"].as_str().unwrap();
    let dir = if library.is_empty() {
        root.join("models")
    } else {
        PathBuf::from(library).join("evoninfer-models")
    }
    .join("evon-weights")
    .join(RELEASE);
    let supported = library.is_empty() && c["source_folder"] == "";
    let staging = download::stage(root, &package);
    let mut download = 0;
    let mut files = vec![];
    for (name, n, hash) in &package.files {
        let present = dir
            .join(name)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == *n);
        let partial = if !present && supported {
            download::partial(&staging.join(name), *n)
        } else {
            0
        };
        if !present {
            download += *n - partial;
        }
        files.push(json!({"path":name,"size":n,"digest":format!("sha256:{hash}"),"partial":partial,"present":present}));
    }
    let endpoint = format!("http://127.0.0.1:{}/v1", p["port"]);
    let mut identity = json!([TAG, c, rev, p, package.entry["revision"]]);
    identity.sort_all_objects();
    let token = state::hex(&Sha256::digest(identity.to_string().as_bytes()));
    let budget = budget(&c);
    let mut blocks = vec![];
    let available = free_space(root);
    let enough = available.is_some_and(|n| n >= download + (256 << 20));
    let incomplete = dir.symlink_metadata().is_ok() && files.iter().any(|f| f["present"] != true);
    let storage = supported && enough && !incomplete && c["intent"] != "verify";
    if !supported {
        blocks.push("Use the default model library for downloads in this development build.")
    } else if incomplete {
        blocks.push("Existing IQ1 files are incomplete. They will not be overwritten.");
    } else if !enough {
        blocks.push("Check available storage before downloading the model.")
    } else if download > 0 || files.iter().any(|v| v["present"] != true) {
        blocks.push("Prepare both IQ1 files before starting this profile.")
    } else if c["intent"] != "serve" {
        blocks.push("Use Prepare and start with installed IQ1 files.")
    }
    if budget < 12 << 30 || settings::physical_bytes().saturating_sub(budget) < 4 << 30 {
        blocks.push("Allow 12 GiB for IQ1 and leave 4 GiB for macOS.")
    }
    let snapshot = json!({"name":NAME,"mode":"full","repository":"flyinweb/evoninfer-weights","revision":package.entry["revision"],"directory":dir,"files":files,"free_bytes":available});
    let mut plan = json!({"choice":c,"endpoint":endpoint,"profile_token":token,"token":token,"confirmation":"Start reviewed IQ1","settings_revision":rev,"experimental":true,"scenarios":scenes,"use_case":use_case,
        "budget":budget,"weights":package.files.iter().map(|f|f.1).sum::<u64>(),"download":download,"disk_needed":download,
        "snapshots":[snapshot],"admission_blocks":blocks,"block_reasons":vec![3;blocks.len()],"blocks":blocks,"notes":[]});
    // An expected first download still prevents startup. Keep this distinct
    // from a damaged installation, storage error or insufficient RAM.
    let needs_weights = storage && download > 0 && blocks.len() == 1 && c["intent"] == "serve";
    let flags = json!({"needs_weights":needs_weights,"transfer_connections":1,"engine_provider":"evonmaxinfer","kernel":"EvonMaxInfer Metal","paged":true,"download_available":storage && download>0,
        "storage_ready":storage,"prefix_disk_bytes":p["disk_mib"].as_u64().unwrap()<<20,"peak":12u64<<30,"headroom":budget.saturating_sub(12<<30)});
    plan.as_object_mut()
        .unwrap()
        .extend(flags.as_object().unwrap().clone());
    Ok(plan)
}

fn edit(db: &mut Store, root: &Path, b: &Value) -> Result<Value, Fault> {
    let action = b["action"]
        .as_str()
        .ok_or_else(|| bad("Missing profile action"))?;
    // Review and compare revisions in the same SQLite snapshot as the write.
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)
        .map_err(anyhow::Error::from)?;
    let plan = if matches!(action, "save" | "prepare") {
        let plan = review(db, root, &b["choice"])?;
        if b["token"] != plan["profile_token"] || plan["choice"]["intent"] == "verify" {
            return Err(conflict("Review the profile again before saving."));
        }
        if action == "prepare"
            && (plan["storage_ready"] != true
                || b["approved"]
                    .as_u64()
                    .is_none_or(|v| v < plan["download"].as_u64().unwrap()))
        {
            return Err(conflict(
                "Review the download size and model library first.",
            ));
        }
        Some(plan)
    } else {
        None
    };
    let mut lib = db.get(KEY, empty())?;
    if matches!(action, "pause" | "cancel" | "resume" | "dismiss") {
        command_job(&mut lib, b, action)?;
        db.set(KEY, &lib)?;
        tx.commit().map_err(anyhow::Error::from)?;
        return Ok(json!({"saved":null,"library":snapshot(lib)}));
    }
    if !b["id"].is_null() && !b["id"].is_string() {
        return Err(bad("Invalid profile ID"));
    }
    let items = lib["items"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid profile library"))?;
    let mut id = b["id"].as_str().map(str::to_owned);
    let index = items.iter().position(|i| i["id"] == b["id"]);
    if id.is_some() && index.is_none_or(|i| items[i]["revision"] != b["revision"]) {
        return Err(conflict("Profile changed. Reopen it first."));
    }
    let mut clear = false;
    if let Some(plan) = plan {
        let name = b["name"]
            .as_str()
            .map(str::trim)
            .filter(|s| {
                !s.is_empty() && s.chars().count() <= 64 && !s.chars().any(char::is_control)
            })
            .ok_or_else(|| bad("Choose a profile name of 1 to 64 characters"))?;
        if items.iter().any(|i| {
            i["id"] != b["id"]
                && i["name"]
                    .as_str()
                    .is_some_and(|v| v.to_lowercase() == name.to_lowercase())
        }) {
            return Err(bad("Choose a different profile name."));
        }
        if index.is_none() && items.len() >= 64 {
            return Err(bad("Remove an unused profile before adding another."));
        }
        let key = id.get_or_insert_with(|| state::hex(&rand::random::<[u8; 16]>()));
        let i = index.unwrap_or_else(|| {
            items.push(json!({"id":key,"revision":0}));
            items.len() - 1
        });
        let item = &mut items[i];
        let mut choice = plan["choice"].clone();
        choice["intent"] = json!("serve");
        if item["choice"] != choice {
            let changed = [
                "variant",
                "weight_release",
                "draft",
                "library",
                "source_folder",
            ]
            .iter()
            .any(|k| item["choice"][*k] != choice[*k]);
            let obj = item.as_object_mut().unwrap();
            obj.remove("verified");
            clear = true;
            if changed {
                obj.remove("download");
                obj.remove("prepared");
            }
        }
        item["choice"] = choice;
        item["model"] = json!(MODEL);
        item["name"] = json!(name);
        item["budget"] = plan["budget"].clone();
        item["use_case"] = plan["use_case"].clone();
        item["revision"] = json!(item["revision"]
            .as_u64()
            .and_then(|n| n.checked_add(1))
            .ok_or_else(|| bad("Invalid revision"))?);
        if action == "prepare" {
            queue(&mut lib, key, &plan)?;
        }
    } else {
        let i = index.ok_or_else(|| bad("Choose a saved profile"))?;
        match action {
            "delete" => {
                items.remove(i);
                clear = true
            }
            "default" if items[i]["verified"].is_object() => {
                lib["default"] = if lib["default"] == b["id"] {
                    Value::Null
                } else {
                    b["id"].clone()
                }
            }
            _ => return Err(bad("This action requires a verified profile.")),
        }
        id = None;
    }
    if clear && b["id"].is_string() {
        if lib["default"] == b["id"] {
            lib["default"] = Value::Null;
        }
        // Never resurrect an edited or deleted profile through quick start.
        tx.execute("DELETE FROM settings WHERE key='setup_last_ready' AND json_extract(value, '$.profile_id')=?",[b["id"].as_str().unwrap()]).map_err(anyhow::Error::from)?;
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES(?,?)",
        rusqlite::params![KEY, lib.to_string()],
    )
    .map_err(anyhow::Error::from)?;
    tx.commit().map_err(anyhow::Error::from)?;
    Ok(json!({"saved":id,"library":snapshot(lib)}))
}

pub fn handle(
    db: &mut Store,
    root: &Path,
    url: &str,
    method: &Method,
    route: &str,
    body: &Value,
) -> Reply {
    if settings::local_endpoint(db)? != url {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Select the local engine first",
        ));
    }
    match (method.as_str(), route) {
        ("GET", "/api/setup/profiles") => {
            let lib = db.get(KEY, empty())?;
            wake(root, &lib)?;
            ok(snapshot(lib))
        }
        ("POST", "/api/setup/profiles") => {
            let r = edit(db, root, body)?;
            wake(root, &r["library"])?;
            ok(r)
        }
        _ => Err(Fault(StatusCode::NOT_FOUND, "Unknown setup operation")),
    }
}

fn command_job(lib: &mut Value, body: &Value, action: &str) -> Result<(), Fault> {
    let jobs = lib["downloads"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid transfers"))?;
    let i = jobs
        .iter()
        .position(|j| j["id"] == body["id"] && j["rust_iq1"] == true)
        .ok_or_else(|| conflict("Refresh Downloads."))?;
    let job = &mut jobs[i];
    let (next, detail) = match (action, job["state"].as_str().unwrap_or_default()) {
        ("pause", "running") => ("pausing", "Pausing download"),
        ("pause", "queued") => ("paused", "Download paused"),
        ("cancel", "running") => ("cancelling", "Stopping download"),
        ("cancel", "queued" | "paused") => ("cancelled", "Download cancelled"),
        ("resume", "paused" | "failed") => ("queued", "Waiting to resume"),
        ("dismiss", "ready" | "failed" | "cancelled") => {
            jobs.remove(i);
            return Ok(());
        }
        _ => return Err(conflict("Download changed. Refresh Downloads.")),
    };
    job["state"] = json!(next);
    job["detail"] = json!(detail);
    Ok(())
}

fn queue(lib: &mut Value, id: &str, plan: &Value) -> Result<(), Fault> {
    let jobs = lib["downloads"]
        .as_array_mut()
        .ok_or_else(|| bad("Invalid transfers"))?;
    let revision = &plan["snapshots"][0]["revision"];
    let job_id = if let Some(j) = jobs.iter().find(|j| {
        j["rust_iq1"] == true
            && j["revision"] == *revision
            && matches!(j["state"].as_str(), Some("running" | "queued"))
    }) {
        j["id"].clone()
    } else {
        if jobs.len() >= 64 {
            return Err(bad("Dismiss a finished download first."));
        }
        let key = state::hex(&rand::random::<[u8; 16]>());
        jobs.push(
            json!({"id":key,"rust_iq1":true,"revision":revision,"state":"queued","name":NAME,
            "approved":plan["download"],"workers":1,"detail":"Waiting to prepare IQ1 files"}),
        );
        json!(key)
    };
    let item = lib["items"]
        .as_array_mut()
        .and_then(|a| a.iter_mut().find(|p| p["id"] == id))
        .ok_or_else(|| bad("Missing profile"))?;
    item["download"] = job_id;
    item["prepared"] = json!(false);
    Ok(())
}

// The file lease elects one owner across app windows. A lost owner leaves
// reusable private staging bytes and requires an explicit resume.
struct Lease(std::fs::File);
impl Drop for Lease {
    fn drop(&mut self) {
        // A concurrently spawning child may briefly share this descriptor.
        // Release ownership here instead of waiting for its last close.
        let _ = self.0.unlock();
    }
}
fn lease(root: &Path) -> Result<Option<Lease>> {
    let lock = download::private_file(&root.join(".iq1-transfer.lock"))?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(Lease(lock))),
        Err(std::fs::TryLockError::WouldBlock) => Ok(None),
        Err(e) => Err(e.into()),
    }
}
fn transact<T>(root: &Path, f: impl FnOnce(&mut Value) -> Result<T>) -> Result<T> {
    let db = Store::open(root)?;
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)?;
    let mut lib = db.get(KEY, empty())?;
    let result = f(&mut lib)?;
    db.set(KEY, &lib)?;
    tx.commit()?;
    Ok(result)
}
fn claim(root: &Path) -> Result<Option<Value>> {
    transact(root, |lib| {
        let jobs = lib["downloads"]
            .as_array_mut()
            .context("Invalid transfers")?;
        let mut next = None;
        for j in jobs.iter_mut().filter(|j| j["rust_iq1"] == true) {
            match j["state"].as_str() {
                Some("running" | "pausing") => {
                    j["state"] = json!("paused");
                    j["detail"] = json!("Interrupted. Resume from the last saved byte.");
                }
                Some("cancelling") => {
                    j["state"] = json!("cancelled");
                    j["detail"] = json!("Download cancelled")
                }
                Some("queued") if next.is_none() => {
                    j["state"] = json!("running");
                    j["detail"] = json!("Preparing IQ1 files");
                    next = Some(j.clone());
                }
                _ => (),
            }
        }
        Ok(next)
    })
}
fn tick(root: &Path, id: &Value, meter: &download::Meter, result: Option<bool>) -> Result<bool> {
    transact(root, |lib| {
        let job = lib["downloads"]
            .as_array_mut()
            .and_then(|jobs| jobs.iter_mut().find(|j| j["id"] == *id))
            .context("Missing transfer")?;
        job["transfer"] = meter.lock().unwrap().clone();
        job["transfer"]["sampled_at"] = json!(state::now() / 1000);
        let (state,detail)=match (job["state"].as_str(),result){
            (Some("pausing"),_)=>("paused","Download paused. Progress saved."),
            (Some("cancelling"),_)=>("cancelled","Download cancelled"),
            (Some("running"),Some(true))=>("ready","Both IQ1 files verified. Start the profile when ready."),
            (Some("running"),Some(false))=>("failed","Could not prepare IQ1. Check the connection, storage and installed files, then retry."),
            (Some("running"),None)=>return Ok(true),
            _=>return Ok(false)
        };
        job["state"] = json!(state);
        job["detail"] = json!(detail);
        if state == "ready" {
            job["finished"] = json!(crate::state::now() / 1000);
            for item in lib["items"]
                .as_array_mut()
                .context("Missing profiles")?
                .iter_mut()
                .filter(|p| p["download"] == *id)
            {
                item["prepared"] = json!(true)
            }
        }
        Ok(false)
    })
}
async fn drain(root: PathBuf, _lease: Lease) -> Result<()> {
    loop {
        let path = root.clone();
        let Some(job) = tokio::task::spawn_blocking(move || claim(&path)).await?? else {
            return Ok(());
        };
        let p = contract::Package::load()?;
        let meter = download::meter(&p);
        let id = &job["id"];
        let transfer = async {
            ensure!(job["revision"] == p.entry["revision"], "Catalog changed");
            download::prepare(
                &root,
                p,
                job["approved"].as_u64().context("Missing approval")?,
                meter.clone(),
            )
            .await
        };
        tokio::pin!(transfer);
        let mut interval = tokio::time::interval(Duration::from_millis(400));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            let done = tokio::select! {
                result=&mut transfer=>Some(result.is_ok()),
                _=interval.tick()=>None,
            };
            let (path, id, progress) = (root.clone(), id.clone(), meter.clone());
            if !tokio::task::spawn_blocking(move || tick(&path, &id, &progress, done)).await?? {
                break;
            }
        }
    }
}
fn wake(root: &Path, lib: &Value) -> Result<()> {
    if lib["downloads"].as_array().is_some_and(|a| {
        a.iter().any(|j| {
            j["rust_iq1"] == true
                && matches!(
                    j["state"].as_str(),
                    Some("queued" | "running" | "pausing" | "cancelling")
                )
        })
    }) {
        if let Some(guard) = lease(root)? {
            let path = root.to_owned();
            tokio::spawn(async move {
                if drain(path, guard).await.is_err() {
                    eprintln!("IQ1 transfer interrupted. Reopen Profiles to resume.")
                }
            });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_recovers_progress_and_deduplicates_jobs_across_profiles() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let mut db = Store::open(root).unwrap();
        let plan = review(&db, root, &json!({})).unwrap();
        let mut lib = empty();
        lib["items"] = json!([{"id":"a"},{"id":"b"}]);
        queue(&mut lib, "a", &plan).unwrap();
        queue(&mut lib, "b", &plan).unwrap();
        assert_eq!(lib["downloads"].as_array().unwrap().len(), 1);
        db.set(KEY, &lib).unwrap();
        let guard = lease(root).unwrap().unwrap();
        assert!(lease(root).unwrap().is_none());
        let id = claim(root).unwrap().unwrap()["id"].clone();
        let meter = download::meter(&contract::Package::load().unwrap());
        meter.lock().unwrap()["files"][0]["done"] = json!(42);
        assert!(tick(root, &id, &meter, None).unwrap());
        let shared = guard.0.try_clone().unwrap();
        drop(guard);
        let _guard = lease(root).unwrap().unwrap();
        drop(shared);
        assert!(lease(root).unwrap().is_none());
        assert!(claim(root).unwrap().is_none());
        let lib = db.get(KEY, empty()).unwrap();
        assert_eq!(lib["downloads"][0]["state"], "paused");
        assert_eq!(lib["downloads"][0]["transfer"]["files"][0]["done"], 42);
        let command = |db: &mut Store, action: &str| {
            edit(db, root, &json!({"id":id,"action":action})).unwrap()
        };
        command(&mut db, "resume");
        assert_eq!(claim(root).unwrap().unwrap()["id"], id);
        command(&mut db, "pause");
        assert!(!tick(root, &id, &meter, None).unwrap());
        command(&mut db, "resume");
        claim(root).unwrap().unwrap();
        transact(root, |lib| {
            lib["items"][1]["download"] = Value::Null;
            Ok(())
        })
        .unwrap();
        assert!(!tick(root, &id, &meter, Some(true)).unwrap());
        let lib = db.get(KEY, empty()).unwrap();
        assert_eq!(lib["items"][0]["prepared"], true);
        assert!(lib["items"][0]["verified"].is_null());
        assert_eq!(lib["items"][1]["prepared"], false);
        assert_eq!(lib["downloads"][0]["state"], "ready");
    }
}
