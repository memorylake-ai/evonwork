//! Per-user launchd job. Registration never implies a ready inference worker.
pub(super) mod quick;
pub(crate) mod stop;
pub(super) mod trial;
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub(super) struct Job {
    root: PathBuf,
    domain: String,
    label: String,
    cli: PathBuf,
    plist: PathBuf,
    definition: Vec<u8>,
    ctl: PathBuf,
    pub(super) package: contract::Package,
}

#[derive(PartialEq)]
struct Status {
    installed: bool,
    loaded: bool,
    pid: Option<u32>,
    finished: bool,
}

fn owned_file(path: &Path, expected: &[u8]) -> Result<bool> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    ensure!(
        meta.is_file()
            && meta.uid() == unsafe { libc::getuid() }
            && meta.nlink() == 1
            && meta.mode() & 0o022 == 0
            && meta.len() == expected.len() as u64,
        "Unexpected file"
    );
    let mut data = Vec::new();
    file.take(meta.len() + 1).read_to_end(&mut data)?;
    ensure!(data == expected, "Unexpected contents");
    Ok(true)
}

impl Job {
    fn new(root: PathBuf, home: &Path, host: &Path) -> Result<Self> {
        let uid = unsafe { libc::getuid() };
        let cli = host
            .parent()
            .context("Missing resources")?
            .join("local-engine/evoninfer");
        ensure!(
            host.file_name()
                .is_some_and(|n| n == "evoninfer-client-host")
                && !host.starts_with("/Volumes")
                && fs::read_link(&cli)? == Path::new("../evoninfer-client-host")
                && cli.canonicalize()? == host,
            "Install the app before registering a login service"
        );
        let label = format!(
            "app.evonwork.server.{}",
            &state::hex(&Sha256::digest(root.as_os_str().as_encoded_bytes()))[..16]
        );
        let plist = home
            .join("Library/LaunchAgents")
            .join(format!("{label}.plist"));
        for dir in [home, root.as_path(), cli.as_path()] {
            ensure!(
                dir.is_absolute()
                    && !dir
                        .to_str()
                        .context("Invalid path")?
                        .contains(char::is_control),
                "Invalid job path"
            );
        }
        let mut definition = Vec::new();
        plist::to_writer_xml(
            &mut definition,
            &json!({
                "Label":label,"Program":cli,"ProgramArguments":[cli,"service","run"],
                "EnvironmentVariables":{"EVONINFER_HOME":root},
                "RunAtLoad":true,"KeepAlive":{"SuccessfulExit":false},"ThrottleInterval":10,
                "AssociatedBundleIdentifiers":["app.evoninfer.studio"]
            }),
        )?;
        Ok(Self {
            root,
            domain: format!("gui/{uid}"),
            label,
            cli,
            plist,
            definition,
            ctl: "/bin/launchctl".into(),
            package: contract::Package::load()?,
        })
    }
    async fn lock(&self, login: bool) -> Result<File> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(self.root.join("service.lock"))?;
        ensure!(file.metadata()?.is_file(), "Invalid lock");
        // RunAtLoad can arrive before bootstrap returns. Wait for the owner's
        // transaction before checking the profile, never during model startup.
        let until = Instant::now() + Duration::from_secs(30);
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(std::fs::TryLockError::WouldBlock) if login && Instant::now() < until => {
                    tokio::time::sleep(Duration::from_millis(100)).await
                }
                Err(e) => return Err(e.into()),
            }
        }
    }
    fn directory(&self, create: bool) -> Result<()> {
        let agents = self.plist.parent().unwrap();
        for path in [agents.parent().unwrap(), agents] {
            if create && !path.try_exists()? {
                fs::create_dir(path)?;
            }
            let m = match path.symlink_metadata() {
                Ok(m) => m,
                Err(e) if !create && e.kind() == ErrorKind::NotFound => break,
                Err(e) => return Err(e.into()),
            };
            ensure!(
                m.is_dir() && m.uid() == unsafe { libc::getuid() } && m.mode() & 0o022 == 0,
                "Unexpected login directory"
            );
        }
        Ok(())
    }
    async fn command(&self, action: &str) -> Result<std::process::Output> {
        let mut cmd = tokio::process::Command::new(&self.ctl);
        cmd.env_clear().arg(action).kill_on_drop(true);
        if action == "bootstrap" {
            cmd.arg(&self.domain).arg(&self.plist);
        } else {
            cmd.arg(format!("{}/{}", self.domain, self.label));
        }
        Ok(tokio::time::timeout(Duration::from_secs(12), cmd.output()).await??)
    }
    async fn status(&self) -> Result<Status> {
        self.directory(false)?;
        let installed = owned_file(&self.plist, &self.definition)?;
        let result = self.command("print").await?;
        if matches!(result.status.code(), Some(3 | 113)) {
            return Ok(Status {
                installed,
                loaded: false,
                pid: None,
                finished: false,
            });
        }
        // launchctl print is diagnostic text. Never assume ownership on
        // an unfamiliar layout, or when just the service label matches.
        ensure!(
            installed && result.status.success(),
            "Unrecognized login service"
        );
        let text = std::str::from_utf8(&result.stdout)?;
        let field = |name: &str| -> Result<Option<&str>> {
            let mut matches = text.lines().filter_map(|l| l.trim().strip_prefix(name));
            let value = matches.next();
            ensure!(matches.next().is_none(), "Ambiguous job");
            Ok(value)
        };
        ensure!(
            field("path = ")? == self.plist.to_str() && field("program = ")? == self.cli.to_str(),
            "Unrecognized job"
        );
        let pid = field("pid = ")?.map(str::parse).transpose()?;
        let finished = pid.is_none()
            && field("state = ")? == Some("not running")
            && field("last exit code = ")? == Some("0");
        Ok(Status {
            installed,
            loaded: true,
            pid,
            finished,
        })
    }
    fn selected(&self, db: &Store, ram: u64) -> Result<(PathBuf, Value, Value)> {
        self.selection(db, ram, None)
    }
    fn selection(
        &self,
        db: &Store,
        ram: u64,
        trial: Option<&Value>,
    ) -> Result<(PathBuf, Value, Value)> {
        let (mut p, revision) = settings::desired(db).map_err(|e| anyhow::anyhow!(e.1))?;
        let ready = if let Some(pending) = trial {
            let approved = &pending["approved"];
            let library = db.get("model_profiles_v1", Value::Null)?;
            if !approved["switch_runtime"].is_null() {
                let previous = db.get("setup_last_ready", Value::Null)?;
                ensure!(
                    approved["switch_runtime"].is_string()
                        && previous["profile_id"].is_string()
                        && previous["profile_id"] != approved["profile_id"]
                        && library["default"].is_null()
                        && setup::check_target(db, approved).is_ok(),
                    startup::CHANGED
                );
            }
            ensure!(
                approved["settings_revision"] == revision
                    && approved["launch_fingerprint"]
                        .as_str()
                        .is_some_and(|id| !id.is_empty())
                    && (library["default"].is_null()
                        || library["default"] == approved["profile_id"])
                    && library["items"]
                        .as_array()
                        .is_some_and(|items| items
                            .iter()
                            .any(|item| item["id"] == approved["profile_id"]
                                && item["revision"] == approved["profile_revision"]
                                && item["choice"] == approved["choice"])),
                startup::CHANGED
            );
            settings::apply_choice(&mut p, &approved["choice"]);
            ensure!(settings::validate(&p), startup::LIMITS);
            approved.clone()
        } else {
            let previous = db.get("setup_last_ready", Value::Null)?;
            ensure!(
                reviewed(db, &previous).unwrap_or(false),
                "Review the selected profile"
            );
            previous
        };
        ensure!(
            settings::local_endpoint(db)? == format!("http://127.0.0.1:{}/v1", p["port"]),
            "Check the local port"
        );
        ensure!(
            !state::read_secret(&self.root.join("api.key"))?.starts_with("evk_"),
            "Missing owner"
        );
        let (path, profile) =
            plan(&self.root, &ready["choice"], p, ram).map_err(|e| anyhow::anyhow!(e.1))?;
        let folder = path.symlink_metadata()?;
        ensure!(
            folder.is_dir()
                && folder.uid() == unsafe { libc::getuid() }
                && folder.mode() & 0o077 == 0,
            "Invalid weight directory"
        );
        let pkg = &self.package;
        ensure!(
            owned_file(&path.join(install::MARKER), &pkg.marker)?,
            "Missing IQ1 marker"
        );
        for (name, size, _) in &pkg.files {
            let meta = path.join(name).symlink_metadata()?;
            ensure!(
                meta.is_file()
                    && meta.nlink() == 1
                    && meta.uid() == folder.uid()
                    && meta.len() == *size,
                "Incomplete IQ1 installation"
            );
        }
        // serve performs full signed shard verification before spawning.
        let selection = json!([
            ready["profile_id"],
            ready["launch_fingerprint"],
            revision,
            path,
            profile
        ]);
        Ok((
            path,
            profile,
            json!(state::hex(&Sha256::digest(serde_json::to_vec(&selection)?))),
        ))
    }
    fn remove_owned(&self) -> Result<()> {
        self.directory(false)?;
        if owned_file(&self.plist, &self.definition)? {
            fs::remove_file(&self.plist)?;
        }
        Ok(())
    }
    async fn bootout(&self) -> Result<()> {
        self.command("bootout").await?;
        ensure!(!self.status().await?.loaded, "Login service still loaded");
        Ok(())
    }
    async fn stop(
        &self,
        db: &Store,
        status: &Status,
        check: &impl Fn(&Store) -> Result<()>,
    ) -> Result<()> {
        if status.finished {
            // Only a confirmed clean exit is safe without a live control socket.
            // The service lock excludes a new login during the second check.
            ensure!(self.status().await? == *status, "Login service changed");
            check(db)?;
            self.bootout().await?;
        } else if status.loaded {
            let permission =
                stop::Permission::request(db, status.pid.context("Login PID unavailable")?).await?;
            ensure!(self.status().await? == *status, "Login service changed");
            check(db)?;
            permission.check(db)?;
            self.bootout().await?;
            permission.commit().await;
        }
        self.remove_owned()
    }
    async fn manage(&self, action: &str, ram: u64) -> Result<Value> {
        self.checked(action, ram, &Store::open(&self.root)?, None, |_| Ok(()))
            .await
    }
    async fn checked(
        &self,
        action: &str,
        ram: u64,
        db: &Store,
        trial: Option<&Value>,
        check: impl Fn(&Store) -> Result<()>,
    ) -> Result<Value> {
        let _lock = self.lock(false).await?;
        self.checked_locked(action, ram, db, trial, check).await
    }
    // Restart holds the same service lock from the last ownership check
    // through releasing the old reader and committing its replacement.
    async fn checked_locked(
        &self,
        action: &str,
        ram: u64,
        db: &Store,
        trial: Option<&Value>,
        check: impl Fn(&Store) -> Result<()>,
    ) -> Result<Value> {
        check(db)?;
        let mut status = self.status().await?;
        check(db)?;
        let mut enabled = db.get("background_enabled", json!(false))? == true;
        match action {
            "start" | "quick" | "retry" => {
                if action == "retry" {
                    ensure!(!status.installed && !status.loaded, startup::CHANGED);
                }
                let (_, profile, selection) = self.selection(db, ram, trial)?;
                if status.finished {
                    ensure!(
                        !trial.is_some_and(|p| p["approved"]["switch_runtime"].is_string()),
                        startup::CHANGED
                    );
                    self.stop(db, &status, &check).await?;
                    status = self.status().await?;
                }
                if status.loaded {
                    ensure!(action == "start", "A login service is already registered");
                    ensure!(
                        enabled && selection == db.get("background_selection", Value::Null)?,
                        "Stop the previous profile first"
                    );
                } else {
                    // Check the port before installing an automatic restart job.
                    drop(std::net::TcpListener::bind((
                        std::net::Ipv4Addr::LOCALHOST,
                        profile["port"].as_u64().unwrap() as u16,
                    ))?);
                    if !status.installed {
                        self.directory(true)?;
                        let mut file =
                            tempfile::NamedTempFile::new_in(self.plist.parent().unwrap())?;
                        file.write_all(&self.definition)?;
                        file.as_file().sync_all()?;
                        file.persist_noclobber(&self.plist)?;
                    }
                    let registration_attempt = self.command("bootstrap").await;
                    let created = registration_attempt
                        .as_ref()
                        .is_ok_and(|out| out.status.success());
                    let registration = async {
                        ensure!(created, "Registration rejected");
                        let live = self.status().await?;
                        ensure!(live.loaded, "Login process did not start");
                        if live.finished {
                            check(db)?;
                            ensure!(trial.is_none(), startup::CHECK);
                            anyhow::bail!(startup::BACKGROUND_EXIT);
                        }
                        let tx = db.0.unchecked_transaction()?;
                        check(db)?;
                        ensure!(
                            selection == self.selection(db, ram, trial)?.2,
                            "Profile changed"
                        );
                        // The new process waits for service.lock before it
                        // can publish its own descriptor.
                        db.set("background_runtime", &Value::Null)?;
                        db.set(trial::KEY, trial.unwrap_or(&Value::Null))?;
                        db.set("background_selection", &selection)?;
                        let ready = match trial {
                            Some(pending) => pending["approved"].clone(),
                            None => db.get("setup_last_ready", Value::Null)?,
                        };
                        db.set("background_review", &review_key(&ready))?;
                        db.set("background_enabled", &json!(true))?;
                        tx.commit()?;
                        Ok::<_, anyhow::Error>(live)
                    }
                    .await;
                    if registration.is_err() {
                        // Only a confirmed bootstrap under service.lock can
                        // be undone without a pause. Its login cannot have
                        // started serving. A competing registration is foreign.
                        if self.status().await?.loaded {
                            ensure!(created, "Unconfirmed registration");
                            self.bootout().await?;
                        }
                        if !status.installed {
                            self.remove_owned()?;
                            // Only a definite refusal with no remaining job
                            // can offer the saved profile. A timeout or an
                            // unowned registration must not authorize retry.
                            if registration_attempt
                                .is_ok_and(|out| out.status.code().is_some_and(|code| code != 0))
                                && trial
                                    .is_some_and(|t| t["approved"]["switch_runtime"].is_string())
                            {
                                let absent = self.status().await?;
                                ensure!(!absent.loaded && !absent.installed, startup::CHANGED);
                                check(db)?;
                                anyhow::bail!(startup::SWITCH_REFUSED);
                            }
                        }
                    }
                    status = registration?;
                    enabled = true;
                }
            }
            "enable" => {
                // A preference is not an authorization to launch or resume a job.
                ensure!(
                    enabled || !(status.loaded || status.installed),
                    "Inspect the existing login service"
                );
                db.set("background_enabled", &json!(true))?;
                enabled = true;
            }
            "stop" | "disable" => {
                self.stop(db, &status, &check).await?;
                status = self.status().await?;
                ensure!(!status.loaded && !status.installed, "Stop not confirmed");
                if action == "disable" {
                    db.set("background_enabled", &json!(false))?;
                    enabled = false;
                }
            }
            "status" => {}
            _ => anyhow::bail!("Unknown action"),
        }
        let mut report = json!({"installed":status.installed,"loaded":status.loaded,"pid":status.pid,"enabled":enabled});
        if status.finished {
            report["needs_attention"] = json!(true);
        }
        Ok(report)
    }
    async fn login(&self, ram: u64) -> Result<(PathBuf, Value, Value)> {
        let _lock = self.lock(true).await?;
        ensure!(
            self.status().await?.pid == Some(std::process::id()),
            "Unexpected login process"
        );
        let db = Store::open(&self.root)?;
        let _snapshot = db.0.unchecked_transaction()?;
        let trial = db.get(trial::KEY, Value::Null)?;
        let (path, profile, selection) =
            self.selection(&db, ram, (!trial.is_null()).then_some(&trial))?;
        ensure!(
            db.get("background_enabled", json!(false))? == true
                && selection == db.get("background_selection", Value::Null)?,
            "Review login profile"
        );
        Ok((path, profile, trial))
    }
}

