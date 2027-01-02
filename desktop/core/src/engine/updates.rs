//! Stable LTS discovery and inert staging. Never run or extract the downloaded archive.
use super::{contract::TAG, download::private_dir, install::hash};
use crate::*;
use reqwest::{redirect::Policy, Client};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};
use tokio::{io::AsyncWriteExt, task::JoinHandle};

const LIMIT: u64 = 128 << 20;
const LIST: &str = "https://api.github.com/repos/flyinweb/evonmaxinfer/releases";
const FILES: &str = "https://github.com/flyinweb/evonmaxinfer/releases/download";

pub(crate) fn status(db: &Store, available: bool) -> Result<Value> {
    Ok(json!({
        "tag": TAG,
        "available": available,
        "enabled": db.get("engine_lts_auto",json!(true))? == true,
        "state": db.get("engine_lts_check",json!("pending"))?,
        "candidate": db.get("engine_lts_staged",Value::Null)?
    }))
}

#[derive(Clone)]
struct Source {
    list: String,
    files: String,
}

#[derive(Default)]
pub(crate) struct Updates {
    source: Option<Source>,
    task: Mutex<Option<JoinHandle<()>>>,
}
impl Updates {
    pub fn new(desktop: bool) -> Self {
        let packaged = cfg!(feature = "packaged-updates")
            && desktop
            && crate::host_path()
                .is_ok_and(|p| p.ends_with("Contents/Resources/evoninfer-client-host"));
        Self {
            source: packaged.then(|| Source {
                list: LIST.into(),
                files: FILES.into(),
            }),
            ..Default::default()
        }
    }
    pub fn available(&self) -> bool {
        self.source.is_some()
    }

    // Serialize preference changes with launch. Do not wait for a network request.
    pub fn configure(
        &self,
        db: &Store,
        root: &Path,
        url: &str,
        preference: Option<bool>,
    ) -> Result<()> {
        let mut task = self.task.lock().unwrap();
        if settings::local_endpoint(db)? != url {
            return Ok(());
        }
        if let Some(v) = preference {
            db.set("engine_lts_auto", &json!(v))?;
        }
        if db.get("engine_lts_auto", json!(true))? != true {
            if let Some(job) = task.take() {
                job.abort();
            }
            return Ok(());
        }
        let Some(source) = self.source.clone() else {
            return Ok(());
        };
        let checked = db
            .get("engine_lts_checked_at", json!(0))?
            .as_i64()
            .unwrap_or_default();
        if (0..86400).contains(&(state::now() / 1000).saturating_sub(checked))
            || task.as_ref().is_some_and(|j| !j.is_finished())
        {
            return Ok(());
        }
        let root = root.to_owned();
        *task = Some(tokio::spawn(async move {
            let result = source.stage(&root).await;
            let _ = tokio::task::spawn_blocking(move || publish(&root, result)).await;
        }));
        Ok(())
    }
}

type Version = [u64; 3];
fn version(tag: &str) -> Option<Version> {
    let mut parts = tag.strip_prefix('v')?.strip_suffix("-lts")?.split('.');
    let v: Version = [
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
        parts.next()?.parse().ok()?,
    ];
    (tag == format!("v{}.{}.{}-lts", v[0], v[1], v[2])).then_some(v)
}
fn name(tag: &str) -> String {
    format!("evonmaxinfer-{tag}-aarch64-apple-darwin.tar.gz")
}

struct Archive {
    tag: String,
    draft: Option<tempfile::TempPath>,
}

