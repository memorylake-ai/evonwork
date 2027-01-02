//! Only reviewed IQ1 shards enter the private staging directory. Never replace
//! an existing installation, or trust a partial file merely because it exists.
use super::{
    contract::{Package, RELEASE},
    install::Installation,
};
use crate::*;
use reqwest::{header, redirect::Policy, Client};
use std::{
    fs::{self, File, OpenOptions},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::Path,
};
use tokio::io::AsyncWriteExt;

const PART: u64 = 512 << 20;
const BLOCK: u64 = 8 << 20;
pub(super) fn stage(root: &Path, p: &Package) -> PathBuf {
    root.join("models/evon-weights")
        .join(format!(
            ".incoming-{}",
            p.entry["revision"].as_str().unwrap()
        ))
        .join(RELEASE)
}
pub(super) fn private_dir(path: &Path) -> Result<()> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(e.into()),
    }
    let m = path.symlink_metadata()?;
    // getuid has no pointer arguments.
    ensure!(
        m.is_dir() && m.uid() == unsafe { libc::getuid() } && m.mode() & 0o077 == 0,
        "Private directory required"
    );
    Ok(())
}
pub(super) fn partial(path: &Path, size: u64) -> u64 {
    path.symlink_metadata()
        .ok()
        .filter(|m| m.is_file() && m.nlink() == 1 && m.len() <= size)
        .map(|m| m.len())
        .unwrap_or(0)
}
pub(super) fn private_file(path: &Path) -> Result<File> {
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    // getuid has no pointer arguments.
    ensure!(
        m.is_file()
            && m.nlink() == 1
            && m.uid() == unsafe { libc::getuid() }
            && m.mode() & 0o077 == 0,
        "Unsafe staging file"
    );
    Ok(file)
}
struct Sources {
    client: Client,
    hub: String,
    mirror: String,
}
impl Sources {
    fn reviewed(p: &Package) -> Result<Self> {
        let policy = Policy::custom(|attempt| {
            let u = attempt.url();
            let allowed = u.host_str().is_some_and(|host| {
                [
                    "huggingface.co",
                    "hf.co",
                    "github.com",
                    "githubusercontent.com",
                ]
                .iter()
                .any(|d| host == *d || host.ends_with(&format!(".{d}")))
            });
            if allowed
                && u.scheme() == "https"
                && u.username().is_empty()
                && u.password().is_none()
                && u.port().is_none()
                && attempt.previous().len() < 8
            {
                attempt.follow()
            } else {
                attempt.stop()
            }
        });
        Ok(Self {
            client: Client::builder()
                .redirect(policy)
                .referer(false)
                .connect_timeout(Duration::from_secs(12))
                .read_timeout(Duration::from_secs(30))
                .build()?,
            hub: format!(
                "https://huggingface.co/flyinweb/evoninfer-weights/resolve/{}",
                p.entry["revision"].as_str().context("Missing revision")?
            ),
            mirror: format!(
                "https://github.com/memorylake-ai/evoninfer-weights/releases/download/{RELEASE}"
            ),
        })
    }
    async fn read(&self, url: &str, offset: u64, count: u64, total: u64) -> Result<Vec<u8>> {
        let last = offset + count - 1;
        let mut response = self
            .client
            .get(url)
            .header(header::ACCEPT_ENCODING, "identity")
            .header(header::RANGE, format!("bytes={offset}-{last}"))
            .send()
            .await?;
        ensure!(
            response.status() == StatusCode::PARTIAL_CONTENT
                && response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .is_some_and(|v| v == &format!("bytes {offset}-{last}/{total}"))
                && response.content_length().is_none_or(|n| n == count),
            "Wrong range response"
        );
        let mut bytes = Vec::with_capacity(count as usize);
        while let Some(part) = response.chunk().await? {
            ensure!(
                bytes.len() + part.len() <= count as usize,
                "Oversized response"
            );
            bytes.extend_from_slice(&part)
        }
        ensure!(bytes.len() == count as usize, "Truncated response");
        Ok(bytes)
    }
    async fn fetch(
        &self,
        name: &str,
        offset: u64,
        total: u64,
        mirror: &mut bool,
    ) -> Result<Vec<u8>> {
        let index = offset / PART;
        let base = index * PART;
        let count = BLOCK.min(total - offset).min(PART - offset % PART);
        if !*mirror {
            if let Ok(bytes) = self
                .read(&format!("{}/{name}", self.hub), offset, count, total)
                .await
            {
                return Ok(bytes);
            }
            *mirror = true;
        }
        self.read(
            &format!("{}/{name}.part{:03}", self.mirror, index + 1),
            offset - base,
            count,
            PART.min(total - base),
        )
        .await
    }
}

