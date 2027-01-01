//! A profile is durable independently of any download or running worker.
use super::{
    conflict,
    contract::{self, MODEL, RELEASE, TAG},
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
    if let Some(jobs) = lib["downloads"].as_array_mut() {
        for job in jobs.iter_mut().filter_map(Value::as_object_mut) {
            for key in ["choice", "binding", "endpoint"] {
                job.remove(key);
            }
        }
    }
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
static DEVICE: LazyLock<Value> = LazyLock::new(|| {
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
fn overview(db: &Store, url: &str) -> Reply {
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
        "host":&*DEVICE,"pressure":pressure,"weight_updates":updates,"reports":[],"job":null,"runtime_dependencies":false});
    let extra = json!({"library_state":snapshot(db.get(KEY,empty())?),"budget_bytes":budget(&p),"budget_mib":p["total_mib"],
        "variants":[{"name":VARIANT,"reader":"EvonMaxInfer Metal","weight_bytes":package.files.iter().map(|f|f.1).sum::<u64>()}],
        "workloads":{"agent":[32768,1],"repo":[32768,1],"edit":[32768,1]},"last_ready":ready,"saved_choice":ready["choice"],"library_hint":ready["choice"]["library"]});
    data.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    ok(data)
}
fn review(db: &Store, root: &Path, request: &Value) -> Result<Value, Fault> {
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
    let package = contract::Package::load()?;
    let library = c["library"].as_str().unwrap();
    let dir = if library.is_empty() {
        root.join("models")
    } else {
        PathBuf::from(library).join("evoninfer-models")
    }
    .join("evon-weights")
    .join(RELEASE);
    let mut download = 0;
    let mut files = vec![];
    for (name, n, hash) in &package.files {
        let present = dir
            .join(name)
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() == *n);
        if !present {
            download += *n
        }
        files.push(json!({"path":name,"size":n,"digest":format!("sha256:{hash}"),"partial":0,"present":present}));
    }
    let endpoint = format!("http://127.0.0.1:{}/v1", p["port"]);
    let mut identity = json!([TAG, c, rev, p, package.entry["revision"]]);
    identity.sort_all_objects();
    let token = state::hex(&Sha256::digest(identity.to_string().as_bytes()));
    let budget = budget(&c);
    let mut blocks = vec![];
    if download > 0 {
        blocks.push("Save the profile now. Both IQ1 weight files are required before startup.")
    } else {
        blocks.push("New profiles can be saved. Starting them requires file verification, unavailable in this development build.")
    }
    if budget < 12 << 30 || settings::physical_bytes().saturating_sub(budget) < 4 << 30 {
        blocks.push("Allow 12 GiB for IQ1 and leave 4 GiB for macOS.")
    }
    let snapshot = json!({"name":NAME,"mode":"full","repository":"flyinweb/evoninfer-weights","revision":package.entry["revision"],"directory":dir,"files":files});
    let mut plan = json!({"choice":c,"endpoint":endpoint,"profile_token":token,"experimental":true,"scenarios":scenes,"use_case":use_case,
        "budget":budget,"weights":package.files.iter().map(|f|f.1).sum::<u64>(),"download":download,"disk_needed":download,
        "snapshots":[snapshot],"admission_blocks":blocks,"block_reasons":vec![3;blocks.len()],"blocks":blocks,"notes":[]});
    let flags = json!({"engine_provider":"evonmaxinfer","kernel":"EvonMaxInfer Metal","paged":true,"download_available":false,
        "storage_ready":false,"prefix_disk_bytes":p["disk_mib"].as_u64().unwrap()<<20,"peak":12u64<<30,"headroom":budget.saturating_sub(12<<30)});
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
    let plan = if action == "save" {
        let plan = review(db, root, &b["choice"])?;
        if b["token"] != plan["profile_token"] || plan["choice"]["intent"] == "verify" {
            return Err(conflict("Review the profile again before saving."));
        }
        Some(plan)
    } else {
        None
    };
    let mut lib = db.get(KEY, empty())?;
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
        if method == Method::GET && route == "/api/setup" {
            return ok(json!({"local":false}));
        }
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Select the local engine first",
        ));
    }
    match (method.as_str(), route) {
        ("GET", "/api/setup") => overview(db, url),
        ("GET", "/api/setup/profiles") => ok(snapshot(db.get(KEY, empty())?)),
        ("POST", "/api/setup/profiles") => ok(edit(db, root, body)?),
        ("POST", "/api/setup/review") => ok(review(db, root, body)?),
        _ => Err(Fault(StatusCode::NOT_FOUND, "Unknown setup operation")),
    }
}
