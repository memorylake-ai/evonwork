use anyhow::{ensure, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    env,
    fs::{self, OpenOptions},
    io::{Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn token<const N: usize>() -> String {
    URL_SAFE_NO_PAD.encode(rand::random::<[u8; N]>())
}
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(&mut s, "{b:02x}").unwrap();
    }
    s
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
pub fn valid_secret(v: &str) -> bool {
    (16..=256).contains(&v.len()) && v.bytes().all(|b| b.is_ascii_graphic())
}
pub fn home() -> Result<PathBuf> {
    let root = env::var_os("EVONINFER_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|v| PathBuf::from(v).join(".evoninfer")))
        .context("Missing state directory")?;
    ensure!(root.is_absolute(), "Use an absolute state directory");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&root)?;
    let info = fs::symlink_metadata(&root)?;
    ensure!(
        info.is_dir() && private(&info),
        "Expected a private, owner-only directory"
    );
    Ok(root.canonicalize()?)
}
fn private(m: &fs::Metadata) -> bool {
    // getuid is a process property with no pointer arguments.
    m.uid() == unsafe { libc::getuid() } && m.mode() & 0o077 == 0
}
pub fn secret(root: &Path, name: &str) -> Result<String> {
    ensure!(
        matches!(name, "api.key" | "prefix.key" | "studio.key"),
        "Unknown key"
    );
    let path = root.join(name);
    if !path.try_exists()? {
        let mut draft = tempfile::NamedTempFile::new_in(root)?;
        writeln!(draft, "{}", token::<36>())?;
        draft.as_file().sync_all()?;
        if let Err(e) = draft.persist_noclobber(&path) {
            if e.error.kind() != std::io::ErrorKind::AlreadyExists {
                return Err(e.error.into());
            }
        }
    }
    read_secret(&path)
}

pub fn read_secret(path: &Path) -> Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    ensure!(
        private(&m) && m.is_file() && m.len() <= 512,
        "Invalid credential file permissions"
    );
    let mut s = String::new();
    file.take(513).read_to_string(&mut s)?;
    ensure!(
        s.len() <= 512 && valid_secret(s.trim()),
        "Invalid credential"
    );
    Ok(s.trim().to_owned())
}

pub struct Store(pub Connection);
impl Store {
    pub fn open(root: &Path) -> Result<Self> {
        let path = root.join("workspace.sqlite3");
        ensure!(!path.is_symlink(), "Invalid workspace file");
        let db = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::default() | rusqlite::OpenFlags::SQLITE_OPEN_NOFOLLOW,
        )?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.execute_batch(include_str!("schema.sql"))?;
        Ok(Self(db))
    }
    pub fn get(&self, key: &str, default: Value) -> Result<Value> {
        let row: Option<String> = self
            .0
            .query_row("SELECT value FROM settings WHERE key=?", [key], |r| {
                r.get(0)
            })
            .optional()?;
        match row {
            Some(v) => Ok(serde_json::from_str(&v)?),
            None => Ok(default),
        }
    }
    pub fn set(&self, key: &str, data: &Value) -> Result<()> {
        self.0.execute(
            "INSERT OR REPLACE INTO settings VALUES(?,?)",
            params![key, data.to_string()],
        )?;
        Ok(())
    }
    pub fn rows(&self, query: &str) -> Result<Vec<Value>> {
        let mut stmt = self.0.prepare(query)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        rows.map(|s| Ok(serde_json::from_str(&s?)?)).collect()
    }
    pub fn keys(&self) -> Result<Vec<Value>> {
        let mut q = self
            .0
            .prepare("SELECT id,name,created,last_used FROM api_keys ORDER BY created DESC,id")?;
        let rows=q.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?,"created":r.get::<_,i64>(2)?,"last_used":r.get::<_,Option<i64>>(3)?})))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
    pub fn issue(&self, name: &str) -> Result<Value> {
        let name = name.trim();
        ensure!(
            (1..=64).contains(&name.chars().count()) && !name.chars().any(char::is_control),
            "Invalid key name"
        );
        let id = format!("{:016x}", rand::random::<u64>());
        let key = format!("evk_{}", token::<32>());
        let created = now();
        let digest = Sha256::digest(key.as_bytes());
        let n = self.0.execute(
            "INSERT INTO api_keys SELECT ?,?,?,?,NULL WHERE (SELECT COUNT(*) FROM api_keys)<64",
            params![id, name, digest.as_slice(), created],
        )?;
        ensure!(n == 1, "Application key limit reached");
        Ok(json!({"id":id,"key":key,"name":name,"created":created}))
    }
    pub fn revoke(&self, key: &str) -> Result<bool> {
        Ok(self.0.execute("DELETE FROM api_keys WHERE id=?", [key])? == 1)
    }
}
