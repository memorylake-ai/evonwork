//! Quick Start for an already reviewed login profile. Registration alone
//! cannot establish that the signed reader finished verification and warmup.
use super::*;

pub(in crate::engine) async fn start(
    h: &Arc<Host>,
    job: Arc<Job>,
    endpoint: Endpoint,
    ready: Value,
    revision: u64,
    replace: Option<Value>,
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
            if let Some(id) = &replace {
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
                host.engine.stage("Stopping the current background engine");
                stop::retire(&job, &db, &endpoint, &current).await?;
                host.work.close().await;
                tokio::time::timeout(Duration::from_secs(7), async {
                    while db.get("background_drained", Value::Null)? != *id {
                        tokio::time::sleep(Duration::from_millis(30)).await;
                    }
                    Ok::<_, anyhow::Error>(())
                })
                .await
                .context("Reader cleanup unconfirmed")??;
                current(&db)?;
                context = Some(profile["context"].clone());
            }
            job.checked_locked("quick", ram, &db, None, &check).await?;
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
            if replace.is_some() {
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
    async fn wait(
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
