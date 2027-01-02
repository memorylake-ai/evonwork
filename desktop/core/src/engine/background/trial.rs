//! A pending setup has a private one-shot link to the reviewing desktop.
//! Never expose the gateway or persist a ready profile on registration alone.
use super::*;
use std::os::unix::fs::PermissionsExt;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    time::timeout,
};

pub(in crate::engine) const KEY: &str = "background_trial";
const HANDSHAKE: Duration = Duration::from_secs(15);

fn peer(stream: &UnixStream) -> Result<u32> {
    let peer = stream.peer_cred()?;
    ensure!(peer.uid() == unsafe { libc::getuid() }, startup::CHANGED);
    Ok(peer.pid().context("Missing peer")?.try_into()?)
}

// The login process must find the approving desktop before loading any
// weights. A stale registration after a crash cannot replay this setup.
pub(in crate::engine) async fn connect(binding: &service::Binding) -> Result<Option<UnixStream>> {
    let trial = &binding.trial;
    if trial.is_null() {
        return Ok(None);
    }
    let path = Path::new(trial["socket"].as_str().context("Missing socket")?);
    let dir = path.parent().context("Missing setup directory")?;
    ensure!(
        dir.parent() == Some(Path::new("/tmp"))
            && dir
                .file_name()
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.starts_with("evon-trial-"))
            && path.file_name().is_some_and(|s| s == "setup"),
        startup::CHANGED
    );
    timeout(HANDSHAKE, async {
        let mut stream = UnixStream::connect(path).await?;
        ensure!(trial["pid"] == peer(&stream)?, startup::CHANGED);
        stream.write_u8(binding.id.len().try_into()?).await?;
        stream.write_all(binding.id.as_bytes()).await?;
        ensure!(stream.read_u8().await? == 1, startup::CHANGED);
        Ok(Some(stream))
    })
    .await?
}

// Approval is silent until the login process sends its check result.
// On EOF or unexpected data, let the existing cancellation path drain
// file checks and reap any spawned reader before releasing the port.
pub(in crate::engine) async fn while_connected<T>(
    link: &mut Option<UnixStream>,
    manager: &Manager,
    work: impl std::future::Future<Output = T>,
) -> T {
    let Some(channel) = link else {
        return work.await;
    };
    tokio::pin!(work);
    tokio::select! {
        biased;
        _ = channel.read_u8() => {
            manager.interrupt();
            work.await
        }
        result = &mut work => result
    }
}

pub(in crate::engine) async fn verify(
    mut channel: UnixStream,
    manager: &Manager,
    client: &reqwest::Client,
    s: &Service,
    prepared: &worker::Prepared,
) -> Result<()> {
    let checks = tokio::select! {
        result=check::verify_reader(manager,client,s)=>result,
        _=channel.read_u8()=>anyhow::bail!(startup::CHANGED)
    };
    prepared.install.unchanged()?;
    // Only the bounded synthetic check result crosses this socket.
    let payload = serde_json::to_vec(&checks.unwrap_or(Value::Null))?;
    channel.write_u16(payload.len().try_into()?).await?;
    channel.write_all(&payload).await?;
    // The parent closes after the commit. A disconnect before commit
    // must not grant admission. Confirm durable identity in either case.
    let _ = timeout(Duration::from_secs(45), channel.read_u8()).await?;
    let db = Store::open(&s.root)?;
    let ready = db.get("setup_last_ready", Value::Null)?;
    ensure!(
        ready["result"]["runtime_id"] == s.id && db.get(KEY, Value::Null)?.is_null(),
        startup::CHANGED
    );
    Ok(())
}

pub(in crate::engine) async fn start(
    h: &Arc<Host>,
    job: Arc<Job>,
    e: Endpoint,
    approved: Value,
    previous: Value,
) -> Reply {
    let host = h.clone();
    let runtime = tokio::runtime::Handle::current();
    h.db(move |db| {
        if !available(&host, &db, &e) {
            return Err(Fault(
                StatusCode::FORBIDDEN,
                "Select the local file-managed owner connection first",
            ));
        }
        runtime
            .block_on(job.run_trial(&host, &db, &e, approved, previous))
            .map_err(control_error)
    })
    .await
}

struct Recovery {
    library: Value,
    original: Value,
    candidate: Value,
    candidate_review: Value,
    original_runtime: Value,
}