// Settings is part of the initial workspace snapshot. Only read the saved
// preference there. Inspect launchd on explicit control requests.
pub(crate) fn available(h: &Host, db: &Store, e: &Endpoint) -> bool {
    h.desktop_owner
        && h.engine
            .login
            .as_ref()
            .is_some_and(|job| job.root == h.root)
        && env::var_os("EVONINFER_API_KEY").is_none()
        && env::var_os("EVONINFER_API_URL").is_none()
        && !e.key.starts_with("evk_")
        && settings::local_endpoint(db).is_ok_and(|url| url == e.url)
        && state::read_secret(&h.root.join("api.key")).is_ok_and(|key| equal(&e.key, &key))
        && {
            let selected = h.upstream.read().unwrap();
            selected.url == e.url && equal(&selected.key, &e.key)
        }
}

pub(crate) async fn preference(h: Arc<Host>, e: Endpoint, enabled: Option<bool>) -> Reply {
    let Some(job) = h.engine.login.clone() else {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Background service is unavailable in this build.",
        ));
    };
    let action = match enabled {
        Some(true) => "enable",
        Some(false) => "disable",
        None => "status",
    };
    let host = h.clone();
    let runtime = tokio::runtime::Handle::current();
    // Keep database and filesystem work off the async executor. Finish an
    // accepted change even when the requesting window loses its connection.
    h.db(move |db| {
        if !available(&host, &db, &e) {
            return Err(Fault(
                StatusCode::FORBIDDEN,
                "Select the local file-managed owner connection first",
            ));
        }
        let _current = host.engine.current.try_lock().ok();
        // A pending Start owns current. Allow Disable only for that
        // exact generation, rechecking again immediately before bootout.
        let pending = if _current.is_none() {
            let id = host.engine.login_wait.lock().unwrap().clone();
            Some(
                id.filter(|_| enabled == Some(false))
                    .ok_or_else(|| conflict("Server operation already in progress"))?,
            )
        } else {
            None
        };
        let check = |db: &Store| {
            if let Some(id) = pending.as_deref() {
                ensure!(
                    host.engine.login_wait.lock().unwrap().as_deref() == Some(id)
                        && db.get("background_runtime", Value::Null)?["runtime"] == id,
                    startup::CHANGED
                );
            }
            ensure!(
                !host.engine.interrupted() && available(&host, db, &e),
                startup::CHANGED
            );
            Ok(())
        };
        let mut status = runtime
            .block_on(job.checked(action, settings::physical_bytes(), &db, None, check))
            .map_err(control_error)?;
        status.as_object_mut().unwrap().remove("pid");
        status["available"] = json!(true);
        ok(status)
    })
    .await
}

