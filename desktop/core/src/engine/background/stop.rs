//! Temporary, process-local permission to unload an idle login service.
//! Never send the API key to a listener discovered via persisted settings.
use super::*;
use std::os::unix::fs::PermissionsExt;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{UnixListener, UnixStream},
    time::timeout,
};

const PROBE: u8 = 3;
const PAUSE: u8 = 4;
const READY: u8 = 1;
const COMMIT: u8 = 2;
const HANDSHAKE: Duration = Duration::from_secs(2);
// Two inspections and one bootout each have a 12 second deadline.
const HOLD: Duration = Duration::from_secs(45);
const RECORD: &str = "background_runtime";

// Do not drop a pending launch on stop. Its cancellation branch is
// responsible for waiting for a child that may already have spawned.
pub(in crate::engine) async fn supervise(
    binding: &service::Binding,
    manager: &Manager,
    work: impl std::future::Future<Output = Result<()>>,
) -> Result<()> {
    tokio::pin!(work);
    tokio::select! {
        biased;
        stop=control(binding)=>{
            manager.interrupt();
            work.await?;
            stop
        }
        result=&mut work=>result
    }
}

async fn control(s: &service::Binding) -> Result<()> {
    // Keep the path short even for long workspace paths on macOS.
    let directory = tempfile::Builder::new()
        .prefix("evon-stop-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let path = directory.path().join("control");
    let listener = UnixListener::bind(&path)?;
    let descriptor = json!({"pid":std::process::id(),"port":s.port,"runtime":s.id,
        "socket":path,"ticket":token::<32>()});
    let expected = serde_json::to_vec(&descriptor)?;
    Store::open(&s.root)?.set(RECORD, &descriptor)?;
    loop {
        let (mut stream, _) = listener.accept().await?;
        let request = async {
            ensure!(
                stream.peer_cred()?.uid() == unsafe { libc::getuid() },
                "Different user"
            );
            let operation = stream.read_u8().await?;
            ensure!(
                matches!(operation, PROBE | PAUSE),
                "Unknown control request"
            );
            ensure!(
                usize::from(stream.read_u16().await?) == expected.len(),
                "Invalid descriptor length"
            );
            let mut bytes = vec![0; expected.len()];
            stream.read_exact(&mut bytes).await?;
            ensure!(bytes == expected, "Changed service");
            let owner = state::read_secret(&s.root.join("api.key"))?;
            ensure!(equal(&owner, &s.owner.lock().unwrap()), "Changed owner");
            Ok::<_, anyhow::Error>(operation)
        };
        let Ok(Ok(operation)) = timeout(HANDSHAKE, request).await else {
            continue;
        };
        if operation == PROBE {
            // Never pause admission just to observe launch readiness. A socket
            // exists throughout verification, before a reader is ready.
            let ready = s
                .service
                .get()
                .and_then(|weak| weak.upgrade())
                .is_some_and(|service| {
                    service
                        .worker
                        .try_lock()
                        .is_ok_and(|mut worker| !worker.guard.blocked() && worker.alive())
                });
            let _ = stream.write_u8(u8::from(ready)).await;
            continue;
        }
        // pause() checks active and queued tickets under the same lock that
        // admits the next one. No polling gap and no extra I/O per request.
        if !s.gate.pause() {
            let _ = stream.write_u8(0).await;
            continue;
        }
        let decision = async {
            stream.write_u8(READY).await?;
            stream.read_u8().await
        };
        if matches!(timeout(HOLD, decision).await, Ok(Ok(COMMIT))) {
            return Ok(());
        }
        // The controller disconnected, timed out or failed to unload.
        s.gate.resume();
    }
}

pub(super) struct Permission {
    stream: UnixStream,
    descriptor: Value,
    url: String,
}
impl Permission {
    pub(super) async fn request(db: &Store, pid: u32) -> Result<Self> {
        let (permit, ready) = Self::exchange(db, pid, PAUSE).await?;
        ensure!(ready, startup::ACTIVE);
        Ok(permit)
    }
    pub(super) async fn ready(db: &Store, pid: u32, runtime: &str) -> Result<bool> {
        let (reply, ready) = Self::exchange(db, pid, PROBE).await?;
        ensure!(
            reply.descriptor["runtime"] == runtime
                && db.get(RECORD, Value::Null)? == reply.descriptor,
            startup::CHANGED
        );
        Ok(ready)
    }
    async fn exchange(db: &Store, pid: u32, operation: u8) -> Result<(Self, bool)> {
        let descriptor = db.get(RECORD, Value::Null)?;
        let port = descriptor["port"].as_u64().context("Missing login port")?;
        let url = settings::local_endpoint(db)?;
        ensure!(
            descriptor["pid"] == pid
                && pid > 0
                && (1..=65535).contains(&port)
                && url == format!("http://127.0.0.1:{port}/v1"),
            "Changed login service"
        );
        let path = Path::new(
            descriptor["socket"]
                .as_str()
                .context("Missing control path")?,
        );
        let parent = path.parent().context("Missing control directory")?;
        ensure!(
            parent.parent() == Some(Path::new("/tmp"))
                && parent
                    .file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("evon-stop-"))
                && path.file_name().is_some_and(|n| n == "control"),
            "Unexpected control path"
        );
        let bytes = serde_json::to_vec(&descriptor)?;
        let (stream, ready) = timeout(HANDSHAKE, async {
            let mut stream = UnixStream::connect(path).await?;
            let peer = stream.peer_cred()?;
            ensure!(
                peer.uid() == unsafe { libc::getuid() } && peer.pid() == Some(pid.try_into()?),
                "Unexpected login process"
            );
            stream.write_u8(operation).await?;
            stream.write_u16(bytes.len().try_into()?).await?;
            stream.write_all(&bytes).await?;
            let response = stream.read_u8().await?;
            ensure!(matches!(response, 0 | READY), "Unexpected service response");
            Ok::<_, anyhow::Error>((stream, response == READY))
        })
        .await??;
        Ok((
            Self {
                stream,
                descriptor,
                url,
            },
            ready,
        ))
    }

    pub(super) fn check(&self, db: &Store) -> Result<()> {
        ensure!(
            db.get(RECORD, Value::Null)? == self.descriptor
                && settings::local_endpoint(db)? == self.url,
            "Login service changed"
        );
        let mut b = [0];
        ensure!(
            matches!(self.stream.try_read(&mut b),Err(e) if e.kind()==ErrorKind::WouldBlock),
            "Stop permission expired"
        );
        Ok(())
    }

    pub(super) async fn commit(mut self) {
        // launchd may already have delivered SIGTERM and closed the socket.
        let _ = timeout(HANDSHAKE, self.stream.write_u8(COMMIT)).await;
    }
}