impl Job {
    // Only a confirmed, prepared profile in the same IQ1 installation
    // may displace an idle reader. Verify files before interrupting it.
    async fn replace_for_trial(
        &self,
        h: &Host,
        db: &Store,
        e: &Endpoint,
        trial: &Value,
        check: &impl Fn(&Store) -> Result<()>,
    ) -> Result<Recovery> {
        let id = &trial["approved"]["switch_runtime"];
        let ram = settings::physical_bytes();
        check(db)?;
        let (path, _, selection) = self.selection(db, ram, Some(trial))?;
        let recovery = Recovery {
            library: db.get("model_profiles_v1", Value::Null)?,
            original: self.selected(db, ram)?.2,
            candidate: selection,
            candidate_review: review_key(&trial["approved"]),
            original_runtime: id.clone(),
        };
        let files = install::Installation::check(
            path,
            self.package.clone(),
            &|| h.engine.interrupted(),
            false,
        )
        .context(startup::CHECK)?;
        let current = |db: &Store| {
            check(db)?;
            ensure!(
                stop::matches_runtime(h, db, e, id)
                    && restart_reviewed(db, &db.get("setup_last_ready", Value::Null)?)
                    && db.get("model_profiles_v1", Value::Null)? == recovery.library
                    && self.selected(db, ram)?.2 == recovery.original
                    && db.get("background_selection", Value::Null)? == recovery.original
                    && self.selection(db, ram, Some(trial))?.2 == recovery.candidate,
                startup::CHANGED
            );
            files.unchanged().context(startup::CHECK)
        };
        let _lock = self.lock(false).await?;
        current(db)?;
        let pid = self.status().await?.pid.context(startup::CHANGED)?;
        ensure!(
            stop::Permission::ready(db, pid, id.as_str().context(startup::CHANGED)?).await?,
            startup::CHANGED
        );
        stop::replace(self, h, db, e, id, &current).await?;
        self.checked_locked("quick", ram, db, Some(trial), current)
            .await?;
        Ok(recovery)
    }

    // Keep the lock through registration of the previous profile.
    // Never retry the candidate or reuse its approval for a later login.
    async fn restore_locked(
        &self,
        h: &Host,
        db: &Store,
        e: &Endpoint,
        lock: File,
        (recovery, id): (Recovery, Value),
        check: &impl Fn(&Store) -> Result<()>,
    ) -> Result<()> {
        let ram = settings::physical_bytes();
        let current = |db: &Store| {
            check(db)?;
            ensure!(
                db.get(KEY, Value::Null)?.is_null()
                    && db.get("model_profiles_v1", Value::Null)? == recovery.library
                    && self.selected(db, ram)?.2 == recovery.original,
                startup::CHANGED
            );
            Ok(())
        };
        let stopped = |db: &Store| {
            current(db)?;
            ensure!(
                stop::matches_runtime(h, db, e, &id)
                    && db.get("background_selection", Value::Null)? == recovery.candidate
                    && db.get("background_review", Value::Null)? == recovery.candidate_review,
                startup::CHANGED
            );
            Ok(())
        };
        stopped(db)?;
        stop::drained(db, &id).await?;
        stop::wait_for_port(e).await?;
        let status = self.status().await?;
        ensure!(!status.loaded && !status.installed, startup::CHANGED);
        self.checked_locked("quick", ram, db, None, stopped).await?;
        drop(lock);
        let fresh = timeout(Duration::from_secs(300), self.wait(h, db, ram, current)).await??;
        ensure!(
            fresh != id
                && fresh != recovery.original_runtime
                && restart_reviewed(db, &db.get("setup_last_ready", Value::Null)?),
            startup::CHANGED
        );

        Ok(())
    }