// Engine preferences may change on Save and restart. Switching to a
// different reviewed profile requires its own confirmation.
fn review_key(ready: &Value) -> Value {
    json!([ready["profile_id"], ready["launch_fingerprint"]])
}

pub(crate) fn restart_reviewed(db: &Store, ready: &Value) -> bool {
    reviewed(db, ready).unwrap_or(false)
        && db.get(trial::KEY, Value::Null).is_ok_and(|v| v.is_null())
        && db
            .get("background_review", Value::Null)
            .is_ok_and(|key| key == review_key(ready))
}

fn control_error(error: anyhow::Error) -> Fault {
    match error.downcast_ref::<&str>().copied() {
        Some(startup::ACTIVE) => conflict(startup::ACTIVE),
        Some(reason @ (startup::CHECK | startup::BACKGROUND_EXIT | startup::SWITCH_REFUSED)) => {
            Fault(StatusCode::BAD_GATEWAY, reason)
        }
        Some(startup::CHANGED) => conflict(startup::CHANGED),
        _ => conflict(
            "Could not verify the background service. Refresh Settings and check service ownership.",
        ),
    }
}

pub(crate) async fn cli(action: &str) -> Result<()> {
    ensure!(
        matches!(action, "status" | "start" | "stop" | "disable" | "run"),
        "Choose status, start, stop or disable"
    );
    ensure!(
        cfg!(all(target_os = "macos", feature = "login-service")),
        "Login service control is not enabled in this build"
    );
    let result = dispatch(action).await;
    if action == "run" {
        return login_exit(result);
    }
    result
}

