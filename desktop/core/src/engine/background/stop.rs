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
    }?;
    // The listener can close before the worker has been reaped. A clean
    // completion for the exact runtime is required before a replacement.
    if binding.service.get().is_some() && manager.interrupted() {
        Store::open(&binding.root)?.set("background_drained", &json!(binding.id))?;
    }
    Ok(())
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

// A cheap hint for the local console. The gateway cannot know which
// desktop controls its login job. Recheck under the lock before unloading.
pub(crate) fn matches_runtime(h: &Host, db: &Store, e: &Endpoint, id: &Value) -> bool {
    id.as_str().is_some_and(|v| !v.is_empty())
        && available(h, db, e)
        && db
            .get("background_enabled", Value::Null)
            .is_ok_and(|v| v == true)
        && db.get(RECORD, Value::Null).is_ok_and(|record| {
            record["runtime"] == *id
                && record["port"].as_u64().is_some_and(|port| {
                    (1..=65535).contains(&port) && e.url == format!("http://127.0.0.1:{port}/v1")
                })
        })
}

// Stop keeps the next-start preference. Unlike Disable, it must never
// remove an inactive job or make a decision from a stale runtime ID.
pub(in crate::engine) async fn desktop(
    h: &Arc<Host>,
    job: Arc<Job>,
    e: Endpoint,
    id: Value,
) -> Reply {
    let host = h.clone();
    let runtime = tokio::runtime::Handle::current();
    let result = h
        .db(move |db| {
            if !available(&host, &db, &e) {
                return Err(Fault(
                    StatusCode::FORBIDDEN,
                    "Select the local file-managed owner connection first",
                ));
            }
            let check = |db: &Store| {
                ensure!(
                    !host.engine.interrupted() && matches_runtime(&host, db, &e, &id),
                    startup::CHANGED
                );
                Ok(())
            };
            runtime
                .block_on(async {
                    let _lock = job.lock(false).await?;
                    retire(&job, &db, &e, &check).await
                })
                .map_err(control_error)?;
            ok(json!({"stopped":true}))
        })
        .await?;
    h.work.close().await;
    *h.engine.setup.lock().unwrap() = None;
    Ok(result)
}

pub(super) async fn replace(
    job: &Job,
    host: &Host,
    db: &Store,
    endpoint: &Endpoint,
    id: &Value,
    check: &impl Fn(&Store) -> Result<()>,
) -> Result<()> {
    host.engine.stage("Stopping the current background engine");
    retire(job, db, endpoint, check).await?;
    host.work.close().await;
    drained(db, id).await
}

pub(super) async fn drained(db: &Store, id: &Value) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(7), async {
        while db.get("background_drained", Value::Null)? != *id {
            tokio::time::sleep(Duration::from_millis(30)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .context("Reader cleanup unconfirmed")??;

    Ok(())
}

async fn retire(
    job: &Job,
    db: &Store,
    e: &Endpoint,
    check: &impl Fn(&Store) -> Result<()>,
) -> Result<()> {
    check(db)?;
    let status = job.status().await?;
    ensure!(status.pid.is_some(), startup::CHANGED);
    check(db)?;
    job.stop(db, &status, check).await?;
    let status = job.status().await?;
    ensure!(!status.loaded && !status.installed, "Stop not confirmed");
    wait_for_port(e).await
}

// Prove the listener was released without opening a connection, sending
// owner credentials or briefly accepting traffic on a test listener.
pub(super) async fn wait_for_port(e: &Endpoint) -> Result<()> {
    let port = reqwest::Url::parse(&e.url)?
        .port_or_known_default()
        .context("Missing port")?;
    let addr = (std::net::Ipv4Addr::LOCALHOST, port).into();
    timeout(Duration::from_secs(3), async {
        loop {
            let socket = tokio::net::TcpSocket::new_v4()?;
            socket.set_reuseaddr(true)?;
            match socket.bind(addr) {
                Ok(()) => return Ok(()),
                Err(err) if err.kind() == ErrorKind::AddrInUse => {
                    drop(socket);
                    tokio::time::sleep(Duration::from_millis(30)).await
                }
                Err(err) => return Err(err.into()),
            }
        }
    })
    .await?
}

#[tokio::test]
async fn port_confirmation_waits_for_the_listener_to_close() -> Result<()> {
    let socket = TcpListener::bind("127.0.0.1:0").await?;
    let e = Endpoint::new(
        &format!("http://{}/v1", socket.local_addr()?),
        token::<32>(),
    )?;
    let probe = wait_for_port(&e);
    tokio::pin!(probe);
    assert!(timeout(Duration::from_millis(90), &mut probe)
        .await
        .is_err());
    drop(socket);
    timeout(Duration::from_secs(1), probe).await??;
    Ok(())
}
