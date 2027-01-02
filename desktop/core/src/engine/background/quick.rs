//! Quick Start for an already reviewed login profile. Registration alone
//! cannot establish that the signed reader finished verification and warmup.
use super::*;

pub(in crate::engine) enum Action {
    Start,
    Restart(Value),
    Retry(Value),
}

pub(in crate::engine) async fn start(
    h: &Arc<Host>,
    job: Arc<Job>,
    endpoint: Endpoint,
    ready: Value,
    revision: u64,
    action: Action,
) -> Reply {
    let host = h.clone();
    let runtime = tokio::runtime::Handle::current();
    h.db(move |db| {
        if !available(&host, &db, &endpoint) {
            return Err(Fault(
                StatusCode::FORBIDDEN,
                "Select the local owner connection first",
            ));
        }
        let check = |db: &Store| {
            ensure!(
                !host.engine.interrupted()
                    && available(&host, db, &endpoint)
                    && db.get("background_enabled", Value::Null)? == true
                    && db.get("setup_last_ready", Value::Null)? == ready
                    && settings::desired(db).is_ok_and(|(_, rev)| rev == revision)
                    && reviewed(db, &ready).unwrap_or(false),
                startup::CHANGED
            );
            Ok(())
        };
        let ram = settings::physical_bytes();
        let mut context = None;
        let result = runtime.block_on(async {
            let lock = job.lock(false).await?;
            if let Action::Restart(id) = &action {
                check(&db)?;
                let (_, profile, selection) = job.selected(&db, ram)?;
                let current = |db: &Store| {
                    check(db)?;
                    ensure!(
                        stop::matches_runtime(&host, db, &endpoint, id)
                            && restart_reviewed(db, &ready)
                            && job.selected(db, ram)?.2 == selection,
                        startup::CHANGED
                    );
                    Ok(())
                };
                stop::replace(&job, &host, &db, &endpoint, id, &current).await?;
                current(&db)?;
                context = Some(profile["context"].clone());
            }
            if let Action::Retry(id) = &action {
                let failed = host.engine.job();
                let previous = &failed["switch_runtime"];
                ensure!(
                    failed["state"] == "failed"
                        && failed["retry_previous"] == true
                        && failed["id"] == *id,
                    startup::CHANGED
                );
                let retry = |db: &Store| {
                    check(db)?;
                    ensure!(
                        stop::matches_runtime(&host, db, &endpoint, previous)
                            && db.get("background_drained", Value::Null)? == *previous
                            && restart_reviewed(db, &ready)
                            && db.get("model_profiles_v1", Value::Null)?["items"]
                                .as_array()
                                .is_some_and(|items| items.iter().any(|item| {
                                    item["id"] == ready["profile_id"]
                                        && item["choice"] == ready["choice"]
                                        && item["verified"]["fingerprint"]
                                            == ready["launch_fingerprint"]
                                }))
                            && db.get("background_selection", Value::Null)?
                                == job.selected(db, ram)?.2,
                        startup::CHANGED
                    );
                    Ok(())
                };
                job.checked_locked("retry", ram, &db, None, retry).await?;
            } else {
                job.checked_locked("quick", ram, &db, None, &check).await?;
            }
            drop(lock);
            host.engine.stage("Waiting for background server");
            // The login process can acquire service.lock only after the
            // registration transaction finishes. Keep it free while waiting.
            let wait = job.wait(&host, &db, ram, &check);
            let result = tokio::time::timeout(Duration::from_secs(300), wait)
                .await
                .context("Background startup timed out")?;
            if result.is_err() && !host.engine.interrupted() {
                // The socket may disappear before Disable commits. Confirm
                // removal under the same lock before reporting cancellation.
                let _lock = job.lock(true).await?;
                let status = job.status().await?;
                if db.get("background_enabled", Value::Null)? == false {
                    if !status.loaded && !status.installed {
                        return Ok(None);
                    }
                } else if status.finished {
                    // Missing sockets alone are ambiguous. Offer retry only
                    // for a confirmed exit of the reviewed selection.
                    check(&db)?;
                    ensure!(
                        db.get("background_selection", Value::Null)? == job.selected(&db, ram)?.2,
                        startup::CHANGED
                    );
                    anyhow::bail!(startup::BACKGROUND_EXIT);
                }
            }
            result.map(Some)
        });
        host.engine.login_wait.lock().unwrap().take();
        let Some(id) = result.map_err(control_error)? else {
            if !matches!(action, Action::Start) {
                return Err(conflict(startup::CHANGED));
            }
            return ok(json!({"cancelled":true}));
        };
        *host.engine.setup.lock().unwrap() = None;
        let mut receipt = json!({"background":true,"runtime_id":id,"online":true});
        if let Some(context) = context {
            receipt["context"] = context;
        }
        ok(receipt)
    })
    .await
}

impl Job {
    pub(super) async fn wait(
        &self,
        h: &Host,
        db: &Store,
        ram: u64,
        check: impl Fn(&Store) -> Result<()>,
    ) -> Result<String> {
        let mut next_inspection = Instant::now() + Duration::from_secs(2);
        let mut bound = None;
        loop {
            ensure!(
                !h.engine.interrupted() && db.get("background_enabled", Value::Null)? == true,
                startup::CHANGED
            );
            let record = db.get("background_runtime", Value::Null)?;
            if !record.is_null() {
                let pid = u32::try_from(record["pid"].as_u64().context("Missing login PID")?)?;
                let runtime = record["runtime"].as_str().context("Missing runtime")?;
                if let Some(previous) = &bound {
                    ensure!(*previous == record, startup::CHANGED);
                } else {
                    check(db)?;
                    ensure!(self.status().await?.pid == Some(pid), startup::CHANGED);
                    bound = Some(record.clone());
                }
                if stop::Permission::ready(db, pid, runtime).await? {
                    let _lock = self.lock(false).await?;
                    ensure!(self.status().await?.pid == Some(pid), startup::CHANGED);
                    check(db)?;
                    ensure!(
                        db.get("background_runtime", Value::Null)? == record
                            && db.get("background_selection", Value::Null)?
                                == self.selected(db, ram)?.2,
                        startup::CHANGED
                    );
                    return Ok(runtime.to_owned());
                }
                *h.engine.login_wait.lock().unwrap() = Some(runtime.to_owned());
            } else if bound.is_some() {
                anyhow::bail!(startup::CHANGED);
            } else if Instant::now() >= next_inspection {
                let live = self.status().await?;
                ensure!(live.loaded && !live.finished, startup::CHANGED);
                next_inspection = Instant::now() + Duration::from_secs(2);
            }
            tokio::time::sleep(Duration::from_millis(150)).await;
        }
    }
}
