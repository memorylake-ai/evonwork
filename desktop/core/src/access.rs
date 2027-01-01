//! Keep the browser allow-list and native permission commands outside the agent's origin.
use crate::*;
use std::{
    fs,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    process::Stdio,
};
use tokio::{io::AsyncWriteExt, process::Command, time::timeout};

fn site(input: &str) -> Result<String> {
    let input = input.trim();
    ensure!(
        !input.is_empty()
            && input.len() <= 512
            && !input
                .chars()
                .any(|c| c.is_control() || c.is_whitespace() || "\\%@*?#".contains(c)),
        "Invalid site"
    );
    let (scheme, host) = input.split_once("://").unwrap_or(("https", input));
    let host = host.strip_suffix('/').unwrap_or(host);
    ensure!(
        matches!(scheme, "http" | "https") && !host.contains('/') && !host.ends_with(':'),
        "Enter an HTTP origin"
    );
    let url = reqwest::Url::parse(&format!("{scheme}://{host}"))?;
    ensure!(url.port() != Some(0), "Invalid port");
    match url.host().context("Missing hostname")? {
        url::Host::Domain(name) => ensure!(
            name.len() <= 253
                && name.split('.').all(|label| {
                    !label.is_empty()
                        && label.len() <= 63
                        && !label.starts_with('-')
                        && !label.ends_with('-')
                        && label
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                }),
            "Invalid hostname"
        ),
        url::Host::Ipv4(ip) => ensure!(
            host.split(':').next() == Some(&ip.to_string()),
            "Enter a complete IP address"
        ),
        _ => {}
    }
    Ok(url.origin().ascii_serialization())
}
fn policy(root: &Path, edit: Option<Value>) -> Result<Value> {
    let dir = root.join("work");
    fs::DirBuilder::new()
        .mode(0o700)
        .recursive(true)
        .create(&dir)?;
    ensure!(dir.canonicalize()? == dir, "Invalid Work folder");
    let file = dir.join("allowed-sites.json");
    let lock = fs::OpenOptions::new()
        .append(true)
        .create(true)
        .mode(0o600)
        .custom_flags(libc::O_NOFOLLOW)
        .open(dir.join("allowed-sites.lock"))?;
    lock.lock()?;
    ensure!(!file.is_symlink(), "Invalid policy");
    let mut data: Value = if file.try_exists()? {
        ensure!(file.metadata()?.len() < 128 * 1024, "Invalid policy file");
        serde_json::from_slice(&fs::read(&file)?)?
    } else {
        json!({"mode":"all","sites":[],"revision":"initial"})
    };
    ensure!(
        matches!(data["mode"].as_str(), Some("all" | "ask"))
            && data["revision"].as_str().is_some_and(|s| !s.is_empty()),
        "Invalid permission mode"
    );
    let mut sites: Vec<String> = serde_json::from_value(data["sites"].clone())?;
    let Some(v) = edit else { return Ok(data) };
    let before = data.clone();
    match v["action"].as_str() {
        Some("mode") if matches!(v["mode"].as_str(), Some("all" | "ask")) => {
            data["mode"] = v["mode"].clone()
        }
        Some("add" | "remove") => {
            let s = site(v["site"].as_str().context("Missing site")?)?;
            if v["action"] == "add" {
                sites.push(s)
            } else {
                sites.retain(|x| x != &s)
            }
            sites.sort();
            sites.dedup();
            ensure!(sites.len() <= 128, "Website limit reached");
            data["sites"] = json!(sites);
        }
        _ => anyhow::bail!("Invalid action"),
    }
    if before != data {
        data["revision"] = json!(format!("{:032x}", rand::random::<u128>()));
        let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
        temp.write_all(&serde_json::to_vec(&data)?)?;
        temp.persist(file)?;
    }
    Ok(data)
}
pub async fn sites(root: PathBuf, req: Request) -> Reply {
    let data = if req.method() == Method::POST {
        Some(read_json(req, 2048).await?)
    } else {
        None
    };
    ok(tokio::task::spawn_blocking(move || policy(&root, data))
        .await
        .map_err(|_| upstream::unavailable())?
        .map_err(|_| {
            bad("Check website permissions and enter a hostname without paths or credentials.")
        })?)
}
pub async fn mac(runtime: &Path, data: Value) -> Reply {
    let dir = runtime.parent().ok_or_else(upstream::unavailable)?;
    let base = dir
        .join("node/node_modules/@deepseek-ai/dsh-experimental-cua-macos/native/bin/darwin-arm64");
    let meta: Value = fs::read(base.join("current.json"))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .ok_or_else(upstream::unavailable)?;
    let generation = meta["bundle"]
        .as_str()
        .filter(|s| {
            s.len() == 64
                && s.bytes()
                    .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        })
        .ok_or_else(upstream::unavailable)?;
    let binary = base
        .join(generation)
        .join("EvonWork Computer Use.app/Contents/MacOS/dsh-cua-native")
        .canonicalize()
        .map_err(|_| upstream::unavailable())?;
    if !binary.starts_with(dir.canonicalize().map_err(|_| upstream::unavailable())?)
        || !binary.is_file()
    {
        return Err(denied());
    }
    let mut params = json!({});
    let method = match data["action"].as_str() {
        Some("status") if data["pane"].is_null() => "permissionStatus",
        Some("request" | "settings") => {
            params["permission"] = match data["pane"].as_str() {
                Some("accessibility") => json!("accessibility"),
                Some("screen") => json!("screenRecording"),
                _ => return Err(bad("Choose Accessibility or Screen Recording")),
            };
            if data["action"] == "request" {
                "requestPermission"
            } else {
                params["settingsMessage"] = json!("Open System Settings to Privacy & Security.");
                "openPermissionSettings"
            }
        }
        _ => return Err(bad("Unknown permission action")),
    };
    let id = format!("{:032x}", rand::random::<u128>());
    let line = format!("{}\n", json!({"id":id,"method":method,"params":params}));
    let mut child = Command::new(binary)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| upstream::unavailable())?;
    child
        .stdin
        .take()
        .unwrap()
        .write_all(line.as_bytes())
        .await
        .map_err(|_| upstream::unavailable())?;
    let r = timeout(Duration::from_secs(60), child.wait_with_output())
        .await
        .ok()
        .and_then(Result::ok)
        .filter(|p| p.status.success())
        .ok_or_else(upstream::unavailable)?;
    let envelope: Value = serde_json::from_slice(&r.stdout).map_err(|_| upstream::unavailable())?;
    if envelope["id"] != id {
        return Err(upstream::unavailable());
    }
    let value = &envelope["result"];
    if method == "openPermissionSettings" && value["opened"] == true {
        return ok(json!({"opened":true}));
    }
    if value["platform"] == "darwin"
        && value["accessibility"].is_boolean()
        && value["screenRecording"].is_boolean()
    {
        return ok(
            json!({"screen":value["screenRecording"],"accessibility":value["accessibility"]}),
        );
    }
    Err(upstream::unavailable())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn origin_validation_and_atomic_updates() {
        assert_eq!(site("Example.COM:443/").unwrap(), "https://example.com");
        assert_eq!(site("http://[::1]:8000").unwrap(), "http://[::1]:8000");
        for invalid in [
            "https://a:b@example.com",
            "evil.com/path",
            "127.1",
            "http://example.com:0",
            "file:///",
            "*.test",
            "two..dots",
            "example.com/a/..",
        ] {
            assert!(site(invalid).is_err(), "{invalid}");
        }
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().canonicalize().unwrap();
        let ask = policy(&root, Some(json!({"action":"mode","mode":"ask"}))).unwrap();
        let add = || policy(&root, Some(json!({"action":"add","site":"example.com"}))).unwrap();
        let one = add();
        assert_ne!(one["revision"], ask["revision"]);
        assert_eq!(add(), one);
        assert_eq!(one["mode"], "ask");
        assert_eq!(one["sites"], json!(["https://example.com"]));
        assert_eq!(policy(&root, None).unwrap(), one);
    }
}