pub(super) type Meter = Arc<Mutex<Value>>;
pub(super) fn meter(p: &Package) -> Meter {
    let files:Vec<_>=p.files.iter().map(|(name,n,_)|json!({"path":name,"package":RELEASE,"size":n,"done":0,"stage":"Waiting"})).collect();
    Arc::new(Mutex::new(json!({"files":files,"connections":0})))
}
pub(super) async fn prepare(root: &Path, p: Package, approved: u64, progress: Meter) -> Result<()> {
    let sources = Sources::reviewed(&p)?;
    run(root, p, approved, progress, sources).await
}
async fn run(
    root: &Path,
    p: Package,
    approved: u64,
    progress: Meter,
    sources: Sources,
) -> Result<()> {
    let models = root.join("models");
    let parent = models.join("evon-weights");
    let target = parent.join(RELEASE);
    let dir = stage(root, &p);
    for d in [&models, &parent] {
        private_dir(d)?
    }
    let existing = target.try_exists()?;
    if !existing {
        private_dir(dir.parent().unwrap())?;
        private_dir(&dir)?;
        let needed: u64 = p
            .files
            .iter()
            .map(|(name, n, _)| n - partial(&dir.join(name), *n))
            .sum();
        ensure!(needed <= approved, "Review additional download size");
        let start = Instant::now();
        let mut received = 0;
        for (i, (name, n, _)) in p.files.iter().enumerate() {
            let path = dir.join(name);
            let raw = private_file(&path)?;
            let mut offset = raw.metadata()?.len();
            ensure!(offset <= *n, "Oversized partial file");
            let mut file = tokio::fs::File::from_std(raw);
            let mut mirror = false;
            while offset < *n {
                {
                    let mut m = progress.lock().unwrap();
                    m["connections"] = json!(1);
                    m["files"][i]["stage"] = json!("Downloading");
                    m["files"][i]["done"] = json!(offset);
                    m["files"][i]["connections"] = json!(1);
                }
                let bytes = sources.fetch(name, offset, *n, &mut mirror).await?;
                received += bytes.len() as u64;
                ensure!(received <= approved, "Approval exceeded");
                file.write_all(&bytes).await?;
                file.flush().await?;
                offset += bytes.len() as u64;
                let rate = received as f64 / start.elapsed().as_secs_f64().max(0.001);
                let mut m = progress.lock().unwrap();
                m["bytes_per_second"] = json!(rate as u64);
                m["seconds_left"] =
                    json!(((needed.saturating_sub(received)) as f64 / rate).ceil() as u64);
            }
            file.sync_all().await?;
            let mut m = progress.lock().unwrap();
            m["files"][i]["done"] = json!(n);
            m["files"][i]["connections"] = json!(0);
            m["files"][i]["stage"] = json!("Downloaded");
        }
        let marker = dir.join("evon-iq1.json");
        let mut file = private_file(&marker)?;
        file.set_len(0)?;
        file.write_all(&p.marker)?;
        file.sync_all()?;
    }
    {
        let mut m = progress.lock().unwrap();
        m["connections"] = json!(0);
        for f in m["files"].as_array_mut().unwrap() {
            f["stage"] = json!("Verifying");
            f["local"] = json!(true);
            f["done"] = f["size"].clone();
        }
    }
    let path = if existing {
        target.clone()
    } else {
        dir.clone()
    };
    // A cancelled blocking verifier may finish reading, but only the waiting
    // async owner is permitted to publish the verified directory.
    use std::sync::atomic::{AtomicBool, Ordering};
    struct Cancel(Arc<AtomicBool>);
    impl Drop for Cancel {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }
    let flag = Arc::new(AtomicBool::new(false));
    let _guard = Cancel(flag.clone());
    let checked = tokio::task::spawn_blocking(move || {
        Installation::check(path, p, &|| flag.load(Ordering::Acquire), !existing)
    })
    .await??;
    if !existing {
        let lock = File::open(&parent)?;
        lock.try_lock()?;
        checked.unchanged()?;
        ensure!(
            target.symlink_metadata().is_err() && !target.try_exists()?,
            "Installation already exists"
        );
        fs::rename(&dir, &target)?;
        lock.sync_all()?;
    }
    let mut m = progress.lock().unwrap();
    for f in m["files"].as_array_mut().unwrap() {
        f["stage"] = json!("Verified")
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    fn package() -> Package {
        let mut p = Package::load().unwrap();
        for (i, (_, n, d)) in p.files.iter_mut().enumerate() {
            *n = if i == 0 { BLOCK + 4 } else { 7 };
            *d = state::hex(&Sha256::digest(vec![i as u8; *n as usize]));
        }
        p
    }
    async fn server(f: impl Fn(Request) -> Response + Clone + Send + Sync + 'static) -> Sources {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new().fallback(move |req: Request| {
            let r = f(req);
            async move { r }
        });
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        Sources {
            client: Client::builder().no_proxy().build().unwrap(),
            hub: format!("{url}/hub"),
            mirror: format!("{url}/mirror"),
        }
    }
    fn range(req: &Request) -> (u64, u64) {
        let value = req.headers()[header::RANGE]
            .to_str()
            .unwrap()
            .strip_prefix("bytes=")
            .unwrap();
        let (a, b) = value.split_once('-').unwrap();
        (a.parse().unwrap(), b.parse().unwrap())
    }
    fn response(req: Request) -> Response {
        let (a, b) = range(&req);
        let first = req.uri().path().contains("00001-of");
        let n = if first { BLOCK + 4 } else { 7 };
        Response::builder()
            .status(206)
            .header(header::CONTENT_RANGE, format!("bytes {a}-{b}/{n}"))
            .body(Body::from(vec![u8::from(!first); (b - a + 1) as usize]))
            .unwrap()
    }
    #[tokio::test]
    async fn interrupted_ranges_resume_and_publish_only_verified_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = stage(root, &package());
        let installed = root.join("models/evon-weights").join(RELEASE);
        let source = server(|req| {
            if range(&req).0 > 0 {
                StatusCode::SERVICE_UNAVAILABLE.into_response()
            } else {
                response(req)
            }
        })
        .await;
        assert!(run(root, package(), BLOCK + 11, meter(&package()), source)
            .await
            .is_err());
        assert!(!installed.exists());
        let first = dir.join(&package().files[0].0);
        assert_eq!(first.metadata().unwrap().len(), BLOCK);
        let requests = Arc::new(Mutex::new(vec![]));
        let log = requests.clone();
        let source = server(move |req| {
            log.lock().unwrap().push(range(&req));
            response(req)
        })
        .await;
        run(root, package(), 11, meter(&package()), source)
            .await
            .unwrap();
        assert_eq!(*requests.lock().unwrap(), vec![(BLOCK, BLOCK + 3), (0, 6)]);
        assert!(!dir.exists());
        Installation::open(installed.clone(), package()).unwrap();
        // Existing installations are immutable, even when corrupt.
        let file = installed.join(&package().files[1].0);
        fs::write(&file, b"corrupt").unwrap();
        assert!(run(
            root,
            package(),
            0,
            meter(&package()),
            server(response).await
        )
        .await
        .is_err());
        assert_eq!(fs::read(file).unwrap(), b"corrupt");
    }
    #[tokio::test]
    async fn reject_corrupt_partial_and_ask_before_downloading_more() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = stage(root, &package());
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&dir)
            .unwrap();
        let first = dir.join(&package().files[0].0);
        let second = dir.join(&package().files[1].0);
        private_file(&first).unwrap().write_all(b"x").unwrap();
        assert!(run(
            root,
            package(),
            BLOCK + 10,
            meter(&package()),
            server(response).await
        )
        .await
        .is_err());
        assert!(!first.exists());
        assert_eq!(fs::read(&second).unwrap(), vec![1u8; 7]);
        assert!(run(
            root,
            package(),
            11,
            meter(&package()),
            server(response).await
        )
        .await
        .is_err());
        assert!(!first.exists());
        assert!(!root.join("models/evon-weights").join(RELEASE).exists());
    }
    #[tokio::test]
    async fn mirror_uses_relative_offsets_and_rejects_mismatched_ranges() {
        let s = server(|req| {
            if req.uri().path() == "/mirror/model.gguf.part002" && range(&req) == (2, 5) {
                return Response::builder()
                    .status(206)
                    .header(header::CONTENT_RANGE, "bytes 2-5/6")
                    .body(Body::from("good"))
                    .unwrap();
            }
            Response::builder()
                .status(206)
                .header(header::CONTENT_RANGE, "bytes 0-3/6")
                .body(Body::from("oops"))
                .unwrap()
        })
        .await;
        let mut mirror = false;
        assert_eq!(
            s.fetch("model.gguf", PART + 2, PART + 6, &mut mirror)
                .await
                .unwrap(),
            b"good"
        );
        assert!(mirror);
        assert!(s
            .fetch("bad.gguf", PART + 2, PART + 6, &mut mirror)
            .await
            .is_err());
    }
}
