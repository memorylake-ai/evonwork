//! Public startup receipts. Only fixed fault text, time and a fresh incident ID
//! may reach the preview. Never serialize the caller, profile or error chain.
use crate::*;

pub(super) const PORT_BUSY: &str = "API port is already in use. Choose another port.";
pub(super) const ACTIVE: &str = "Wait for active requests to finish.";
pub(super) const STALE: &str = "Settings changed. Refresh before restarting.";
pub(super) const CHANGED: &str = "Server changed. Refresh and retry.";
pub(super) const BUDGET: &str = "Allow 12 GiB for IQ1 and leave at least 4 GiB for macOS.";
pub(super) const LIMITS: &str =
    "Choose one conversation slot and a context of 128 to 65,536 tokens.";
pub(super) const PROFILE: &str =
    "Review the IQ1 profile in Model setup. Select Automatic without a draft.";
pub(super) const CHECK: &str =
    "Engine failed startup verification. Check the IQ1 files, cache and Work presets.";

// Preserve the published EVON-SRV codes across the host migration.
fn diagnostic(message: &'static str, restart: bool) -> Value {
    let (code, title, action, settings) = match message {
        PORT_BUSY => (
            7,
            "The API port is in use",
            "Choose a free API port in Settings, save it and try again.",
            true,
        ),
        ACTIVE => (24, "The server is still handling requests", ACTIVE, true),
        STALE | CHANGED => (
            25,
            "The running engine or saved settings changed",
            message,
            true,
        ),
        BUDGET => (5, "Memory limits do not fit this profile", BUDGET, true),
        LIMITS => (3, "Configuration needs review", LIMITS, true),
        PROFILE => (3, "Configuration needs review", PROFILE, false),
        CHECK => (19, "Startup checks did not complete", CHECK, false),
        _ if restart => (17, "Server restart failed", message, true),
        _ => (18, "Server startup failed", message, false),
    };
    json!({"code":format!("EVON-SRV-{code:03}"),"title":title,"action":action,
        "review_settings":settings,"incident":state::hex(&rand::random::<[u8;6]>()),
        "timestamp":state::now()/1000})
}

pub(crate) fn response(error: Fault, restart: bool) -> Response {
    (
        error.0,
        Json(json!({"error":{"message":error.1,"code":error.0.as_u16(),
        "diagnostic":diagnostic(error.1,restart)}})),
    )
        .into_response()
}

const FORM: &str = "https://github.com/memorylake-ai/evonwork/issues/new?template=bug.yml";

pub(crate) async fn report_issue<F: std::future::Future<Output = std::io::Result<()>> + Send>(
    desktop: bool,
    body: Value,
    open: impl FnOnce(&'static str) -> F + Send,
) -> Reply {
    if !desktop || body != json!({}) {
        return Err(Fault(
            StatusCode::FORBIDDEN,
            "Open the issue form from EvonWork on macOS.",
        ));
    }
    if !matches!(
        tokio::time::timeout(Duration::from_secs(5), open(FORM)).await,
        Ok(Ok(()))
    ) {
        return Err(Fault(
            StatusCode::INTERNAL_SERVER_ERROR,
            "Could not open the GitHub form.",
        ));
    }
    ok(json!({"opened":true}))
}

pub(crate) async fn open_form(url: &'static str) -> std::io::Result<()> {
    use std::process::Stdio;
    let status = tokio::process::Command::new("/usr/bin/open")
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .status()
        .await?;
    if status.success() {
        Ok(())
    } else {
        Err(std::io::Error::other("Form unavailable"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restart_reasons_stay_distinct() {
        for (message, code) in [
            (PORT_BUSY, 7),
            (STALE, 25),
            (CHANGED, 25),
            (ACTIVE, 24),
            (BUDGET, 5),
            (LIMITS, 3),
            (CHECK, 19),
            ("Local operation failed", 17),
        ] {
            let d = diagnostic(message, true);
            assert_eq!(d["code"], format!("EVON-SRV-{code:03}"));
            assert_ne!(d["incident"], diagnostic(message, true)["incident"]);
        }
        assert_eq!(
            diagnostic("Local operation failed", false)["code"],
            "EVON-SRV-018"
        );
    }

    #[tokio::test]
    async fn only_desktop_can_open_the_blank_template() {
        for (desktop, body) in [
            (false, json!({})),
            (true, json!({"url":"file:///private"})),
            (true, json!({"diagnostic":"private"})),
        ] {
            let err = report_issue(desktop, body, async |_| panic!("unexpected open"))
                .await
                .unwrap_err();
            assert_eq!(err.0, StatusCode::FORBIDDEN);
        }
        let success = report_issue(true, json!({}), async |url| {
            assert_eq!(
                url,
                "https://github.com/memorylake-ai/evonwork/issues/new?template=bug.yml"
            );
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(success.status(), StatusCode::OK);
        assert!(
            report_issue(true, json!({}), async |_| Err(std::io::Error::other(
                "private"
            )))
            .await
            .is_err()
        );
    }
}
