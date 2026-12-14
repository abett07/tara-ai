//! M2 UI/backend dispatch caller: user action -> custody claim ->
//! isolated worker spawn -> ingest gate -> UI status.
//! Local-fixture only: non-loopback dispatch fails closed until a
//! manifest signer + owner-reviewed origin allowlist exist. No
//! credential is read or passed to the worker.

use crate::browser_custody_ledger::CustodyLedger;
use crate::browser_worker::{WorkerConfig, WorkerRequest, run_worker};
use std::path::PathBuf;
use std::time::Duration;

pub struct BrowserDispatchConfig {
    pub ledger_path: PathBuf,
    pub worker: WorkerConfig,
}

pub struct BrowserDispatchAction {
    pub owner: String,
    pub agent: String,
    pub session: String,
    pub profile: String,
    pub origin: String,
    pub url: String,
    pub marker: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct BrowserDispatchStatus {
    pub state: String,
    pub generation: i64,
    pub marker_found: bool,
    pub exit_code: Option<i32>,
    pub ui_message: String,
}

fn loopback_host(url: &str) -> bool {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .is_some_and(|h| matches!(h.as_str(), "127.0.0.1" | "localhost" | "::1"))
}

pub fn dispatch_browser_action(
    cfg: &BrowserDispatchConfig,
    action: &BrowserDispatchAction,
) -> Result<BrowserDispatchStatus, String> {
    if action.marker.is_empty() || action.marker.len() > 128 {
        return Err("denied: invalid result marker".into());
    }
    // Fail closed for live sites: signer + allowlist are still owed.
    if !loopback_host(&action.origin) || !loopback_host(&action.url) {
        return Err(
            "denied: browser dispatch is local-fixture only until signer and origin allowlist land"
                .into(),
        );
    }
    if let Some(parent) = cfg.ledger_path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let mut ledger = CustodyLedger::open(&cfg.ledger_path)?;
    let outcome = run_worker(
        &mut ledger,
        &cfg.worker,
        &WorkerRequest {
            owner: &action.owner,
            agent: &action.agent,
            session: &action.session,
            profile: &action.profile,
            origin: &action.origin,
            url: &action.url,
        },
        &action.marker,
    )?;
    let state = if outcome.marker_found {
        "completed"
    } else {
        "completed-marker-missing"
    };
    Ok(BrowserDispatchStatus {
        state: state.into(),
        generation: outcome.generation,
        marker_found: outcome.marker_found,
        exit_code: outcome.exit_code,
        ui_message: format!(
            "Browser worker {state}: generation {}, exit {:?}, marker_found={}. Local fixture only; no live site or credential used.",
            outcome.generation, outcome.exit_code, outcome.marker_found
        ),
    })
}

/// Coordinator-supplied configuration via environment; every value is
/// required and absence fails closed. The pin is a digest, not a
/// signature, so this grants no provenance credit.
pub fn dispatch_from_env(bot_id: i64) -> Result<BrowserDispatchStatus, String> {
    let get = |name: &str| {
        std::env::var(name)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .ok_or_else(|| format!("denied: {name} not configured (fail closed)"))
    };
    let cfg = BrowserDispatchConfig {
        ledger_path: PathBuf::from(get("TARA_BROWSER_LEDGER")?),
        worker: WorkerConfig {
            chromium: PathBuf::from(get("TARA_BROWSER_CHROMIUM")?),
            profile_root: PathBuf::from(get("TARA_BROWSER_PROFILE_ROOT")?),
            expected_manifest_sha256: get("TARA_BROWSER_MANIFEST_PIN")?,
            timeout: Duration::from_secs(20),
        },
    };
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let action = BrowserDispatchAction {
        owner: "owner".into(),
        agent: format!("bot-{bot_id}"),
        session: format!("ui-dispatch-{bot_id}-{stamp}"),
        profile: format!("bot-{bot_id}-fixture"),
        origin: get("TARA_BROWSER_FIXTURE_ORIGIN")?,
        url: get("TARA_BROWSER_FIXTURE_URL")?,
        marker: get("TARA_BROWSER_FIXTURE_MARKER")?,
    };
    dispatch_browser_action(&cfg, &action)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser_worker::sha256_file;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn setup(name: &str, body: &str) -> (PathBuf, BrowserDispatchConfig, BrowserDispatchAction) {
        let root =
            std::env::temp_dir().join(format!("tara-m2-dispatch-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let chromium = root.join("fake-chromium");
        let mut f = std::fs::File::create(&chromium).unwrap();
        writeln!(f, "#!/bin/sh").unwrap();
        writeln!(f, "{body}").unwrap();
        std::fs::set_permissions(&chromium, std::fs::Permissions::from_mode(0o755)).unwrap();
        let cfg = BrowserDispatchConfig {
            ledger_path: root.join("custody/ledger.db"),
            worker: WorkerConfig {
                expected_manifest_sha256: sha256_file(&chromium).unwrap(),
                chromium,
                profile_root: root.join("profiles"),
                timeout: Duration::from_secs(10),
            },
        };
        let action = BrowserDispatchAction {
            owner: "owner-1".into(),
            agent: "agent-a".into(),
            session: format!("s-{name}"),
            profile: format!("profile-{name}"),
            origin: "https://127.0.0.1".into(),
            url: "http://127.0.0.1:18134/fixture".into(),
            marker: "M2-DISPATCH-MARKER".into(),
        };
        (root, cfg, action)
    }

    #[test]
    fn browser_dispatch_user_action_claims_spawns_ingests_ui_state() {
        let (_root, cfg, action) = setup("ok", "echo '<html>M2-DISPATCH-MARKER</html>'");
        let status = dispatch_browser_action(&cfg, &action).unwrap();
        assert_eq!(status.state, "completed");
        assert_eq!(status.generation, 1);
        assert!(status.marker_found);
        assert_eq!(status.exit_code, Some(0));
        assert!(status.ui_message.contains("generation 1"));
        assert!(cfg.ledger_path.exists(), "custody ledger persisted");
    }

    #[test]
    fn browser_dispatch_non_loopback_fails_closed_before_spawn() {
        let (root, cfg, mut action) = setup("live", "touch \"$HOME/ran\"; echo M2-DISPATCH-MARKER");
        action.origin = "https://example.com".into();
        action.url = "https://example.com/".into();
        let err = dispatch_browser_action(&cfg, &action).unwrap_err();
        assert!(err.contains("local-fixture only"), "{err}");
        assert!(!root.join("profiles").exists(), "worker never spawned");
    }

    #[test]
    fn browser_dispatch_pin_mismatch_fails_closed() {
        let (_root, mut cfg, action) = setup("pin", "echo M2-DISPATCH-MARKER");
        cfg.worker.expected_manifest_sha256 = "0".repeat(64);
        let err = dispatch_browser_action(&cfg, &action).unwrap_err();
        assert!(err.contains("manifest"), "{err}");
    }
}