// KeepAlive.SuccessfulExit=false should recover a lost running worker.
// Repeating an unresolved setup error would reverify gigabytes indefinitely.
fn login_exit(result: Result<()>) -> Result<()> {
    if let Err(error) = result {
        let receipt = startup::Phase::receipt(&error);
        if error.downcast_ref::<startup::Phase>() == Some(&startup::Phase::RUNTIME) {
            anyhow::bail!(receipt);
        }
        eprintln!("{receipt}");
    }
    Ok(())
}

async fn dispatch(action: &str) -> Result<()> {
    if matches!(action, "start" | "run") {
        ensure!(
            env::var_os("EVONINFER_API_URL").is_none()
                && env::var_os("EVONINFER_API_KEY").is_none(),
            "Use local owner settings for login"
        );
    }
    let home = PathBuf::from(env::var_os("HOME").context("Missing home")?).canonicalize()?;
    let job = Job::new(state::home()?, &home, &host_path()?)?;
    let ram = settings::physical_bytes();
    if action == "run" {
        let (path, profile, trial) = job.login(ram).await.context(
            startup::Phase::configuration("Review the login profile in Model setup."),
        )?;
        return serve::login(path, profile, trial).await;
    }
    let report = job.manage(action, ram).await.map_err(|error| {
        if error.downcast_ref::<&str>() == Some(&startup::ACTIVE) {
            return error;
        }
        anyhow::anyhow!(
            "Could not confirm login service state. Check Model setup and service ownership."
        )
    })?;
    println!("{report}");
    Ok(())
}

#[cfg(test)]
mod tests;
