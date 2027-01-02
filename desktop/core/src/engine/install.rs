use super::contract::{Package, RELEASE};
use crate::*;
use sha2::{Digest, Sha256};
use std::{
    fs::{File, Metadata, OpenOptions},
    io::Read,
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
};

pub(super) const MARKER: &str = "evon-iq1.json";
type Id = (u64, u64);
fn id(m: &Metadata) -> Id {
    (m.dev(), m.ino())
}
fn stamp(m: &Metadata) -> (Id, u64, i64, i64, i64, i64) {
    (
        id(m),
        m.len(),
        m.mtime(),
        m.mtime_nsec(),
        m.ctime(),
        m.ctime_nsec(),
    )
}
pub fn hash(file: &mut File) -> Result<String> {
    cancellable_hash(file, &|| false)
}
fn cancellable_hash(file: &mut File, cancelled: &dyn Fn() -> bool) -> Result<String> {
    let mut digest = Sha256::new();
    let mut block = vec![0; 1024 * 1024];
    loop {
        ensure!(!cancelled(), "Verification cancelled");
        let n = file.read(&mut block)?;
        if n == 0 {
            break;
        }
        digest.update(&block[..n]);
    }
    Ok(state::hex(&digest.finalize()))
}
fn directory(path: &Path) -> Result<File> {
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?)
}
pub struct Installation {
    pub path: PathBuf,
    parent: File,
    folder: File,
    initial: Metadata,
    files: Vec<(File, PathBuf, Metadata)>,
    pub package: Package,
}
impl Installation {
    pub fn open(path: PathBuf, package: Package) -> Result<Self> {
        Self::check(path, package, &|| false, false)
    }
    pub(super) fn check(
        path: PathBuf,
        package: Package,
        cancelled: &dyn Fn() -> bool,
        staging: bool,
    ) -> Result<Self> {
        ensure!(
            path.is_absolute() && path.file_name().and_then(|n| n.to_str()) == Some(RELEASE),
            "Unexpected release folder"
        );
        let parent = directory(path.parent().context("Missing library")?)?;
        parent.try_lock_shared()?;
        let folder = directory(&path)?;
        let initial = folder.metadata()?;
        // Only admit files owned by the current account.
        let uid = unsafe { libc::getuid() };
        ensure!(
            initial.uid() == uid && initial.mode() & 0o077 == 0,
            "Private model folder required"
        );
        let mut files = vec![];
        for (name, size, digest) in package
            .files
            .iter()
            .cloned()
            .chain(std::iter::once((
                MARKER.to_owned(),
                package.marker.len() as u64,
                state::hex(&Sha256::digest(&package.marker)),
            )))
            .rev()
        {
            let file_path = path.join(name);
            let mut file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
                .open(&file_path)?;
            let info = file.metadata()?;
            ensure!(
                info.is_file() && info.uid() == uid && info.nlink() == 1 && info.len() == size,
                "Wrong weight file"
            );
            if cancellable_hash(&mut file, cancelled)? != digest {
                // An interrupted prefix might already have been corrupt. Only
                // discard our own bad staging shard, never an installed file.
                if staging && !cancelled() && stamp(&info) == stamp(&file_path.symlink_metadata()?)
                {
                    std::fs::remove_file(&file_path)?;
                }
                anyhow::bail!("IQ1 checksum mismatch");
            }
            files.push((file, file_path, info));
        }
        files.reverse();
        let this = Self {
            path,
            parent,
            folder,
            initial,
            files,
            package,
        };
        this.unchanged()?;
        Ok(this)
    }
    pub fn unchanged(&self) -> Result<()> {
        ensure!(
            id(&self.parent.metadata()?) == id(&self.path.parent().unwrap().symlink_metadata()?)
                && stamp(&self.initial) == stamp(&self.path.symlink_metadata()?)
                && stamp(&self.initial) == stamp(&self.folder.metadata()?)
                && self.path.read_dir()?.count() == self.files.len(),
            "IQ1 folder changed"
        );
        for (file, path, info) in &self.files {
            ensure!(
                stamp(info) == stamp(&file.metadata()?)
                    && stamp(info) == stamp(&path.symlink_metadata()?),
                "IQ1 file changed"
            );
        }
        Ok(())
    }
    pub fn check_reader(&self, pid: u32, records: &[u8]) -> Result<()> {
        verify_reader(pid, records, id(&self.files[0].2), id(&self.files[1].2))?;
        self.unchanged()
    }
}

fn verify_reader(pid: u32, records: &[u8], first: Id, second: Id) -> Result<()> {
    let mut lines = std::str::from_utf8(records)?.lines();
    ensure!(
        lines.next() == Some(format!("p{pid}\0").as_str()),
        "Unexpected reader"
    );
    let (mut mapped, mut opened) = (false, false);
    for line in lines {
        let field = |prefix: char| line.split('\0').find_map(|v| v.strip_prefix(prefix));
        ensure!(field('p').is_none(), "Unexpected second process");
        if field('t') != Some("REG") {
            continue;
        }
        if let (Some(dev), Some(ino), Some(fd)) = (field('D'), field('i'), field('f')) {
            let identity = (
                u64::from_str_radix(dev.trim_start_matches("0x"), 16)?,
                ino.parse::<u64>()?,
            );
            mapped |= fd == "txt" && identity == first;
            opened |=
                !fd.is_empty() && fd.bytes().all(|c| c.is_ascii_digit()) && identity == second;
        }
    }
    ensure!(mapped && opened, "Reader did not open both verified shards");
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::{symlink, DirBuilderExt},
    };
    #[test]
    fn both_shard_roles_and_reader_identity_required() {
        let rows = b"p40\0\nftxt\0tREG\0D0x10\0i12\0\nf8\0tREG\0D0x10\0i13\0\n";
        verify_reader(40, rows, (16, 12), (16, 13)).unwrap();
        assert!(verify_reader(41, rows, (16, 12), (16, 13)).is_err());
        assert!(verify_reader(40, rows, (16, 13), (16, 12)).is_err());
        assert!(verify_reader(40, rows, (16, 12), (17, 13)).is_err());
    }
    #[test]
    fn detect_mutation_replacement_and_link() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(RELEASE);
        fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let mut p = Package::load().unwrap();
        fs::write(dir.join(MARKER), &p.marker).unwrap();
        for (name, size, digest) in &mut p.files {
            *size = 4;
            *digest = state::hex(&Sha256::digest(b"test"));
            fs::write(dir.join(name), b"test").unwrap()
        }
        let first = dir.join(&p.files[0].0);
        let install = Installation::open(dir.clone(), p).unwrap();
        fs::write(&first, b"fail").unwrap();
        assert!(install.unchanged().is_err());
        let original = tmp.path().join("other");
        fs::rename(&first, &original).unwrap();
        fs::write(&original, b"test").unwrap();
        symlink(original, first).unwrap();
        assert!(Installation::open(dir, install.package).is_err());
    }
}