    async fn run_trial(
        &self,
        h: &Host,
        db: &Store,
        e: &Endpoint,
        approved: Value,
        previous: Value,
    ) -> Result<Response> {
        let dir = tempfile::Builder::new()
            .prefix("evon-trial-")
            .permissions(fs::Permissions::from_mode(0o700))
            .tempdir_in("/tmp")?;
        let path = dir.path().join("setup");
        let listener = UnixListener::bind(&path)?;
        let trial = json!({"socket":path,"pid":std::process::id(),"approved":approved});
        let ram = settings::physical_bytes();
        let check = |db: &Store| {
            ensure!(
                !h.engine.interrupted()
                    && available(h, db, e)
                    && db.get("background_enabled", Value::Null)? == true
                    && db.get("setup_last_ready", Value::Null)? == previous,
                startup::CHANGED
            );
            Ok(())
        };
        let recovery = if approved["switch_runtime"].is_string() {
            Some(self.replace_for_trial(h, db, e, &trial, &check).await?)
        } else {
            self.checked("quick", ram, db, Some(&trial), &check).await?;
            None
        };
        let mut rejected = None;
        h.engine.stage("Starting the background server");
        let mut channel = None;
        let wait = async {
            let (socket, _) = timeout(HANDSHAKE, listener.accept()).await??;
            let socket = channel.insert(socket);
            let pid = peer(socket)?;
            let length = timeout(HANDSHAKE, socket.read_u8()).await??;
            ensure!(length > 0, startup::CHANGED);
            let mut id = vec![0u8; length.into()];
            timeout(HANDSHAKE, socket.read_exact(&mut id)).await??;
            let id = std::str::from_utf8(&id)?;
            let matches = |db: &Store| {
                let record = db.get("background_runtime", Value::Null)?;
                ensure!(
                    record["runtime"] == id
                        && record["pid"] == pid
                        && db.get(KEY, Value::Null)? == trial,
                    startup::CHANGED
                );
                Ok(())
            };
            check(db)?;
            matches(db)?;
            ensure!(self.status().await?.pid == Some(pid), startup::CHANGED);
            socket.write_u8(1).await?;
            h.engine
                .stage("Verifying weights, streaming and agent tools");
            let len = socket.read_u16().await?;
            ensure!(len <= 4096, startup::CHECK);
            let mut bytes = vec![0; len.into()];
            socket.read_exact(&mut bytes).await?;
            let extra: Value = serde_json::from_slice(&bytes)?;
            if extra.is_null() {
                // Only an explicit failure from this authenticated trial
                // qualifies. A lost link or timeout cannot authorize a start.
                matches(db)?;
                rejected = Some(json!(id));
            }
            ensure!(
                extra["text"] == "42"
                    && extra["tool_requests"] == 2
                    && extra["ttft_ms"].is_u64()
                    && extra["peak_bytes"].is_u64(),
                startup::CHECK
            );
            let _lock = self.lock(false).await?;
            check(db)?;
            matches(db)?;
            ensure!(
                self.status().await?.pid == Some(pid)
                    && stop::Permission::ready(db, pid, id).await?,
                startup::CHANGED
            );
            let (_, mut profile, selection) = self.selection(db, ram, Some(&trial))?;
            ensure!(
                db.get("background_selection", Value::Null)? == selection,
                startup::CHANGED
            );
            profile["background_service"] = json!(true);
            let mut receipt = json!({"state":"ready","runtime_id":id,"endpoint":e.url,"model":MODEL,
                "profile_id":approved["profile_id"],"context":profile["context"],"profile":profile});
            for key in [
                "text",
                "ttft_ms",
                "peak_bytes",
                "agent",
                "tool_requests",
                "kernel",
            ] {
                receipt[key] = extra[key].clone();
            }
            let mut guard = h.engine.setup.lock().unwrap();
            let current = guard.as_mut().context("Missing setup")?;
            ensure!(
                current["pausing"] != true
                    && !h
                        .engine
                        .shutting_down
                        .load(std::sync::atomic::Ordering::Acquire),
                startup::CHANGED
            );
            let revision = approved["settings_revision"]
                .as_u64()
                .context("Missing revision")?;
            let report = publish(
                h,
                e,
                e.clone(),
                revision,
                &previous,
                &receipt,
                Some(&approved),
            )
            .map_err(|err| anyhow::anyhow!(err.1))?
            .context("Missing report")?;
            setup::succeed(current, report, &receipt);
            ok(receipt).map_err(|err| anyhow::anyhow!(err.1))
        };
        let result = tokio::select! {
            result=timeout(Duration::from_secs(900),wait)=>result.unwrap_or_else(|_|Err(anyhow::anyhow!(startup::CHECK))),
            _=h.engine.cancelled()=>Err(anyhow::anyhow!(startup::CHANGED))
        };
        if result.is_err() {
            // Retain the channel until the pause handshake completes. An
            // already exited login job can also be reclaimed on the next try.
            let lock = self.lock(true).await?;
            let same = |db: &Store| {
                ensure!(
                    db.get(KEY, Value::Null)? == trial
                        && available(h, db, e)
                        && rejected.as_ref().is_none_or(|id| db
                            .get("background_runtime", Value::Null)
                            .is_ok_and(|r| r["runtime"] == *id)),
                    startup::CHANGED
                );
                Ok(())
            };
            same(db)?;
            let status = self.status().await?;
            self.stop(db, &status, &same).await?;
            db.set(KEY, &Value::Null)?;
            if let (Some(recovery), Some(id)) = (recovery, rejected) {
                if let Some(job) = h.engine.setup.lock().unwrap().as_mut() {
                    job["restoring"] = json!(true);
                }
                h.engine.stage("Restoring the previous profile");
                let restored = self
                    .restore_locked(h, db, e, lock, (recovery, id), &check)
                    .await;
                h.engine.login_wait.lock().unwrap().take();
                if let Some(job) = h.engine.setup.lock().unwrap().as_mut() {
                    job["restoring"] = json!(false);
                    job["restored"] = json!(restored.is_ok());
                }
            }
        }
        result
    }
}
