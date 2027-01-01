//! Each library owns its sessions and memory. It cannot supply executable plugins.
use crate::*;
use std::{
    fs,
    os::unix::fs::{symlink, DirBuilderExt, MetadataExt},
    path::Path,
    process::Stdio,
};
use tokio::process::Command;
use tokio::time::timeout;

#[derive(Clone)]
pub struct Library {
    pub id: String,
    pub home: PathBuf,
    pub data: PathBuf,
    pub default: PathBuf,
}
impl Library {
    pub fn local(root: &Path) -> Self {
        let home = root.join("work/harness");
        Self {
            id: String::new(),
            data: home.clone(),
            home,
            default: root.join("work/workspace"),
        }
    }
    pub async fn load(root: &Path) -> Result<Self> {
        let db = Store::open(root)?;
        let key = db.get("work_library", json!(""))?;
        let id = key.as_str().context("Invalid chat library")?;
        if id.is_empty() {
            return Ok(Self::local(root));
        }
        ensure!(
            id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "Invalid chat library"
        );
        let list = db.get("work_libraries", json!([]))?;
        let data = validate(&list, id).await?;
        let home = root.join("work").join(format!("harness-{id}"));
        private(&home)?;
        for name in ["sessions", "storages"] {
            let link = home.join(name);
            if !link.is_symlink() {
                symlink(data.join(name), &link)?;
            }
            ensure!(
                link.canonicalize()? == data.join(name),
                "Chat location changed"
            );
        }
        Ok(Self {
            id: id.to_owned(),
            home,
            data,
            default: root.join("work/workspace"),
        })
    }
}
fn check(path: &Path) -> Result<()> {
    let m = path.symlink_metadata()?;
    // getuid only reads the process identity.
    ensure!(
        m.is_dir() && m.uid() == unsafe { libc::getuid() } && m.mode() & 0o077 == 0,
        "Use a private library"
    );
    Ok(())
}
fn private(path: &Path) -> Result<()> {
    if !path.try_exists()? {
        fs::DirBuilder::new().mode(0o700).create(path)?;
    }
    check(path)
}
async fn invoke(mut cmd: Command) -> Result<Vec<u8>> {
    let out = timeout(
        Duration::from_secs(4),
        cmd.kill_on_drop(true).stdin(Stdio::null()).output(),
    )
    .await??;
    ensure!(out.status.success(), "Volume unavailable");
    Ok(out.stdout)
}
async fn volume(path: &Path) -> Result<bool> {
    let mut df = Command::new("/bin/df");
    df.arg("-P").arg(path);
    let data = String::from_utf8(invoke(df).await?)?;
    let dev = data
        .lines()
        .last()
        .and_then(|s| s.split_whitespace().next())
        .filter(|s| s.starts_with("/dev/disk"))
        .context("Local drive required")?;
    let mut disk = Command::new("/usr/sbin/diskutil");
    disk.args(["info", "-plist", dev]);
    let xml = String::from_utf8(invoke(disk).await?)?;
    ensure!(
        xml.contains("<plist") && xml.contains("</plist>"),
        "Cannot inspect volume"
    );
    Ok(["FileVault", "EncryptionThisVolumeProper"].iter().any(|k| {
        xml.split_once(&format!("<key>{k}</key>"))
            .is_some_and(|(_, rest)| rest.trim_start().starts_with("<true/>"))
    }))
}
async fn validate(list: &Value, key: &str) -> Result<PathBuf> {
    let entry = list
        .as_array()
        .and_then(|l| l.iter().find(|v| v["id"] == key))
        .context("Unknown library")?;
    let path = PathBuf::from(entry["path"].as_str().context("Missing library path")?);
    ensure!(
        path.is_absolute() && path.canonicalize()? == path,
        "Chat location changed"
    );
    check(&path)?;
    check(&path.join("sessions"))?;
    check(&path.join("storages"))?;
    if entry["encrypted"]
        .as_bool()
        .context("Invalid storage preferences")?
    {
        ensure!(volume(&path).await?, "Unlock the encrypted chat volume");
    }
    Ok(path)
}
pub async fn choose() -> Result<Option<PathBuf>> {
    let mut cmd = Command::new("/usr/bin/osascript");
    cmd.args([
        "-e",
        r#"POSIX path of (choose folder with prompt "Choose a folder for EvonWork")"#,
    ]);
    let out = timeout(
        Duration::from_secs(120),
        cmd.stdin(Stdio::null()).kill_on_drop(true).output(),
    )
    .await??;
    if !out.status.success() && String::from_utf8_lossy(&out.stderr).contains("(-128)") {
        return Ok(None);
    }
    ensure!(out.status.success(), "Folder selection unavailable");
    let path = PathBuf::from(String::from_utf8(out.stdout)?.trim_end_matches('\n'));
    ensure!(path.is_absolute() && path.is_dir(), "Invalid folder");
    Ok(Some(path.canonicalize()?))
}
pub async fn configure(root: &Path, active: Option<String>, v: Value) -> Result<Value> {
    let mut db = Store::open(root)?;
    let mut list = db.get("work_libraries", json!([]))?;
    let old = db.get("work_library", json!(""))?;
    let entries = list.as_array_mut().context("Invalid library list")?;
    let mut selected = old
        .as_str()
        .context("Invalid library selection")?
        .to_owned();
    match v["action"].as_str().unwrap_or("status") {
        "choose" => {
            let encrypted = v
                .get("encrypted")
                .map_or(Some(false), Value::as_bool)
                .context("Invalid disk policy")?;
            if let Some(parent) = choose().await? {
                ensure!(
                    entries.len() < 32 && !parent.starts_with(root.join("work")),
                    "Select a separate volume"
                );
                ensure!(
                    volume(&parent).await? || !encrypted,
                    "Select an encrypted volume"
                );
                selected = format!("{:032x}", rand::random::<u128>());
                let dir = parent.join(format!("EvonWork Chats {}", &selected[..8]));
                for p in [&dir, &dir.join("sessions"), &dir.join("storages")] {
                    fs::DirBuilder::new().mode(0o700).create(p)?;
                    check(p)?;
                }
                entries.push(json!({"id":selected,"path":dir,"encrypted":encrypted}));
                let tx =
                    db.0.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
                tx.execute("INSERT OR REPLACE INTO settings(key,value) VALUES('work_libraries',?),('work_library',?)",rusqlite::params![list.to_string(),json!(selected).to_string()])?;
                tx.commit()?;
            }
        }
        "select" => {
            let id = v["id"].as_str().context("Invalid library")?;
            if !id.is_empty() {
                validate(&list, id).await?;
            }
            selected = id.to_owned();
            db.set("work_library", &json!(selected))?;
        }
        "status" => {}
        _ => anyhow::bail!("Invalid storage command"),
    }
    let mut items = vec![json!({"id":"","path":root.join("work/harness"),"encrypted":false})];
    items.extend(list.as_array().unwrap().iter().cloned());
    let location = items
        .iter()
        .find(|n| n["id"] == selected)
        .and_then(|n| n["path"].as_str())
        .map(Path::new)
        .context("Missing library")?;
    let protected = volume(if selected.is_empty() { root } else { location })
        .await
        .ok();
    Ok(
        json!({"selected":selected,"active":active.unwrap_or_else(||old.as_str().unwrap().into()),"items":items,"mac":cfg!(target_os="macos"),"protected":protected}),
    )
}
