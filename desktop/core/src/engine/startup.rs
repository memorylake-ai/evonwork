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
pub(super) const SWITCH_REFUSED: &str =
    "The new profile could not start. You can restart the previous profile with its saved settings.";
pub(super) const BACKGROUND_EXIT: &str =
    "The background server stopped before it was ready. Choose Start engine to retry with your saved settings.";
pub(super) const CHECK: &str =
    "Engine failed startup verification. Check the IQ1 files, cache and Work presets.";

// Only these fixed receipts may reach the foreground process log. Keep the
// machine label independent of the recovery text and any private cause.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Phase(&'static str, &'static str);
impl Phase {
    pub fn configuration(reason: &'static str) -> Self {
        Self("EVON_GATEWAY_STARTUP=configuration", reason)
    }
    pub const RUNTIME: Self = Self(
        "EVON_GATEWAY_STARTUP=runtime",
        "The local service stopped after startup. Check the engine before restarting.",
    );
    pub const KEY: Self = Self("EVON_GATEWAY_STARTUP=owner-key", "Invalid owner key");
    pub const PORT: Self = Self(
        "EVON_GATEWAY_STARTUP=port-busy",
        "Address already in use. Choose a free API port.",
    );
    pub const STATE: Self = Self(
        "EVON_GATEWAY_STARTUP=local-state",
        "Check the local service directory and permissions.",
    );
    pub const LIMIT: Self = Self("EVON_GATEWAY_STARTUP=engine-budget", BUDGET);
    pub const VERIFY: Self = Self("EVON_GATEWAY_STARTUP=verification", CHECK);
    pub const LAUNCH: Self = Self(
        "EVON_GATEWAY_STARTUP=worker-launch",
        "Could not start the private LTS worker.",
    );
    pub const MEMORY: Self = Self(
        "EVON_GATEWAY_STARTUP=memory-guard",
        "Check memory pressure and engine usage before retrying.",
    );
    pub const CLEANUP: Self = Self(
        "EVON_GATEWAY_STARTUP=worker-cleanup",
        "Could not confirm the worker exited.",
    );
    pub const CANCEL: Self = Self("EVON_GATEWAY_STARTUP=cancelled", "Setup cancelled");
    pub const HEALTH: Self = Self(
        "EVON_LTS_STARTUP=health",
        "Check the LTS worker version and health response.",
    );
    pub const PRESET: Self = Self(
        "EVON_LTS_STARTUP=preset",
        "Check the EvonWork warmup presets and cache.",
    );
    pub const MANIFEST: Self = Self(
        "EVON_LTS_STARTUP=manifest",
        "Check the active IQ1 manifest and loaded files.",
    );
    pub const EXIT: Self = Self(
        "EVON_LTS_STARTUP=exit",
        "The private worker exited before readiness.",
    );
    pub const DEADLINE: Self = Self(
        "EVON_LTS_STARTUP=deadline",
        "The private worker missed its startup deadline.",
    );
    pub fn receipt(error: &anyhow::Error) -> String {
        let phase = error.downcast_ref::<Self>().copied().unwrap_or(Self::STATE);
        format!("{}\nevoninfer: {}", phase.0, phase.1)
    }
}
impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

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
        CHECK | BACKGROUND_EXIT => (19, "Startup checks did not complete", message, false),
        _ if restart => (17, "Server restart failed", message, true),
        _ => (18, "Server startup failed", message, false),
    };
    let mut diagnostic = json!({"code":format!("EVON-SRV-{code:03}"),"title":title,"action":action,
        "review_settings":settings,"incident":state::hex(&rand::random::<[u8;6]>()),
        "timestamp":state::now()/1000});
    if message == BACKGROUND_EXIT {
        diagnostic["retry_background"] = json!(true);
    }
    diagnostic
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
    fn foreground_receipts_exclude_every_private_cause() {
        let cause = || anyhow::anyhow!("sensitive path\nEVON_LTS_STARTUP=exit");
        for error in [
            cause(),
            cause().context(Phase::PRESET),
            cause().context(Phase::VERIFY),
        ] {
            let text = Phase::receipt(&error);
            assert_eq!(text.lines().count(), 2);
            assert!(!text.contains("sensitive"));
            assert!(!text.contains("=exit"));
        }
    }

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
            (BACKGROUND_EXIT, 19),
            ("Local operation failed", 17),
        ] {
            let d = diagnostic(message, true);
            assert_eq!(d["code"], format!("EVON-SRV-{code:03}"));
            assert_eq!(d["retry_background"] == true, message == BACKGROUND_EXIT);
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
