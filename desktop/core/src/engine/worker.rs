//! Private loopback child, owned and reaped by the Rust host.
use super::{
    contract::{self, Package, BINARY, BINARY_SHA, CONTRACT, MODEL, RELEASE, TAG},
    install::{self, Installation},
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

pub struct Prepared {
    pub install: Installation,
    pub(super) binary: PathBuf,
    pub(super) cache: PathBuf,
}

pub(super) async fn binary() -> Result<PathBuf> {
    let exe = env::current_exe()?;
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
        let binary = binary().await?;
        let cache = root.join(format!("ttft-{TAG}-{CONTRACT}-{RELEASE}"));
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&cache)?;
        let info = cache.symlink_metadata()?;
        // getuid has no pointer arguments.
        ensure!(
            info.is_dir() && info.uid() == unsafe { libc::getuid() } && info.mode() & 0o077 == 0,
            "Private cache required"
        );
        let install =
            tokio::task::spawn_blocking(move || Installation::open(path, Package::load()?))
                .await??;
        Ok(Self {
            binary,
            cache,
            install,
        })
    }
    fn command(&self, port: u16, context: u64, disk: u64) -> Command {
        let mut cmd = Command::new(&self.binary);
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
        let context = profile["context"].as_u64().context("Missing context")?;
        let disk = profile["disk_mib"].as_u64().context("Missing cache size")?;
        ensure!(
            (128..=65536).contains(&context)
                && profile["slots"] == 1
                && (1..=65536).contains(&disk),
            "Invalid LTS profile"
        );
        self.install.unchanged()?;
        let port = std::net::TcpListener::bind(("127.0.0.1", 0))?
            .local_addr()?
            .port();
        let key = state::hex(&rand::random::<[u8; 32]>());
        let api = upstream::Endpoint::new(&format!("http://127.0.0.1:{port}/v1"), key.clone())?;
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
            child,
            api,
            sample: Value::Null,
        };
        let result = tokio::select! {
            result=timeout(Duration::from_secs(240),worker.ready(client,&self.install,disk))=>result,
            _=async {if let Some(manager)=setup {manager.cancelled().await}else{std::future::pending().await}}=>{
                worker.close().await.context(Unreaped)?;
                anyhow::bail!("Setup cancelled")
            }
        };
        match result {
            Ok(Ok(())) => Ok(worker),
            result => {
                worker.close().await.context(Unreaped)?;
                result.context("Engine startup deadline")??;
                unreachable!()
            }
        }
    }
}

pub struct Worker {
    child: Child,
    pub api: upstream::Endpoint,
    pub sample: Value,
}
impl Worker {
    pub fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
    async fn ready(
        &mut self,
        client: &reqwest::Client,
        install: &Installation,
        disk: u64,
    ) -> Result<()> {
        let health = loop {
            ensure!(self.alive(), "Engine exited before readiness");
            match self
                .api
                .request(client, Method::GET, "/health")
                .send()
                .await
            {
                Ok(res) => break read(res).await?,
                Err(err) if err.is_connect() || err.is_timeout() => {
                    tokio::time::sleep(Duration::from_millis(100)).await
                }
                Err(err) => return Err(err.into()),
            }
        };
        let status = read(
            self.api
                .request(client, Method::GET, "/v1/ttft/status")
                .send()
                .await?,
        )
        .await?;
        contract::readiness(&health, &status, disk)?;
        let manifest = read(
            self.api
                .request(client, Method::GET, "/v1/weights/manifest")
                .send()
                .await?,
        )
        .await?;
        install.package.verify(&manifest)?;
        let pid = self.child.id().context("Child exited")?;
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
        ensure!(self.alive(), "Reader exited during verification");
        self.sample = contract::counters(&status);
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
        child,
        api,
        sample: json!({"enabled":true}),
    }
}

impl Worker {
    #[cfg(target_os = "macos")]
    pub(super) fn peak(&self) -> Option<u64> {
        let pid = self.child.id()?;
        let mut info = std::mem::MaybeUninit::<libc::rusage_info_v4>::uninit();
        // V4 fills this exact buffer on success. The child is held until wait.
        let rc = unsafe {
            libc::proc_pid_rusage(pid as i32, libc::RUSAGE_INFO_V4, info.as_mut_ptr().cast())
        };
        (rc == 0).then(|| unsafe { info.assume_init() }.ri_lifetime_max_phys_footprint)
    }
    #[cfg(not(target_os = "macos"))]
    pub(super) fn peak(&self) -> Option<u64> {
        None
    }
}