impl Source {
    async fn discover(&self, client: &Client) -> Result<Option<(String, String)>> {
        let pinned = version(TAG).context("Invalid pin")?;
        let mut latest = None;
        let mut duplicate = false;
        for page in 1..=100 {
            let response = client
                .get(&self.list)
                .query(&[("per_page", 100), ("page", page)])
                .timeout(Duration::from_secs(15))
                .send()
                .await?;
            ensure!(response.status() == 200, "Release listing failed");
            let data = upstream::bounded(response).await?;
            let rows = data.as_array().context("Invalid release list")?;
            ensure!(rows.len() <= 100, "Oversized release page");
            for row in rows {
                if row["draft"] != false || row["prerelease"] != false {
                    continue;
                }
                let Some(v) = row["tag_name"].as_str().and_then(version) else {
                    continue;
                };
                if v > pinned && latest.as_ref().is_none_or(|(best, _)| v > *best) {
                    latest = Some((v, row.clone()));
                    duplicate = false;
                } else if latest.as_ref().is_some_and(|(best, _)| v == *best) {
                    duplicate = true;
                }
            }
            if rows.len() == 100 {
                continue;
            }
            let Some((_, row)) = latest else {
                return Ok(None);
            };
            ensure!(!duplicate, "Ambiguous latest LTS release");
            let tag = row["tag_name"].as_str().unwrap();
            let file = name(tag);
            let mut matches = row["assets"]
                .as_array()
                .context("No LTS assets")?
                .iter()
                .filter(|a| a["name"] == file);
            let digest = matches
                .next()
                .and_then(|a| a["digest"].as_str())
                .and_then(|s| s.strip_prefix("sha256:"))
                .context("Missing digest")?;
            ensure!(
                matches.next().is_none()
                    && digest.len() == 64
                    && digest
                        .bytes()
                        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()),
                "Invalid LTS asset"
            );
            return Ok(Some((tag.to_owned(), digest.to_owned())));
        }
        anyhow::bail!("Incomplete release listing")
    }

    async fn stage(&self, root: &Path) -> Result<Option<Archive>> {
        let client = Client::builder()
            .no_proxy()
            .user_agent("EvonWork")
            .referer(false)
            .redirect(Policy::custom(|p| {
                let u = p.url();
                if p.previous().len() < 5
                    && u.scheme() == "https"
                    && u.username().is_empty()
                    && u.password().is_none()
                    && u.port().is_none()
                    && u.host_str().is_some_and(|host| {
                        host == "github.com" || host.ends_with(".githubusercontent.com")
                    })
                {
                    p.follow()
                } else {
                    p.stop()
                }
            }))
            .build()?;
        let Some((tag, expected)) = self.discover(&client).await? else {
            return Ok(None);
        };
        let dir = root.join("engine-downloads");
        private_dir(&dir)?;
        let file = name(&tag);
        let target = dir.join(&file);
        let digest = expected.clone();
        if tokio::task::spawn_blocking(move || cached(&target, &digest)).await?? {
            return Ok(Some(Archive { tag, draft: None }));
        }
        let mut response = client
            .get(format!("{}/{tag}/{file}", self.files))
            .timeout(Duration::from_secs(60))
            .send()
            .await?;
        ensure!(
            response.status() == 200 && response.content_length().is_none_or(|n| n <= LIMIT),
            "Invalid LTS archive"
        );
        let (file, draft) = tempfile::NamedTempFile::new_in(dir)?.into_parts();
        let mut writer = tokio::fs::File::from_std(file);
        let mut hash = Sha256::new();
        let mut size = 0;
        while let Some(chunk) = response.chunk().await? {
            size += chunk.len() as u64;
            ensure!(size <= LIMIT, "Archive too large");
            hash.update(&chunk);
            writer.write_all(&chunk).await?;
        }
        ensure!(
            size > 0 && state::hex(&hash.finalize()) == expected,
            "Archive digest mismatch"
        );
        writer.flush().await?;
        writer.sync_all().await?;
        Ok(Some(Archive {
            tag,
            draft: Some(draft),
        }))
    }
}
fn cached(path: &Path, digest: &str) -> Result<bool> {
    if !path.try_exists()? {
        return Ok(false);
    }
    let mut file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        m.is_file() && m.nlink() == 1 && m.mode() & 0o177 == 0,
        "Unsafe cached archive"
    );
    Ok((1..=LIMIT).contains(&m.len()) && hash(&mut file)? == digest)
}

fn publish(root: &Path, result: Result<Option<Archive>>) -> Result<()> {
    let db = Store::open(root)?;
    let tx = rusqlite::Transaction::new_unchecked(&db.0, rusqlite::TransactionBehavior::Immediate)?;
    // Disabling downloads wins even if a completed request was queued for publication.
    if db.get("engine_lts_auto", json!(true))? != true {
        return Ok(());
    }
    let (state, tag) = match result {
        Ok(Some(Archive { tag, draft })) => {
            if let Some(path) = draft {
                path.persist(root.join("engine-downloads").join(name(&tag)))?;
            }
            ("ready", Some(tag))
        }
        Ok(None) => ("current", None),
        Err(_) => ("unavailable", None),
    };
    if state != "unavailable" {
        db.set("engine_lts_checked_at", &json!(state::now() / 1000))?;
    }
    db.set("engine_lts_staged", &json!(tag))?;
    db.set("engine_lts_check", &json!(state))?;
    tx.commit()?;
    Ok(())
}

#[cfg(test)]
mod tests;
