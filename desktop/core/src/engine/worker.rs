//! Private loopback child, owned and reaped by the Rust host.
use super::{
    budget::{Guard, PERIOD},
    contract::{self, Package, BINARY, BINARY_SHA, CONTRACT, MODEL, RELEASE, TAG},
    install::{self, Installation},
    startup::Phase,
};
use crate::*;
use std::{
    fs::{self, File},
    os::unix::fs::{DirBuilderExt, MetadataExt},
    path::Path,
    process::Stdio,
};
use tokio::{
    process::{Child, Command},
    time::timeout,
};

#[derive(Debug)]
pub(super) struct Unreaped;
impl std::fmt::Display for Unreaped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Could not confirm the worker exited")
    }
}

#[derive(Clone)]
pub(super) enum Executable {
    Bundled(PathBuf),
    #[cfg(test)]
    Reader(PathBuf),
}
#[derive(Clone)]
pub struct Prepared {
    pub install: Arc<Installation>,
    pub(super) binary: Executable,
    pub(super) cache: PathBuf,
}

pub(super) async fn binary() -> Result<PathBuf> {
    let exe = crate::host_path()?;
    let folder = exe
        .parent()
        .context("Missing desktop resources")?
        .join("local-engine/libexec/evonmaxinfer");
    let path = folder.join(BINARY);
    let file = path.symlink_metadata()?;
    ensure!(
        file.is_file() && file.mode() & 0o111 != 0 && path.canonicalize()? == path,
        "Invalid engine binary"
    );
    let copy = path.clone();
    let digest =
        tokio::task::spawn_blocking(move || install::hash(&mut File::open(copy)?)).await??;
    if digest != BINARY_SHA {
        let app = path.ancestors().nth(6).context("Missing signed app")?;
        ensure!(
            app.extension().is_some_and(|e| e == "app")
                && app
                    .join("Contents/Resources/local-engine/libexec/evonmaxinfer")
                    .join(BINARY)
                    == path,
            "Unknown engine executable"
        );
        let status=timeout(Duration::from_secs(45),Command::new("/usr/bin/codesign").args(["--verify","--strict","--deep","-R",
            r#"=anchor apple generic and certificate leaf[subject.OU] = "9G82U8LM4Y" and identifier "app.evoninfer.studio""#])
            .arg(app).env_clear().stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true).status()).await??;
        ensure!(status.success(), "Unverified engine binary");
    }
    let raw = fs::read(folder.join("weights-manifest.json"))?;
    contract::check_manifest_file(&raw)?;
    Ok(path)
}
impl Prepared {
    pub async fn new(root: &Path, path: PathBuf) -> Result<Self> {
        Self::prepare(root, path, None).await
    }
    pub(super) async fn prepare(
        root: &Path,
        path: PathBuf,
        manager: Option<Arc<super::Manager>>,
    ) -> Result<Self> {
        let binary = binary().await?;
        let cache = root.join(format!("ttft-{TAG}-{CONTRACT}-{RELEASE}"));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&cache)?;
        Self::check_cache(&cache)?;
        let install = tokio::task::spawn_blocking(move || {
            let package = Package::load()?;
            match manager {
                Some(manager) => {
                    Installation::check(path, package, &|| manager.interrupted(), false)
                }
                None => Installation::open(path, package),
            }
        })
        .await??;
        Ok(Self {
            binary: Executable::Bundled(binary),
            cache,
            install: Arc::new(install),
        })
    }
    fn check_cache(cache: &Path) -> Result<()> {
        let info = cache.symlink_metadata()?;
        // getuid has no pointer arguments.
        ensure!(
            info.is_dir() && info.uid() == unsafe { libc::getuid() } && info.mode() & 0o077 == 0,
            "Private cache required"
        );
        Ok(())
    }
    async fn recheck(&self) -> Result<()> {
        match &self.binary {
            Executable::Bundled(path) => {
                ensure!(binary().await? == *path, "Bundled reader changed")
            }
            #[cfg(test)]
            Executable::Reader(_) => {}
        }
        Self::check_cache(&self.cache)
    }
    fn command(&self, port: u16, context: u64, disk: u64) -> Command {
        let mut cmd = Command::new(match &self.binary {
            Executable::Bundled(path) => path,
            #[cfg(test)]
            Executable::Reader(path) => path,
        });
        cmd.args([
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--model-dir",
        ])
        .arg(&self.install.path)
        .args([
            "--model",
            MODEL,
            "--max-ctx",
            &context.to_string(),
            "--max-concurrent",
            "1",
            "--ttft-presets",
            "evonwork",
            "--ttft-ssd-gb",
            &(disk as f64 / 1024.).to_string(),
            "--ttft-cache-dir",
        ])
        .arg(&self.cache);
        cmd
    }
    pub async fn launch(
        &self,
        client: &reqwest::Client,
        profile: &Value,
        setup: Option<&super::Manager>,
    ) -> Result<Worker> {
        self.launch_before(client, profile, setup, Duration::from_secs(240))
            .await
    }
    pub(super) async fn launch_before(
        &self,
        client: &reqwest::Client,
        profile: &Value,
        setup: Option<&super::Manager>,
        deadline: Duration,
    ) -> Result<Worker> {
        let context = profile["context"].as_u64().context("Missing context")?;
        let disk = profile["disk_mib"].as_u64().context("Missing cache size")?;
        ensure!(
            (128..=65536).contains(&context)
                && profile["slots"] == 1
                && (1..=65536).contains(&disk),
            "Invalid LTS profile"
        );
        self.install.unchanged().context(Phase::VERIFY)?;
        let mapped = self.install.package.files[0].1;
        // Check the cold reservation without counting it as a measured peak.
        Guard::new(mapped)
            .check(None)
            .map_err(|e| anyhow::anyhow!(e.1))
            .context(Phase::MEMORY)?;
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
            .local_addr()?
            .port();
        let key = state::hex(&rand::random::<[u8; 32]>());
        let api = upstream::Endpoint::new(&format!("http://127.0.0.1:{port}/v1"), key.clone())?;
        ensure!(
            !setup.is_some_and(super::Manager::interrupted),
            Phase::CANCEL
        );
        let child = self
            .command(port, context, disk)
            .current_dir(&self.cache)
            .env_clear()
            .env("HOME", &self.cache)
            .env("PATH", "/usr/bin:/bin")
            .env("EVON_ADMIN_KEY", &key)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let mut worker = Worker {
            source: Some(self.clone()),
            unloaded: None,
            starts: 1,
            child,
            api,
            sample: Value::Null,
            guard: Guard::new(mapped),
        };
        let result = tokio::select! {
            result=timeout(deadline,worker.ready(client,&self.install,disk))=>result.context(Phase::DEADLINE).and_then(|v|v),
            _=async {if let Some(manager)=setup {manager.cancelled().await}else{std::future::pending().await}}=>{
                worker.close().await.context(Unreaped)?;
                anyhow::bail!(Phase::CANCEL)
            }
        };
        if let Err(error) = result {
            // Inspect before sending SIGTERM, otherwise every rejection looks like an exit.
            let exited = matches!(worker.child.try_wait(), Ok(Some(_)));
            worker.close().await.context(Unreaped)?;
            if exited {
                anyhow::bail!(Phase::EXIT)
            }
            return Err(error);
        }
        Ok(worker)
    }
}

