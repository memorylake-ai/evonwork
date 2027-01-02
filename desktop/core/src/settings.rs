use crate::*;
use rusqlite::{params, TransactionBehavior};

pub fn physical_bytes() -> u64 {
    let mut bytes = 0u64;
    #[cfg(target_os = "macos")]
    {
        let mut n = std::mem::size_of_val(&bytes);
        // macOS writes one uint64_t to the caller-provided buffer.
        unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&mut bytes as *mut u64).cast(),
                &mut n,
                std::ptr::null_mut(),
                0,
            );
        }
    }
    bytes
}
fn defaults(profile: &Value) -> Value {
    let bytes = physical_bytes();
    let mut budget = bytes / 4 * 3;
    for k in ["total_mib", "metal_limit_mib"] {
        if let Some(mib) = profile[k].as_u64().filter(|v| *v > 0) {
            let value = mib.saturating_mul(1 << 20);
            if k == "total_mib" {
                budget = value.min(bytes)
            } else {
                budget = budget.min(value)
            }
        }
    }
    let (ram, budget) = (bytes >> 30, budget >> 30);
    let context = if ram >= 96 && budget >= 72 {
        65536
    } else if ram >= 64 && budget >= 48 {
        32768
    } else {
        16384
    };
    json!({"port":18767,"context":context,"max_tokens":4096,"slots":1,"effort":"low","hot_mib":0,"disk_mib":12288,"prefix_first_tokens":2048,"metal_limit_mib":0,"total_mib":0,"idle_seconds":900})
}
fn validate(p: &Value) -> bool {
    let bounds = [
        ("port", 1, 65535),
        ("context", 128, 1048576),
        ("max_tokens", 1, 1048575),
        ("slots", 1, 8),
        ("hot_mib", 0, 65536),
        ("disk_mib", 1, 65536),
        ("metal_limit_mib", 0, 1048576),
        ("total_mib", 0, 1048576),
        ("idle_seconds", 0, 86400),
    ];
    p.as_object().is_some_and(|m| m.len() == bounds.len() + 2)
        && bounds
            .into_iter()
            .all(|(k, a, b)| p[k].as_u64().is_some_and(|v| (a..=b).contains(&v)))
        && p["max_tokens"].as_u64() < p["context"].as_u64()
        && matches!(p["effort"].as_str(), Some("off" | "low" | "high" | "xhigh"))
        && matches!(
            p["prefix_first_tokens"].as_u64(),
            Some(256 | 512 | 1024 | 2048)
        )
}
pub fn local_endpoint(db: &Store) -> Result<String> {
    let addr = db.get("local_endpoint", json!(upstream::LOCAL))?;
    let url = addr.as_str().context("Local endpoint required")?;
    ensure!(upstream::local(url), "Invalid local endpoint");
    Ok(url.to_owned())
}
pub(crate) fn apply_choice(p: &mut Value, choice: &Value) {
    for k in ["context", "slots", "total_mib"] {
        p[k] = choice[k].clone();
    }
    if let (Some(n), Some(m)) = (p["max_tokens"].as_u64(), p["context"].as_u64()) {
        p["max_tokens"] = json!(n.min(m.saturating_sub(1)))
    }
}
pub fn desired(db: &Store) -> Result<(Value, u64), Fault> {
    let data = db.get("engine_preferences", json!({"revision":0}))?;
    let mut p = defaults(&data["profile"]);
    if let Some(map) = data["profile"].as_object() {
        p.as_object_mut().unwrap().extend(map.clone())
    }
    let ready = db.get("setup_last_ready", Value::Null)?;
    if ready["settings_revision"] == data["revision"] && data["revision"].is_u64() {
        apply_choice(&mut p, &ready["choice"]);
    }
    if !validate(&p) {
        return Err(bad("Invalid engine settings"));
    }
    Ok((
        p,
        data["revision"]
            .as_u64()
            .ok_or_else(|| bad("Missing settings revision"))?,
    ))
}
pub fn read(db: &Store, endpoint: &str) -> Reply {
    let (p, revision) = desired(db)?;
    let addr = local_endpoint(db)?;
    let keys = if addr == endpoint { db.keys()? } else { vec![] };
    ok(
        json!({"profile":p,"revision":revision,"defaults":defaults(&Value::Null),"keys":keys,
        "mode":db.get("studio_mode",json!("bot"))?,"material":db.get("workspace_material",json!("system"))?,
        "workspace_guide_seen":db.get("workspace_guide_seen",json!(false))?,"tone":db.get("workspace_tone",json!("dark"))?,
        "key_managed":env::var_os("EVONINFER_API_KEY").is_some(),"local_endpoint":addr,
        "background":{"available":false,"enabled":db.get("background_enabled",json!(false))?,"loaded":false,"installed":false},
        "engine_lts":{"tag":engine::contract::TAG,"enabled":db.get("engine_lts_auto",json!(true))?,"state":db.get("engine_lts_check",json!("pending"))?,"candidate":db.get("engine_lts_staged",Value::Null)?}
        }),
    )
}
pub fn save(db: &mut Store, key: &str, v: Value) -> Reply {
    if key == "engine_preferences" && !validate(&v["profile"]) {
        return Err(bad("Invalid engine profile or disabled Work cache"));
    }
    let rev = v["revision"]
        .as_i64()
        .filter(|n| *n >= 0 && *n < i64::MAX)
        .ok_or_else(|| bad("Invalid settings revision"))?;
    let result = if key == "engine_preferences" {
        json!({"profile":v["profile"],"revision":rev+1})
    } else {
        json!({"session":v["session"],"revision":rev+1})
    };
    let tx =
        db.0.transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(anyhow::Error::from)?;
    let current:i64=tx.query_row("SELECT COALESCE((SELECT json_extract(value,'$.revision') FROM settings WHERE key=?),0)",[key],|r|r.get(0)).map_err(anyhow::Error::from)?;
    if current != rev {
        return Err(Fault(
            StatusCode::CONFLICT,
            "Changed in another window. Reload to continue.",
        ));
    }
    tx.execute(
        "INSERT OR REPLACE INTO settings VALUES(?,?)",
        params![key, result.to_string()],
    )
    .map_err(anyhow::Error::from)?;
    tx.commit().map_err(anyhow::Error::from)?;
    ok(result)
}
pub fn appearance(db: &Store, route: &str, value: Value) -> Reply {
    let (key, field) = match route {
        "/api/settings/tone"
            if matches!(value["tone"].as_str(), Some("light" | "dark" | "system")) =>
        {
            ("workspace_tone", "tone")
        }
        "/api/settings/mode" if matches!(value["mode"].as_str(), Some("bot" | "server")) => {
            ("studio_mode", "mode")
        }
        "/api/settings/material"
            if matches!(value["material"].as_str(), Some("system" | "solid")) =>
        {
            ("workspace_material", "material")
        }
        "/api/settings/workspace-guide" if value["seen"] == true => {
            ("workspace_guide_seen", "seen")
        }
        _ => return Err(bad("Invalid workspace setting")),
    };
    db.set(key, &value[field])?;
    ok(json!({(field):value[field]}))
}
