//! M2 UI/backend dispatch caller: user action -> custody claim ->
//! isolated worker spawn -> ingest gate -> UI status.
//! Local-fixture only: non-loopback dispatch fails closed until an
//! owner-reviewed origin allowlist exists. No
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
    // Fail closed for live sites: origin allowlist is still owed.
    if !loopback_host(&action.origin) || !loopback_host(&action.url) {
        return Err(
            "denied: browser dispatch is local-fixture only until origin allowlist lands".into(),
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

/// Coordinator configuration from the product settings file
/// (`<config_dir>/tara/browser-worker.json`), never the environment.
/// Every field is required and absence/malformation fails closed;
/// a world-writable settings file is rejected. The manifest pin +
/// ed25519 signer material live here; no credential is stored.
pub struct BrowserSettings {
    pub config: BrowserDispatchConfig,
    pub fixture_origin: String,
    pub fixture_url: String,
    pub fixture_marker: String,
}

#[derive(serde::Deserialize)]
struct RawBrowserSettings {
    ledger_path: String,
    chromium: String,
    profile_root: String,
    manifest_sha256: String,
    manifest_public_key_hex: String,
    manifest_signature_hex: String,
    sandbox: String,
    bwrap_path: Option<String>,
    fixture_origin: String,
    fixture_url: String,
    fixture_marker: String,
    timeout_secs: Option<u64>,
}

fn valid_hex(text: &str, len: usize) -> bool {
    text.len() == len
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub fn load_browser_settings(path: &std::path::Path) -> Result<BrowserSettings, String> {
    let metadata = std::fs::metadata(path)
        .map_err(|_| "denied: browser-worker settings not configured (fail closed)".to_string())?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 64 * 1024 {
        return Err("denied: browser-worker settings size out of bounds".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o002 != 0 {
            return Err("denied: browser-worker settings world-writable".into());
        }
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let raw: RawBrowserSettings = serde_json::from_str(&text).map_err(|_| {
        "denied: browser-worker settings malformed or missing required field (fail closed)"
            .to_string()
    })?;
    let required = [
        &raw.ledger_path,
        &raw.chromium,
        &raw.profile_root,
        &raw.fixture_origin,
        &raw.fixture_url,
        &raw.fixture_marker,
    ];
    if required.iter().any(|v| v.trim().is_empty())
        || !valid_hex(&raw.manifest_sha256, 64)
        || !valid_hex(&raw.manifest_public_key_hex, 64)
        || !valid_hex(&raw.manifest_signature_hex, 128)
    {
        return Err("denied: browser-worker settings incomplete (fail closed)".into());
    }
    for path_value in [&raw.ledger_path, &raw.chromium, &raw.profile_root] {
        if !std::path::Path::new(path_value).is_absolute() {
            return Err("denied: browser-worker settings paths must be absolute".into());
        }
    }
    let sandbox = match raw.sandbox.as_str() {
        "chromium" => crate::browser_worker::SandboxMode::Chromium,
        "bubblewrap" => {
            let bwrap = raw
                .bwrap_path
                .filter(|v| std::path::Path::new(v).is_absolute())
                .ok_or("denied: bubblewrap sandbox requires absolute bwrap_path")?;
            crate::browser_worker::SandboxMode::Bubblewrap {
                bwrap: PathBuf::from(bwrap),
            }
        }
        _ => return Err("denied: unknown browser-worker sandbox mode".into()),
    };
    let timeout_secs = raw.timeout_secs.unwrap_or(20);
    if !(1..=120).contains(&timeout_secs) {
        return Err("denied: browser-worker timeout out of bounds".into());
    }
    Ok(BrowserSettings {
        config: BrowserDispatchConfig {
            ledger_path: PathBuf::from(raw.ledger_path),
            worker: WorkerConfig {
                chromium: PathBuf::from(raw.chromium),
                profile_root: PathBuf::from(raw.profile_root),
                expected_manifest_sha256: raw.manifest_sha256,
                manifest_public_key_hex: raw.manifest_public_key_hex,
                manifest_signature_hex: raw.manifest_signature_hex,
                sandbox,
                max_dom_bytes: 4 * 1024 * 1024,
                timeout: Duration::from_secs(timeout_secs),
            },
        },
        fixture_origin: raw.fixture_origin,
        fixture_url: raw.fixture_url,
        fixture_marker: raw.fixture_marker,
    })
}

pub fn browser_settings_path() -> Result<PathBuf, String> {
    let base = directories::BaseDirs::new()
        .ok_or_else(|| "denied: config directory unavailable".to_string())?;
    Ok(base.config_dir().join("tara").join("browser-worker.json"))
}

pub fn dispatch_from_settings(bot_id: i64) -> Result<BrowserDispatchStatus, String> {
    let settings = load_browser_settings(&browser_settings_path()?)?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let action = BrowserDispatchAction {
        owner: "owner".into(),
        agent: format!("bot-{bot_id}"),
        session: format!("ui-dispatch-{bot_id}-{stamp}"),
        profile: format!("bot-{bot_id}-fixture"),
        origin: settings.fixture_origin,
        url: settings.fixture_url,
        marker: settings.fixture_marker,
    };
    dispatch_browser_action(&settings.config, &action)
}

#[cfg(test)]
mod tests {
    use super::*;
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
        let bytes = std::fs::read(&chromium).unwrap();
        let sha = crate::browser_manifest::sha256_bytes(&bytes);
        let key = crate::browser_manifest::generate_signing_key().unwrap();
        let sig =
            crate::browser_manifest::sign_manifest(&key.pkcs8, &sha, bytes.len() as u64).unwrap();
        let cfg = BrowserDispatchConfig {
            ledger_path: root.join("custody/ledger.db"),
            worker: WorkerConfig {
                expected_manifest_sha256: sha,
                manifest_public_key_hex: key.public_key_hex,
                manifest_signature_hex: sig,
                sandbox: crate::browser_worker::SandboxMode::Chromium,
                max_dom_bytes: 4 * 1024 * 1024,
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

    #[test]
    fn browser_dispatch_settings_file_required_and_fail_closed() {
        let root = std::env::temp_dir().join(format!("tara-m2-settings-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-worker.json");
        let json = format!(
            "{{\"ledger_path\":\"{}/ledger.db\",\"chromium\":\"/usr/bin/chromium-browser\",\"profile_root\":\"{}/profiles\",\"manifest_sha256\":\"{}\",\"manifest_public_key_hex\":\"{}\",\"manifest_signature_hex\":\"{}\",\"sandbox\":\"bubblewrap\",\"bwrap_path\":\"/usr/bin/bwrap\",\"fixture_origin\":\"https://127.0.0.1\",\"fixture_url\":\"http://127.0.0.1:18134/fixture\",\"fixture_marker\":\"M\",\"timeout_secs\":20}}",
            root.display(),
            root.display(),
            "a".repeat(64),
            "b".repeat(64),
            "c".repeat(128)
        );
        std::fs::write(&path, &json).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let settings = load_browser_settings(&path).unwrap();
        assert_eq!(settings.fixture_marker, "M");
        assert!(matches!(
            settings.config.worker.sandbox,
            crate::browser_worker::SandboxMode::Bubblewrap { .. }
        ));
        // Missing required signer field fails closed.
        std::fs::write(&path, "{\"ledger_path\":\"x\"}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(load_browser_settings(&path).is_err());
        // World-writable settings rejected.
        std::fs::write(&path, &json).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load_browser_settings(&path).is_err());
    }
}