pub struct Worker {
    source: Option<Prepared>,
    pub(super) unloaded: Option<&'static str>,
    pub(super) starts: u64,
    pub(super) guard: Guard,
    child: Child,
    pub api: upstream::Endpoint,
    pub sample: Value,
}
impl Worker {
    pub(super) fn available(&mut self) -> bool {
        self.unloaded.is_some() || self.alive()
    }
    pub(super) fn pid(&self) -> Option<u32> {
        self.child.id()
    }
    pub(super) async fn unload(&mut self, reason: &'static str) -> Result<()> {
        ensure!(
            self.source.is_some() && !self.guard.blocked() && self.alive(),
            "Worker unavailable"
        );
        self.close().await?;
        self.unloaded = Some(reason);
        self.sample = Value::Null;
        Ok(())
    }
    pub(super) async fn reload(
        &mut self,
        client: &reqwest::Client,
        profile: &Value,
        control: &super::Manager,
    ) -> Result<()> {
        let source = self.source.as_ref().context("Missing launch source")?;
        source.recheck().await?;
        ensure!(!control.interrupted(), "Service closed");
        match source.launch(client, profile, Some(control)).await {
            Ok(mut next) => {
                next.starts = self.starts + 1;
                *self = next;
                Ok(())
            }
            Err(error) => {
                // If exit could not be confirmed, never start another private child.
                if error.is::<Unreaped>() {
                    self.unloaded = None;
                }
                Err(error)
            }
        }
    }
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    pub(super) fn admit(&mut self) -> Result<(), Fault> {
        let alive = self.alive();
        if !alive && !self.guard.blocked() {
            return Err(upstream::unavailable());
        }
        let result = self.guard.check(self.child.id());
        if alive && self.guard.blocked() {
            // Signal only the owned child. The monitor or close() reaps it.
            let _ = self.child.start_kill();
        }
        result
    }
    async fn ready(
        &mut self,
        client: &reqwest::Client,
        install: &Installation,
        disk: u64,
    ) -> Result<()> {
        let pid = self.child.id().context(Phase::EXIT)?;
        self.sample = tokio::select! {
            status=Self::handshake(&mut self.child,&self.api,client,install,disk)=>status?,
            error=async {
                loop {
                    if let Err(e)=self.guard.check(Some(pid)){break e;}
                    tokio::time::sleep(PERIOD).await;
                }
            }=>return Err(anyhow::anyhow!(error.1).context(Phase::MEMORY)),
        };
        self.admit()
            .map_err(|e| anyhow::anyhow!(e.1))
            .context(Phase::MEMORY)
    }
    async fn handshake(
        child: &mut Child,
        api: &upstream::Endpoint,
        client: &reqwest::Client,
        install: &Installation,
        disk: u64,
    ) -> Result<Value> {
        let health = loop {
            ensure!(
                child.try_wait().context(Phase::HEALTH)?.is_none(),
                Phase::EXIT
            );
            match api.request(client, Method::GET, "/health").send().await {
                Ok(res) => break read(res).await.context(Phase::HEALTH)?,
                Err(err) if err.is_connect() || err.is_timeout() => {
                    tokio::time::sleep(Duration::from_millis(100)).await
                }
                Err(err) => return Err(anyhow::Error::new(err).context(Phase::HEALTH)),
            }
        };
        contract::health(&health).context(Phase::HEALTH)?;
        let fetch = |route: &'static str| async move {
            read(api.request(client, Method::GET, route).send().await?).await
        };
        let status = fetch("/v1/ttft/status").await.context(Phase::PRESET)?;
        contract::presets(&status, disk).context(Phase::PRESET)?;
        let manifest = fetch("/v1/weights/manifest")
            .await
            .context(Phase::MANIFEST)?;
        install.package.verify(&manifest).context(Phase::MANIFEST)?;
        Self::verify_reader(child, install)
            .await
            .context(Phase::MANIFEST)?;
        Ok(contract::counters(&status))
    }
    async fn verify_reader(child: &mut Child, install: &Installation) -> Result<()> {
        let pid = child.id().context("Child exited")?;
        let output = timeout(
            Duration::from_secs(5),
            Command::new("/usr/sbin/lsof")
                .args(["-nP", "-a", "-p", &pid.to_string(), "-F0pDift"])
                .env_clear()
                .stdin(Stdio::null())
                .stderr(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await??;
        ensure!(output.status.success(), "Cannot inspect private reader");
        install.check_reader(pid, &output.stdout)?;
        ensure!(
            child.try_wait()?.is_none(),
            "Reader exited during verification"
        );
        Ok(())
    }
    pub async fn close(&mut self) -> Result<()> {
        if let Some(pid) = self.child.id() {
            // An unreaped child retains its PID until wait completes.
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGTERM);
            }
        }
        match timeout(Duration::from_secs(5), self.child.wait()).await {
            Ok(result) => {
                result?;
            }
            Err(_) => self.child.kill().await?,
        }
        Ok(())
    }
}
pub(super) async fn read(mut response: reqwest::Response) -> Result<Value> {
    ensure!(
        response.status() == StatusCode::OK,
        "Engine refused readiness check"
    );
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        ensure!(
            bytes.len() + chunk.len() <= 65536,
            "Oversized readiness payload"
        );
        bytes.extend_from_slice(&chunk)
    }
    Ok(serde_json::from_slice(&bytes)?)
}

#[cfg(test)]
pub(super) async fn fixture(api: upstream::Endpoint) -> Worker {
    let child = Command::new("/bin/sleep")
        .arg("30")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    Worker {
        source: None,
        unloaded: None,
        starts: 1,
        child,
        api,
        sample: json!({"enabled":true}),
        guard: Guard::fixture(),
    }
}
