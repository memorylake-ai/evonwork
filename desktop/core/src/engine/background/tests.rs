use super::*;
use std::os::unix::fs::{symlink, PermissionsExt};

const RAM: u64 = 16 << 30;
struct Fixture {
    _tmp: tempfile::TempDir,
    job: Job,
    db: Store,
    port: u16,
}
impl Fixture {
    fn new() -> Result<Self> {
        let tmp = tempfile::tempdir()?;
        let home = tmp.path().canonicalize()?.join("Test & User");
        let root = home.join("Private State");
        let dir = home.join("Test App.app/Contents/Resources");
        fs::create_dir_all(dir.join("local-engine"))?;
        fs::create_dir_all(&root)?;
        let host = dir.join("evoninfer-client-host");
        fs::write(&host, b"never execute")?;
        symlink(
            "../evoninfer-client-host",
            dir.join("local-engine/evoninfer"),
        )?;
        let mut job = Job::new(root.clone(), &home, &host)?;
        job.ctl = root.join("fake-control");
        fs::write(
            &job.ctl,
            r#"#!/bin/sh
cd "${0%/*}" || exit 1
printf '%s\n' "$*" >> calls
[ -z "$EVONINFER_API_KEY" ] || exit 64
case "$1" in
    print)
        [ ! -f unknown ] || exit 9
        [ -f loaded ] || exit 113
        /bin/cat identity
        if [ -f foreign ]; then echo "program = /other"; fi
        ;;
    bootstrap)
        [ -f "$3" ] || exit 1
        [ ! -f denied ] || exit 77
        [ ! -f lost ] || exit 0
        : > loaded
        ;;
    bootout)
        [ ! -f busy ] || exit 1
        /bin/rm loaded
        ;;
    *) exit 1;;
esac
"#,
        )?;
        fs::set_permissions(&job.ctl, fs::Permissions::from_mode(0o700))?;
        fs::write(
            root.join("identity"),
            format!(
                "path = {}\nprogram = {}\npid = {}\n",
                job.plist.display(),
                job.cli.display(),
                std::process::id()
            ),
        )?;
        let db = Store::open(&root)?;
        state::secret(&root, "api.key")?;
        let port = std::net::TcpListener::bind("127.0.0.1:0")?
            .local_addr()?
            .port();
        db.set(
            "local_endpoint",
            &json!(format!("http://127.0.0.1:{port}/v1")),
        )?;
        db.set(
            "engine_preferences",
            &json!({"revision":7,"profile":{"port":port}}),
        )?;
        let path = root.join("models/evon-weights").join(RELEASE);
        fs::create_dir_all(&path)?;
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700))?;
        fs::write(path.join(install::MARKER), &job.package.marker)?;
        // Tiny length fixtures only. Never pass these files to a worker.
        for (name, size, _) in &mut job.package.files {
            *size = 2;
            fs::write(path.join(name), b"xx")?;
        }
        Ok(Self {
            _tmp: tmp,
            job,
            db,
            port,
        })
    }
    fn review(&self) -> Result<()> {
        let choice = json!({"intent":"serve","variant":"GGUF UD-IQ1_S","weight_release":RELEASE,
        "draft":false,"kernel":"auto","library":"","slots":1,"context":32768,"total_mib":0});
        self.db.set("setup_last_ready",&json!({"choice":choice,"profile_id":"a","launch_fingerprint":"verified","settings_revision":7}))?;
        self.db.set("model_profiles_v1",&json!({"default":"a","items":[{"id":"a","verified":{"fingerprint":"verified"},"choice":choice}]}))
    }
    fn calls(&self) -> String {
        fs::read_to_string(self.job.root.join("calls")).unwrap_or_default()
    }
}

