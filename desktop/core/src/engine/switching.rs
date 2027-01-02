//! Switch a single owned worker. Keep only its listener and launch settings for recovery.
use super::*;

impl Manager {
    pub(crate) fn owned_id(&self) -> Option<String> {
        self.current
            .try_lock()
            .ok()?
            .as_ref()
            .map(|r| r.service.id.clone())
    }
}

pub(crate) fn identifies(ready: &Value, id: &str) -> bool {
    ready["result"]["runtime_id"] == id
        && ready["profile_id"].is_string()
        && ready["choice"]["library"] == ""
        && ready["choice"]["weight_release"] == RELEASE
        && ready["result"]["profile"]["engine_version"] == TAG
}

// A reviewed login job outlives its desktop. This is a hint for building
// the confirmation only. The switch itself must authenticate the live
// process and repeat the ownership checks under the service lock.
pub(super) fn background_id(h: &Host, db: &Store, e: &Endpoint) -> Option<String> {
    use std::os::unix::fs::FileTypeExt;
    h.engine.login.as_ref()?;
    let record = db.get("background_runtime", Value::Null).ok()?;
    let id = &record["runtime"];
    if !background::stop::matches_runtime(h, db, e, id)
        || !background::restart_reviewed(db, &db.get("setup_last_ready", Value::Null).ok()?)
        || !PathBuf::from(record["socket"].as_str()?)
            .symlink_metadata()
            .ok()?
            .file_type()
            .is_socket()
    {
        return None;
    }
    Some(id.as_str()?.to_owned())
}

pub(crate) fn launch_review(
    h: &Host,
    db: &Store,
    e: &Endpoint,
    choice: &Value,
    foreground: Option<String>,
) -> Result<(Value, Option<String>), Fault> {
    let owned = foreground.or_else(|| background_id(h, db, e));
    let mut plan = if let Some(job) = &h.engine.login {
        profiles::review_package(db, &h.root, choice, job.package.clone())?
    } else {
        profiles::review(db, &h.root, choice)?
    };
    bind_review(&mut plan, owned.as_deref());
    Ok((plan, owned))
}

pub(crate) fn bind_review(plan: &mut Value, owned: Option<&str>) {
    plan["listening"] = json!(owned.is_some());
    if let Some(id) = owned {
        plan["confirmation"] = json!(format!("Switch reviewed IQ1 from {id}"));
    }
}

pub(super) struct Recovery {
    listener: std::net::TcpListener,
    profile: Value,
}

impl Recovery {
    pub(super) async fn capture(
        h: &Host,
        current: &Running,
        ready: &Value,
        approved: &Value,
        port: u16,
    ) -> Result<Self, Fault> {
        let old = &current.service;
        if approved["switch_runtime"] != old.id
            || !identifies(ready, &old.id)
            || ready["result"]["profile"] != old.profile
            || approved["profile_id"] == ready["profile_id"]
            || approved["choice"]["library"] != ""
            || approved["choice"]["weight_release"] != RELEASE
            || old.profile["port"] != port
            || !old.worker.lock().await.available()
        {
            return Err(conflict(
                "The active profile or port changed. Review the switch again.",
            ));
        }
        let listener = current.listener.try_clone().map_err(anyhow::Error::from)?;
        h.engine.stage("Waiting for active requests to finish");
        let drained = tokio::select! {
            result=tokio::time::timeout(Duration::from_secs(300),old.gate.drain())=>result.is_ok(),
            _=h.engine.cancelled()=>false
        };
        if !drained {
            old.gate.resume();
            return Err(conflict("Switch stopped while waiting for active requests. The original profile is still running."));
        }
        Ok(Self {
            listener,
            profile: old.profile.clone(),
        })
    }

    pub(super) async fn restore(
        self,
        h: &Host,
        e: &Endpoint,
        prepared: &worker::Prepared,
        previous: &Value,
    ) -> Result<Running, Fault> {
        // A cancelled candidate still needs recovery. Quitting the app must not relaunch it.
        let (ready, _, revision) = snapshot(h, e)?;
        if h.engine
            .shutting_down
            .load(std::sync::atomic::Ordering::Acquire)
            || !same_endpoint(h, e)
            || ready != *previous
        {
            return Err(conflict("Configuration changed during recovery."));
        }
        let port = self
            .listener
            .local_addr()
            .map_err(anyhow::Error::from)?
            .port();
        let worker = prepared.launch(&h.client, &self.profile, None).await?;
        let service = Service::new(h, self.profile, worker, e.key.clone(), port);
        ensure_paused(&service)?;
        let running = match Running::start(self.listener, service.clone()) {
            Ok(running) => running,
            Err(error) => {
                service.worker.lock().await.close().await?;
                return Err(error.into());
            }
        };
        let mut result = service.receipt(e);
        result["profile_id"] = previous["profile_id"].clone();
        let commit = || -> Result<(), Fault> {
            if h.engine
                .shutting_down
                .load(std::sync::atomic::Ordering::Acquire)
            {
                return Err(conflict("Console closing"));
            }
            prepared.install.unchanged()?;
            publish(h, e, e.clone(), revision, previous, &result, None).map(|_| ())
        };
        if let Err(error) = commit() {
            running.close().await?;
            return Err(error);
        }
        service.gate.resume();
        Ok(running)
    }
}
