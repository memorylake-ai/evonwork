//! Inspect an IQ1 configuration locally. Do not open a worker or read weight contents.
use super::*;
use std::path::Path;

pub(crate) fn run(db: &Store, root: &Path, proposed: Option<Value>) -> Reply {
    if proposed.as_ref().is_some_and(|v| !v.is_object()) {
        return Err(bad("Choose a setup configuration"));
    }
    let mut report = json!({"schema":"evoninfer.selfcheck.v1","mode":"preflight","created":state::now(),
        "id":token::<16>(),"model":MODEL,"hardware":&*profiles::DEVICE,"status":"partial"});
    let mut rows = Vec::new();
    match inspect(db, root, proposed, &mut report, &mut rows) {
        Ok(()) => (),
        Err(Fault(StatusCode::BAD_REQUEST, message)) => {
            rows.push(json!({"name":"Setup configuration","status":"fail","message":message}));
        }
        Err(e) => return Err(e),
    }
    for severity in ["fail", "warning"] {
        if rows.iter().any(|c| c["status"] == severity) {
            report["status"] = json!(severity);
            break;
        }
    }
    for name in ["Streaming answer", "Agent tools"] {
        rows.push(json!({"name":name,"status":"skipped","message":"Run a live check after starting the engine."}));
    }
    report["checks"] = Value::Array(rows);
    super::append(db, &report)?;
    ok(report)
}

fn inspect(
    db: &Store,
    root: &Path,
    proposed: Option<Value>,
    report: &mut Value,
    rows: &mut Vec<Value>,
) -> Result<(), Fault> {
    let (mut limits, _) = settings::desired(db)?;
    let mut request = match proposed {
        Some(choice) => choice,
        None => {
            let ready = db.get("setup_last_ready", Value::Null)?;
            if ready["choice"].is_object() {
                let mut choice = ready["choice"].clone();
                // Keep the last package, but the owner may have edited limits since startup.
                for key in ["context", "slots", "total_mib"] {
                    choice[key] = limits[key].clone();
                }
                choice
            } else {
                json!({})
            }
        }
    };
    request["intent"] = json!("serve");
    for key in ["library", "source_folder"] {
        if request.get(key).is_some_and(|v| v != "") {
            return Err(bad("Select the default model library before checking IQ1."));
        }
    }
    let review = profiles::review(db, root, &request)?;
    let choice = &review["choice"];
    settings::apply_choice(&mut limits, choice);
    // Export only validated settings and public catalog facts, never the raw review or request.
    let mut selection = json!({"use_case":review["use_case"],"max_tokens":limits["max_tokens"]});
    for key in [
        "variant",
        "weight_release",
        "kernel",
        "context",
        "slots",
        "draft",
        "agent_profile",
    ] {
        selection[key] = choice[key].clone();
    }
    report["selection"] = selection;
    report["resources"] = json!({"budget_bytes":review["budget"],"weight_bytes":review["weights"],
        "download_bytes":review["download"],"additional_disk_bytes":review["disk_needed"]});
    let snapshot = &review["snapshots"][0];
    report["snapshots"] = json!([{"name":snapshot["name"],"revision":snapshot["revision"]}]);
    let (status, message) = if !cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        ("fail", "Local IQ1 requires Apple silicon.")
    } else if let Err(error) = plan(root, choice, limits, settings::physical_bytes()) {
        ("fail", error.1)
    } else {
        (
            "pass",
            "The configured limits allow 12 GiB for IQ1 and at least 4 GiB for macOS.",
        )
    };
    rows.push(json!({"name":"Engine limits","status":status,"message":message}));
    let (status, message) = if review["storage_ready"] != true {
        (
            "fail",
            review["blocks"][0]
                .as_str()
                .unwrap_or("Check disk space and the model library."),
        )
    } else if snapshot["files"]
        .as_array()
        .is_some_and(|files| files.len() == 2 && files.iter().all(|v| v["present"] == true))
    {
        (
            "pass",
            "Both file sizes match. Startup still needs to verify their contents.",
        )
    } else {
        (
            "warning",
            "Prepare both IQ1 files in Model setup before starting the engine.",
        )
    };
    rows.push(json!({"name":"Weight files and disk space","status":status,"message":message}));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_weights_follow_current_limits_without_overwriting_quick_start() {
        let temp = tempfile::tempdir().unwrap();
        let root = &temp.path().canonicalize().unwrap();
        let db = Store::open(root).unwrap();
        let saved = json!({"settings_revision":1,"choice":{"workload":"repo","context":32768,"total_mib":12288}});
        db.set("setup_last_ready", &saved).unwrap();
        db.set(
            "engine_preferences",
            &json!({"revision":2,"profile":{"context":8192,"metal_limit_mib":8192}}),
        )
        .unwrap();
        drop(run(&db, root, None).unwrap());
        let rows = super::super::history(&db).unwrap();
        assert_eq!(rows[0]["selection"]["context"], 8192);
        assert_eq!(rows[0]["selection"]["use_case"], "Read a codebase");
        assert_eq!(rows[0]["checks"][0]["status"], "fail");
        assert_eq!(db.get("setup_last_ready", Value::Null).unwrap(), saved);
    }
}