#[tokio::test]
async fn registration_and_relogin_use_only_reviewed_local_resources() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    assert_eq!(
        j.manage("status", RAM).await?,
        json!({"loaded":false,"installed":false,"enabled":false,"pid":null})
    );
    let started = j.manage("start", RAM).await?;
    assert_eq!(
        started,
        json!({"loaded":true,"installed":true,"enabled":true,"pid":std::process::id()})
    );
    assert_eq!(j.manage("start", RAM).await?, started);
    assert_eq!(f.calls().matches("bootstrap").count(), 1);
    let data = fs::read(&j.plist)?;
    let spec: Value = plist::from_bytes(&data)?;
    assert_eq!(spec["ProgramArguments"], json!([j.cli, "service", "run"]));
    assert_eq!(
        spec["EnvironmentVariables"],
        json!({"EVONINFER_HOME":j.root})
    );
    assert_eq!(spec["KeepAlive"]["SuccessfulExit"], false);
    let xml = String::from_utf8(data)?;
    let key = state::read_secret(&j.root.join("api.key"))?;
    for forbidden in [key.as_str(), "python", "/bin/sh", "EVONINFER_API_KEY"] {
        assert!(!xml.contains(forbidden) && !f.calls().contains(forbidden));
    }
    let (dir, p) = j.login(RAM).await?;
    assert_eq!(dir, j.root.join("models/evon-weights").join(RELEASE));
    assert_eq!(p["port"], f.port);
    assert_eq!(p["context"], 32768);
    assert_eq!(p["ttft_presets"], json!(["evonwork"]));
    f.db.set(
        "engine_preferences",
        &json!({"revision":8,"profile":{"port":f.port}}),
    )?;
    assert!(j.login(RAM).await.is_err());
    assert!(j.manage("start", RAM).await.is_err());
    assert_eq!(
        j.manage("stop", RAM).await?,
        json!({"loaded":false,"installed":false,"enabled":true,"pid":null})
    );
    assert!(!j.plist.exists());
    assert!(j.login(RAM).await.is_err());
    assert_eq!(j.manage("disable", RAM).await?["enabled"], false);
    assert_eq!(f.calls().matches("bootout").count(), 1);
    Ok(())
}

#[tokio::test]
async fn failed_or_unconfirmed_registration_leaves_no_login_job() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    for reason in ["denied", "lost", "unknown"] {
        let path = j.root.join(reason);
        fs::write(&path, b"")?;
        assert!(j.manage("start", RAM).await.is_err());
        assert!(!j.plist.exists());
        assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
        fs::remove_file(path)?;
    }
    assert_eq!(f.calls().matches("bootstrap").count(), 2);
    assert!(!f.calls().contains("bootout"));
    Ok(())
}

#[tokio::test]
async fn foreign_or_unconfirmed_stop_preserves_job_and_preference() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    j.manage("start", RAM).await?;
    for reason in ["foreign", "busy"] {
        let path = j.root.join(reason);
        fs::write(&path, b"")?;
        assert!(j.manage("disable", RAM).await.is_err());
        assert_eq!(fs::read(&j.plist)?, j.definition);
        assert_eq!(f.db.get("background_enabled", Value::Null)?, true);
        fs::remove_file(path)?;
    }
    fs::write(&j.plist, b"foreign")?;
    assert!(j.manage("stop", RAM).await.is_err());
    assert_eq!(fs::read(&j.plist)?, b"foreign");
    assert_eq!(f.calls().matches("bootout").count(), 1);
    Ok(())
}

#[tokio::test]
async fn missing_review_busy_port_and_symlinks_block_before_bootstrap() -> Result<()> {
    let f = Fixture::new()?;
    let j = &f.job;
    assert!(j.manage("start", RAM).await.is_err());
    f.review()?;
    let in_use = std::net::TcpListener::bind(("127.0.0.1", f.port))?;
    assert!(j.manage("start", RAM).await.is_err());
    drop(in_use);
    let lock = j.lock(false).await?;
    assert!(j.manage("start", RAM).await.is_err());
    drop(lock);
    j.directory(true)?;
    symlink(j.root.join("api.key"), &j.plist)?;
    assert!(j.manage("start", RAM).await.is_err());
    fs::remove_file(&j.plist)?;
    f.db.set("model_profiles_v1", &json!({"default":"b","items":[]}))?;
    assert!(j.manage("start", RAM).await.is_err());
    assert!(!f.calls().contains("bootstrap"));
    assert!(!j.plist.exists());
    Ok(())
}

#[tokio::test]
async fn cancelled_commit_unloads_only_new_registration() -> Result<()> {
    let f = Fixture::new()?;
    f.review()?;
    let j = &f.job;
    f.db.0.execute_batch("CREATE TRIGGER cancel_job BEFORE INSERT ON settings WHEN NEW.key='background_enabled' BEGIN SELECT RAISE(ABORT,'cancelled'); END;")?;
    for existing in [false, true] {
        if existing {
            fs::write(&j.plist, &j.definition)?;
        }
        assert!(j.manage("start", RAM).await.is_err());
        assert_eq!(j.plist.exists(), existing);
        assert!(!j.root.join("loaded").exists());
        assert_eq!(f.db.get("background_enabled", Value::Null)?, Value::Null);
        assert_eq!(f.db.get("background_selection", Value::Null)?, Value::Null);
    }
    let calls = f.calls();
    let target = format!("bootout {}/{}", j.domain, j.label);
    assert_eq!(calls.lines().filter(|l| *l == target).count(), 2);
    let bootstrap = format!("bootstrap {} {}", j.domain, j.plist.display());
    assert_eq!(calls.lines().filter(|l| *l == bootstrap).count(), 2);
    Ok(())
}
