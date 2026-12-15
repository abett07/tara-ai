//! M2 UI/backend dispatch caller: user action -> custody claim ->
//! isolated worker spawn -> ingest gate -> UI status.
//! Non-loopback dispatch is exact-https-origin allowlist only
//! (settings `allowed_origins`), egress through the worker's
//! deny-by-default proxy. No credential is read or passed.

use crate::browser_custody_ledger::CustodyLedger;
use crate::browser_worker::{WorkerConfig, WorkerRequest, run_worker};
use std::path::PathBuf;
use std::time::Duration;

pub struct BrowserDispatchConfig {
    pub ledger_path: PathBuf,
    pub worker: WorkerConfig,
    /// Exact https origins allowed for live dispatch; empty keeps
    /// dispatch loopback-fixture only.
    pub allowed_origins: Vec<String>,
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
    let live = !loopback_host(&action.origin) || !loopback_host(&action.url);
    if live
        && !matches!(
            cfg.worker.sandbox,
            crate::browser_worker::SandboxMode::Bubblewrap { .. }
        )
    {
        return Err(
            "denied: live dispatch requires bubblewrap isolation (netns residual: proxy fence only)"
                .into(),
        );
    }
    if live
        && !crate::browser_worker::origin_allowlisted(
            &cfg.allowed_origins,
            &action.origin,
            &action.url,
        )
    {
        return Err(
            "denied: origin not in allowlist (local-fixture only until allowlisted)".into(),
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
    // Cold-restore fence wired into every dispatch: any live-looking
    // custody row left by a crashed prior incarnation is quarantined
    // to unknown (pause-no-resume) before this claim exists; a
    // tampered chain fails the dispatch closed.
    crate::browser_worker::cold_restore_pause(&mut ledger)?;
    let mut worker = cfg.worker.clone();
    worker.allowed_origins = cfg.allowed_origins.clone();
    let outcome = run_worker(
        &mut ledger,
        &worker,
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
            "Browser worker {state}: generation {}, exit {:?}, marker_found={}, result_digest={}. {}; no credential used.",
            outcome.generation,
            outcome.exit_code,
            outcome.marker_found,
            &outcome.result_digest[..12.min(outcome.result_digest.len())],
            if live {
                "Allowlisted live origin via deny-by-default egress proxy"
            } else {
                "Local fixture only"
            }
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
    pub allowed_origins: Vec<String>,
    /// Expected result marker per exact allowlisted origin. A live
    /// origin with no configured marker fails closed at execution
    /// (G3: marker_found is required for a Completed claim).
    pub allowed_origin_markers: std::collections::BTreeMap<String, String>,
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
    manifest_signer_epoch: Option<u64>,
    sandbox: String,
    bwrap_path: Option<String>,
    fixture_origin: String,
    fixture_url: String,
    fixture_marker: String,
    timeout_secs: Option<u64>,
    allowed_origins: Option<Vec<String>>,
    allowed_origins_review_expires_at: Option<i64>,
    allowed_origin_markers: Option<std::collections::BTreeMap<String, String>>,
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
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(
                "denied: browser-worker settings must be mode 0600 (signer root material)".into(),
            );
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
    let signer_epoch = raw.manifest_signer_epoch.unwrap_or(0);
    if signer_epoch == 0 {
        return Err("denied: browser-worker signer epoch missing or zero (fail closed)".into());
    }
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
    // Snap chrome is a shim (snapd confinement + auto-refresh swaps
    // bytes under the pin); only a real staged binary may be pinned.
    let chromium_path = std::path::Path::new(&raw.chromium);
    let snap_shim = raw.chromium.starts_with("/snap/")
        || raw.chromium == "/usr/bin/chromium-browser"
        || raw.chromium == "/bin/chromium-browser"
        || std::fs::canonicalize(chromium_path)
            .is_ok_and(|resolved| resolved.starts_with("/snap/") || resolved.ends_with("snapd"));
    if snap_shim {
        return Err(
            "denied: snap chromium shim cannot be pinned; provision a real chromium binary".into(),
        );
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
    let raw_origins = raw.allowed_origins.unwrap_or_default();
    if raw_origins.len() > 32 {
        return Err("denied: browser-worker origin allowlist too large".into());
    }
    let mut allowed_origins: Vec<String> = Vec::new();
    for entry in &raw_origins {
        let Some(normalized) = crate::browser_worker::normalize_allowed_origin(entry) else {
            return Err("denied: browser-worker allowlist entry not an exact https origin".into());
        };
        if !allowed_origins.contains(&normalized) {
            allowed_origins.push(normalized);
        }
    }
    if !allowed_origins.is_empty() {
        // Cross-origin review expiry: an allowlist without a live
        // review window is stale by definition and fails closed.
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        match raw.allowed_origins_review_expires_at {
            Some(expires_at) if expires_at > now => {}
            _ => {
                return Err(
                    "denied: allowed_origins review missing or expired (fail closed)".into(),
                );
            }
        }
        if !matches!(
            sandbox,
            crate::browser_worker::SandboxMode::Bubblewrap { .. }
        ) {
            return Err("denied: live allowlist requires bubblewrap sandbox".into());
        }
    }
    // Markers bind to exact allowlisted origins only: an unlisted,
    // unnormalized or oversized marker entry is a settings error and
    // fails closed rather than widening what execution may open.
    let allowed_origin_markers = raw.allowed_origin_markers.unwrap_or_default();
    if allowed_origin_markers.len() > 32
        || allowed_origin_markers.iter().any(|(origin, marker)| {
            crate::browser_worker::normalize_allowed_origin(origin).as_deref()
                != Some(origin.as_str())
                || !allowed_origins.contains(origin)
                || marker.is_empty()
                || marker.len() > 128
                || marker.chars().any(char::is_control)
        })
    {
        return Err(
            "denied: allowed_origin_markers must map exact allowlisted origins to bounded markers (fail closed)"
                .into(),
        );
    }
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
                signer_epoch,
                sandbox,
                allowed_origins: allowed_origins.clone(),
                max_dom_bytes: 4 * 1024 * 1024,
                timeout: Duration::from_secs(timeout_secs),
            },
            allowed_origins: allowed_origins.clone(),
        },
        allowed_origins,
        allowed_origin_markers,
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

/// Signer status for the settings UI: current epoch + public-key
/// fingerprint only. The private key is never read or shown here.
pub fn signer_status_message() -> String {
    let loaded = browser_settings_path().and_then(|path| load_browser_settings(&path));
    match loaded {
        Ok(settings) => {
            let epoch = settings.config.worker.signer_epoch;
            let public = &settings.config.worker.manifest_public_key_hex;
            format!(
                "Current signer epoch: {epoch}. Public key {}...{}.",
                &public[..8.min(public.len())],
                &public[public.len().saturating_sub(8)..]
            )
        }
        Err(e) => format!("Current signer epoch: unavailable ({e})"),
    }
}

fn write_0600_atomic(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write;
    let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
    let staged = (|| -> Result<(), String> {
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options
            .open(&tmp)
            .map_err(|e| format!("signer: cannot stage {}: {e}", path.display()))?;
        file.write_all(bytes)
            .map_err(|e| format!("signer: cannot write {}: {e}", path.display()))?;
        file.sync_all()
            .map_err(|e| format!("signer: cannot fsync {}: {e}", path.display()))?;
        drop(file);
        std::fs::rename(&tmp, path)
            .map_err(|e| format!("signer: cannot commit {}: {e}", path.display()))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
                .map_err(|e| format!("signer: cannot chmod 0600 {}: {e}", path.display()))?;
        }
        Ok(())
    })();
    if staged.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    staged
}

fn pem_pkcs8(pkcs8: &[u8]) -> Vec<u8> {
    use base64::Engine;
    let encoded = base64::engine::general_purpose::STANDARD.encode(pkcs8);
    let mut pem = String::from("-----BEGIN PRIVATE KEY-----\n");
    let bytes = encoded.as_bytes();
    let mut offset = 0;
    while offset < bytes.len() {
        let end = (offset + 64).min(bytes.len());
        pem.push_str(std::str::from_utf8(&bytes[offset..end]).unwrap_or(""));
        pem.push('\n');
        offset = end;
    }
    pem.push_str("-----END PRIVATE KEY-----\n");
    pem.into_bytes()
}

/// Signer-rotation UI action, wired to the existing fence/script
/// semantics (`validate_signer_rotation` +
/// scripts/provision-browser-signer.py --rotate): epoch+1 with a
/// FRESH key (same-key denied), old key archived 0600 as
/// retired-epoch<old>.pem and revoked by moving settings to the new
/// epoch, settings compare-and-swap on the exact bytes read. The old
/// private key is archived by rename, never read; no private key is
/// printed or returned.
pub fn rotate_browser_signer() -> Result<String, String> {
    let settings_path = browser_settings_path()?;
    rotate_signer_at(
        &settings_path,
        crate::browser_manifest::generate_signing_key,
    )
}

fn rotate_signer_at(
    settings_path: &std::path::Path,
    generate: impl FnOnce() -> Result<crate::browser_manifest::SigningMaterial, String>,
) -> Result<String, String> {
    rotate_signer_inner(settings_path, generate, &mut || {})
}

fn rotate_signer_inner(
    settings_path: &std::path::Path,
    generate: impl FnOnce() -> Result<crate::browser_manifest::SigningMaterial, String>,
    pre_commit: &mut dyn FnMut(),
) -> Result<String, String> {
    let settings = load_browser_settings(settings_path)?;
    let old_epoch = settings.config.worker.signer_epoch;
    let old_public = settings.config.worker.manifest_public_key_hex.clone();
    let chromium = settings.config.worker.chromium.clone();
    let pinned_sha = settings.config.worker.expected_manifest_sha256.clone();
    let settings_bytes =
        std::fs::read(settings_path).map_err(|e| format!("signer: cannot read settings: {e}"))?;
    let settings_hash = crate::browser_manifest::sha256_bytes(&settings_bytes);
    let mut settings_value: serde_json::Value = serde_json::from_slice(&settings_bytes)
        .map_err(|_| "denied: browser-worker settings malformed (fail closed)".to_string())?;

    let config_dir = settings_path
        .parent()
        .ok_or("denied: browser-worker settings path has no parent")?;
    let signer_dir = config_dir.join("signer");
    let key_path = signer_dir.join("browser-manifest-signing-key.pem");
    let meta_path = signer_dir.join("browser-manifest-signer.json");
    let retired_path = signer_dir.join(format!("retired-epoch{old_epoch}.pem"));
    if retired_path.exists() {
        return Err(format!(
            "denied: retired epoch {old_epoch} archive already exists (refusing to overwrite)"
        ));
    }
    let key_metadata = std::fs::metadata(&key_path)
        .map_err(|_| "denied: signer key not provisioned (fail closed)".to_string())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if !key_metadata.is_file() || key_metadata.permissions().mode() & 0o077 != 0 {
            return Err("denied: signer key must be a regular file mode 0600".into());
        }
    }
    let meta_bytes = std::fs::read(&meta_path)
        .map_err(|_| "denied: signer metadata missing (fail closed)".to_string())?;
    let mut meta_value: serde_json::Value = serde_json::from_slice(&meta_bytes)
        .map_err(|_| "denied: signer metadata malformed (fail closed)".to_string())?;
    if meta_value.get("epoch").and_then(|v| v.as_u64()) != Some(old_epoch)
        || meta_value.get("public_key_hex").and_then(|v| v.as_str()) != Some(old_public.as_str())
    {
        return Err(
            "denied: signer metadata does not match settings epoch/key (fail closed)".into(),
        );
    }

    let chromium_bytes = std::fs::read(&chromium)
        .map_err(|e| format!("signer: cannot read pinned browser binary: {e}"))?;
    let chromium_sha = crate::browser_manifest::sha256_bytes(&chromium_bytes);
    if chromium_sha != pinned_sha {
        return Err(
            "denied: pinned browser binary changed; re-provision same epoch before rotating".into(),
        );
    }
    let new_epoch = old_epoch
        .checked_add(1)
        .ok_or("denied: signer epoch overflow (fail closed)")?;
    let material = generate()?;
    // Fence: epoch+1 and a fresh root key. Same-key "rotation" is
    // denied here and surfaced verbatim to the UI; nothing mutated yet.
    crate::browser_manifest::validate_signer_rotation(
        old_epoch,
        &old_public,
        new_epoch,
        &material.public_key_hex,
    )?;
    let signature = crate::browser_manifest::sign_manifest(
        &material.pkcs8,
        &chromium_sha,
        chromium_bytes.len() as u64,
        new_epoch,
    )?;

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    if let Some(object) = settings_value.as_object_mut() {
        object.insert(
            "manifest_public_key_hex".into(),
            serde_json::Value::String(material.public_key_hex.clone()),
        );
        object.insert(
            "manifest_signature_hex".into(),
            serde_json::Value::String(signature),
        );
        object.insert(
            "manifest_signer_epoch".into(),
            serde_json::Value::Number(new_epoch.into()),
        );
    } else {
        return Err("denied: browser-worker settings malformed (fail closed)".into());
    }
    if let Some(object) = meta_value.as_object_mut() {
        object.insert("epoch".into(), serde_json::Value::Number(new_epoch.into()));
        object.insert(
            "public_key_hex".into(),
            serde_json::Value::String(material.public_key_hex.clone()),
        );
        object.insert(
            "provisioned_at".into(),
            serde_json::Value::Number(now.into()),
        );
        object.insert(
            "manifest_sha256".into(),
            serde_json::Value::String(chromium_sha),
        );
        object.insert(
            "manifest_len".into(),
            serde_json::Value::Number((chromium_bytes.len() as u64).into()),
        );
    } else {
        return Err("denied: signer metadata malformed (fail closed)".into());
    }
    let new_settings = serde_json::to_vec_pretty(&settings_value)
        .map_err(|e| format!("signer: cannot encode settings: {e}"))?;
    let new_meta = serde_json::to_vec_pretty(&meta_value)
        .map_err(|e| format!("signer: cannot encode signer metadata: {e}"))?;
    let new_key_pem = pem_pkcs8(&material.pkcs8);

    pre_commit();
    // Settings CAS: refuse if settings changed since they were read.
    let current_hash = std::fs::read(settings_path)
        .map(|bytes| crate::browser_manifest::sha256_bytes(&bytes))
        .unwrap_or_default();
    if current_hash != settings_hash {
        return Err(
            "denied: browser-worker settings changed during rotation (CAS conflict)".into(),
        );
    }

    // Archive old key by rename (never read), then commit new key,
    // metadata, and finally settings (the revocation commit point).
    std::fs::rename(&key_path, &retired_path)
        .map_err(|e| format!("signer: cannot archive old key 0600: {e}"))?;
    let commit = (|| -> Result<(), String> {
        write_0600_atomic(&key_path, &new_key_pem)?;
        write_0600_atomic(&meta_path, &new_meta)?;
        let hash_now = std::fs::read(settings_path)
            .map(|bytes| crate::browser_manifest::sha256_bytes(&bytes))
            .unwrap_or_default();
        if hash_now != settings_hash {
            return Err(
                "denied: browser-worker settings changed during rotation (CAS conflict)".into(),
            );
        }
        write_0600_atomic(settings_path, &new_settings)
    })();
    if let Err(error) = commit {
        // Best-effort rollback to the old root; settings were not
        // committed, so the old epoch remains the configured root.
        let _ = write_0600_atomic(&meta_path, &meta_bytes);
        let _ = std::fs::remove_file(&key_path);
        let _ = std::fs::rename(&retired_path, &key_path);
        return Err(error);
    }
    Ok(format!(
        "Signer rotated: epoch {old_epoch} -> {new_epoch} with a fresh key. Old epoch {old_epoch} key archived 0600 as retired-epoch{old_epoch}.pem and revoked (settings now epoch {new_epoch}); rerun the dispatch receipt to verify. Private key not shown."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    pub fn setup_pub(
        name: &str,
        body: &str,
    ) -> (PathBuf, BrowserDispatchConfig, BrowserDispatchAction) {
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
        let sig = crate::browser_manifest::sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 1)
            .unwrap();
        let cfg = BrowserDispatchConfig {
            ledger_path: root.join("custody/ledger.db"),
            worker: WorkerConfig {
                expected_manifest_sha256: sha,
                manifest_public_key_hex: key.public_key_hex,
                manifest_signature_hex: sig,
                signer_epoch: 1,
                sandbox: crate::browser_worker::SandboxMode::Chromium,
                allowed_origins: Vec::new(),
                max_dom_bytes: 4 * 1024 * 1024,
                chromium,
                profile_root: root.join("profiles"),
                timeout: Duration::from_secs(10),
            },
            allowed_origins: Vec::new(),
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
        let (_root, cfg, action) = setup_pub("ok", "echo '<html>M2-DISPATCH-MARKER</html>'");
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
        let (root, cfg, mut action) =
            setup_pub("live", "touch \"$HOME/ran\"; echo M2-DISPATCH-MARKER");
        action.origin = "https://example.com".into();
        action.url = "https://example.com/".into();
        let err = dispatch_browser_action(&cfg, &action).unwrap_err();
        assert!(
            err.contains("bubblewrap") || err.contains("local-fixture only"),
            "{err}"
        );
        assert!(!root.join("profiles").exists(), "worker never spawned");
    }

    #[test]
    fn browser_dispatch_allowlisted_live_origin_spawns_and_unlisted_denied() {
        let (_root, mut cfg, mut action) =
            setup_pub("allow", "echo '<html>M2-DISPATCH-MARKER</html>'");
        cfg.allowed_origins = vec!["https://example.com".into()];
        cfg.worker.sandbox = crate::browser_worker::SandboxMode::Bubblewrap {
            bwrap: PathBuf::from("/usr/bin/bwrap"),
        };
        action.origin = "https://example.com".into();
        action.url = "https://example.com/".into();
        let status = dispatch_browser_action(&cfg, &action).unwrap();
        assert!(status.marker_found);
        assert!(
            status.ui_message.contains("Allowlisted"),
            "{}",
            status.ui_message
        );
        // Same config, unlisted origin: denied before spawn.
        let (root2, mut cfg2, mut action2) = setup_pub("unlisted", "echo M2-DISPATCH-MARKER");
        cfg2.allowed_origins = vec!["https://example.com".into()];
        cfg2.worker.sandbox = crate::browser_worker::SandboxMode::Bubblewrap {
            bwrap: PathBuf::from("/usr/bin/bwrap"),
        };
        action2.origin = "https://evil.example".into();
        action2.url = "https://evil.example/".into();
        let err = dispatch_browser_action(&cfg2, &action2).unwrap_err();
        assert!(err.contains("allowlist"), "{err}");
        assert!(!root2.join("profiles").exists(), "worker never spawned");
        // Allowlist entry must not widen to subdomains or other ports.
        let (_r3, mut cfg3, mut action3) = setup_pub("subdom", "echo M2-DISPATCH-MARKER");
        cfg3.allowed_origins = vec!["https://example.com".into()];
        cfg3.worker.sandbox = crate::browser_worker::SandboxMode::Bubblewrap {
            bwrap: PathBuf::from("/usr/bin/bwrap"),
        };
        action3.origin = "https://sub.example.com".into();
        action3.url = "https://sub.example.com/".into();
        assert!(dispatch_browser_action(&cfg3, &action3).is_err());
    }

    #[test]
    fn browser_dispatch_pin_mismatch_fails_closed() {
        let (_root, mut cfg, action) = setup_pub("pin", "echo M2-DISPATCH-MARKER");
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
            "{{\"ledger_path\":\"{}/ledger.db\",\"chromium\":\"/opt/chromium/chrome\",\"profile_root\":\"{}/profiles\",\"manifest_sha256\":\"{}\",\"manifest_public_key_hex\":\"{}\",\"manifest_signature_hex\":\"{}\",\"manifest_signer_epoch\":1,\"sandbox\":\"bubblewrap\",\"bwrap_path\":\"/usr/bin/bwrap\",\"fixture_origin\":\"https://127.0.0.1\",\"fixture_url\":\"http://127.0.0.1:18134/fixture\",\"fixture_marker\":\"M\",\"timeout_secs\":20,\"allowed_origins\":[\"https://example.com\"],\"allowed_origins_review_expires_at\":4102444800}}",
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
        assert_eq!(
            settings.allowed_origins,
            vec!["https://example.com".to_string()]
        );
        assert_eq!(settings.config.allowed_origins, settings.allowed_origins);
        assert!(matches!(
            settings.config.worker.sandbox,
            crate::browser_worker::SandboxMode::Bubblewrap { .. }
        ));
        // Missing required signer field fails closed.
        std::fs::write(&path, "{\"ledger_path\":\"x\"}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(load_browser_settings(&path).is_err());
        // Wildcard / http / IP-literal / path allowlist entries rejected.
        for bad in [
            "https://*.example.com",
            "http://example.com",
            "https://93.184.216.34",
            "https://example.com/path",
            "https://localhost",
        ] {
            let bad_json = json.replace("https://example.com", bad);
            std::fs::write(&path, &bad_json).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert!(
                load_browser_settings(&path).is_err(),
                "bad origin {bad} accepted"
            );
        }
        // Marker map: exact allowlisted origin accepted; unlisted
        // origin or empty marker fails closed.
        let with_marker = json.replace(
            "4102444800}",
            "4102444800,\"allowed_origin_markers\":{\"https://example.com\":\"Example Domain\"}}",
        );
        std::fs::write(&path, &with_marker).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let settings = load_browser_settings(&path).unwrap();
        assert_eq!(
            settings
                .allowed_origin_markers
                .get("https://example.com")
                .map(String::as_str),
            Some("Example Domain")
        );
        for bad in [
            with_marker.replace(
                "https://example.com\":\"Example",
                "https://example.org\":\"Example",
            ),
            with_marker.replace("\"Example Domain\"", "\"\""),
        ] {
            std::fs::write(&path, &bad).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
            assert!(load_browser_settings(&path).is_err());
        }
        // World-writable settings rejected.
        std::fs::write(&path, &json).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(load_browser_settings(&path).is_err());
    }
    #[test]
    fn browser_dispatch_real_live_site_allowlisted() {
        let Ok(settings_path) = std::env::var("TARA_LIVE_SETTINGS") else {
            return;
        };
        let settings = load_browser_settings(std::path::Path::new(&settings_path)).unwrap();
        assert!(
            !settings.allowed_origins.is_empty(),
            "live run needs allowlist"
        );
        let action = BrowserDispatchAction {
            owner: "owner-live".into(),
            agent: "agent-live".into(),
            session: format!("live-{}", std::process::id()),
            profile: "profile-live".into(),
            origin: settings.fixture_origin.clone(),
            url: settings.fixture_url.clone(),
            marker: settings.fixture_marker.clone(),
        };
        let status = dispatch_browser_action(&settings.config, &action).unwrap();
        println!(
            "LIVE_SITE state={} generation={} exit={:?} marker_found={} msg={}",
            status.state,
            status.generation,
            status.exit_code,
            status.marker_found,
            status.ui_message
        );
        assert!(status.marker_found, "live marker missing: {status:?}");
        assert_eq!(status.exit_code, Some(0));
    }
}

#[cfg(test)]
mod m2_residuals_tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn settings_json(root: &std::path::Path, chromium: &str, sandbox: &str, extra: &str) -> String {
        format!(
            "{{\"ledger_path\":\"{}/ledger.db\",\"chromium\":\"{chromium}\",\"profile_root\":\"{}/profiles\",\"manifest_sha256\":\"{}\",\"manifest_public_key_hex\":\"{}\",\"manifest_signature_hex\":\"{}\",\"manifest_signer_epoch\":2,\"sandbox\":\"{sandbox}\",\"bwrap_path\":\"/usr/bin/bwrap\",\"fixture_origin\":\"https://127.0.0.1\",\"fixture_url\":\"http://127.0.0.1:18134/fixture\",\"fixture_marker\":\"M\",\"timeout_secs\":20{extra}}}",
            root.display(),
            root.display(),
            "a".repeat(64),
            "b".repeat(64),
            "c".repeat(128)
        )
    }

    #[test]
    fn browser_m2_residuals_settings_fail_closed() {
        let root = std::env::temp_dir().join(format!("tara-m2-resid-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("browser-worker.json");
        let write = |json: &str, mode: u32| {
            std::fs::write(&path, json).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(mode)).unwrap();
        };
        let live = ",\"allowed_origins\":[\"https://example.com\"],\"allowed_origins_review_expires_at\":4102444800";
        // Snap shim rejected even with bubblewrap + live review.
        write(
            &settings_json(&root, "/snap/bin/chromium", "bubblewrap", live),
            0o600,
        );
        assert!(load_browser_settings(&path).err().unwrap().contains("snap"));
        write(
            &settings_json(&root, "/usr/bin/chromium-browser", "bubblewrap", live),
            0o600,
        );
        assert!(load_browser_settings(&path).is_err());
        // Group-readable signer settings rejected.
        write(
            &settings_json(&root, "/opt/chromium/chrome", "bubblewrap", live),
            0o640,
        );
        assert!(load_browser_settings(&path).is_err());
        // Live allowlist without review expiry rejected.
        write(
            &settings_json(
                &root,
                "/opt/chromium/chrome",
                "bubblewrap",
                ",\"allowed_origins\":[\"https://example.com\"]",
            ),
            0o600,
        );
        assert!(
            load_browser_settings(&path)
                .err()
                .unwrap()
                .contains("review")
        );
        // Expired review rejected.
        write(
            &settings_json(
                &root,
                "/opt/chromium/chrome",
                "bubblewrap",
                ",\"allowed_origins\":[\"https://example.com\"],\"allowed_origins_review_expires_at\":1",
            ),
            0o600,
        );
        assert!(load_browser_settings(&path).is_err());
        // Live allowlist with chromium-only sandbox rejected.
        write(
            &settings_json(&root, "/opt/chromium/chrome", "chromium", live),
            0o600,
        );
        assert!(
            load_browser_settings(&path)
                .err()
                .unwrap()
                .contains("bubblewrap")
        );
        // Punycode origin rejected.
        write(
            &settings_json(
                &root,
                "/opt/chromium/chrome",
                "bubblewrap",
                ",\"allowed_origins\":[\"https://xn--exmple-cua.com\"],\"allowed_origins_review_expires_at\":4102444800",
            ),
            0o600,
        );
        assert!(load_browser_settings(&path).is_err());
        // Good live config loads.
        write(
            &settings_json(&root, "/opt/chromium/chrome", "bubblewrap", live),
            0o600,
        );
        assert!(load_browser_settings(&path).is_ok());
        let _ = writeln!(std::io::sink());
    }

    #[test]
    fn browser_m2_residuals_live_dispatch_requires_bubblewrap() {
        let (root, mut cfg, mut action) =
            tests::setup_pub("livebwrap", "echo '<html>M2-DISPATCH-MARKER</html>'");
        cfg.allowed_origins = vec!["https://example.com".into()];
        action.origin = "https://example.com".into();
        action.url = "https://example.com/".into();
        let err = dispatch_browser_action(&cfg, &action).unwrap_err();
        assert!(err.contains("bubblewrap"), "{err}");
        assert!(!root.join("profiles").exists(), "worker never spawned");
    }

    fn setup_signer_rotation(name: &str) -> (PathBuf, PathBuf, String) {
        let root =
            std::env::temp_dir().join(format!("tara-m2-signer-ui-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let config = root.join("config/tara");
        let signer = config.join("signer");
        std::fs::create_dir_all(&signer).unwrap();
        let chromium = root.join("fake-chromium");
        std::fs::write(&chromium, b"synthetic-browser-bytes").unwrap();
        let bytes = std::fs::read(&chromium).unwrap();
        let sha = crate::browser_manifest::sha256_bytes(&bytes);
        let key = crate::browser_manifest::generate_signing_key().unwrap();
        let sig = crate::browser_manifest::sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 1)
            .unwrap();
        let settings = serde_json::json!({
            "ledger_path": root.join("custody/ledger.db").to_string_lossy(),
            "chromium": chromium.to_string_lossy(),
            "profile_root": root.join("profiles").to_string_lossy(),
            "manifest_sha256": sha,
            "manifest_public_key_hex": key.public_key_hex,
            "manifest_signature_hex": sig,
            "manifest_signer_epoch": 1,
            "sandbox": "chromium",
            "fixture_origin": "https://127.0.0.1",
            "fixture_url": "http://127.0.0.1:18134/fixture",
            "fixture_marker": "M2-DISPATCH-MARKER",
            "timeout_secs": 20,
            "allowed_origins": []
        });
        let settings_path = config.join("browser-worker.json");
        std::fs::write(
            &settings_path,
            serde_json::to_vec_pretty(&settings).unwrap(),
        )
        .unwrap();
        std::fs::set_permissions(&settings_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let key_path = signer.join("browser-manifest-signing-key.pem");
        std::fs::write(&key_path, b"synthetic-old-key-not-real").unwrap();
        std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        let meta = serde_json::json!({
            "epoch": 1,
            "public_key_hex": key.public_key_hex,
            "delegate": "synthetic test",
            "provisioned_at": 1,
            "chromium": chromium.to_string_lossy(),
            "manifest_sha256": sha,
            "manifest_len": bytes.len()
        });
        let meta_path = signer.join("browser-manifest-signer.json");
        std::fs::write(&meta_path, serde_json::to_vec_pretty(&meta).unwrap()).unwrap();
        std::fs::set_permissions(&meta_path, std::fs::Permissions::from_mode(0o600)).unwrap();
        (root, settings_path, key.public_key_hex)
    }

    #[test]
    fn browser_signer_rotation_ui_rotates_epoch_plus_one_archives_old_0600() {
        let (root, settings_path, old_public) = setup_signer_rotation("rotate");
        let message = rotate_signer_at(
            &settings_path,
            crate::browser_manifest::generate_signing_key,
        )
        .unwrap();
        assert!(message.contains("epoch 1 -> 2"), "{message}");
        assert!(message.contains("archived 0600"), "{message}");
        assert!(message.contains("revoked"), "{message}");
        let loaded = load_browser_settings(&settings_path).unwrap();
        assert_eq!(loaded.config.worker.signer_epoch, 2);
        assert_ne!(loaded.config.worker.manifest_public_key_hex, old_public);
        let signer = root.join("config/tara/signer");
        let retired = signer.join("retired-epoch1.pem");
        assert_eq!(
            std::fs::read(&retired).unwrap(),
            b"synthetic-old-key-not-real"
        );
        assert_eq!(
            std::fs::metadata(&retired).unwrap().permissions().mode() & 0o777,
            0o600
        );
        let new_key = signer.join("browser-manifest-signing-key.pem");
        assert_eq!(
            std::fs::metadata(&new_key).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert!(
            String::from_utf8_lossy(&std::fs::read(&new_key).unwrap())
                .contains("BEGIN PRIVATE KEY")
        );
        assert_eq!(
            std::fs::metadata(&settings_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o600
        );
        let meta: serde_json::Value = serde_json::from_slice(
            &std::fs::read(signer.join("browser-manifest-signer.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(meta["epoch"], 2);
    }

    #[test]
    fn browser_signer_rotation_ui_same_key_denied_settings_unchanged() {
        let (root, settings_path, old_public) = setup_signer_rotation("samekey");
        let before = std::fs::read(&settings_path).unwrap();
        let same = old_public.clone();
        let error = rotate_signer_at(&settings_path, move || {
            Ok(crate::browser_manifest::SigningMaterial {
                pkcs8: Vec::new(),
                public_key_hex: same,
            })
        })
        .unwrap_err();
        assert!(error.contains("fresh root key"), "{error}");
        assert_eq!(std::fs::read(&settings_path).unwrap(), before);
        let signer = root.join("config/tara/signer");
        assert!(!signer.join("retired-epoch1.pem").exists());
        assert_eq!(
            std::fs::read(signer.join("browser-manifest-signing-key.pem")).unwrap(),
            b"synthetic-old-key-not-real"
        );
    }

    #[test]
    fn browser_signer_rotation_ui_cas_conflict_denied_no_mutation() {
        let (root, settings_path, _old_public) = setup_signer_rotation("cas");
        let mutate_path = settings_path.clone();
        let error = rotate_signer_inner(
            &settings_path,
            crate::browser_manifest::generate_signing_key,
            &mut move || {
                let mut bytes = std::fs::read(&mutate_path).unwrap();
                bytes.push(b'\n');
                std::fs::write(&mutate_path, bytes).unwrap();
                std::fs::set_permissions(&mutate_path, std::fs::Permissions::from_mode(0o600))
                    .unwrap();
            },
        )
        .unwrap_err();
        assert!(error.contains("CAS conflict"), "{error}");
        let signer = root.join("config/tara/signer");
        assert!(!signer.join("retired-epoch1.pem").exists());
        assert_eq!(
            std::fs::read(signer.join("browser-manifest-signing-key.pem")).unwrap(),
            b"synthetic-old-key-not-real"
        );
        assert_eq!(
            load_browser_settings(&settings_path)
                .unwrap()
                .config
                .worker
                .signer_epoch,
            1
        );
    }

    #[test]
    fn browser_m2_residuals_signer_rotation_fence() {
        let old = "a".repeat(64);
        let new = "b".repeat(64);
        assert!(crate::browser_manifest::validate_signer_rotation(1, &old, 2, &new).is_ok());
        assert!(crate::browser_manifest::validate_signer_rotation(1, &old, 2, &old).is_err());
        assert!(crate::browser_manifest::validate_signer_rotation(1, &old, 3, &new).is_err());
        assert!(crate::browser_manifest::validate_signer_rotation(2, &old, 1, &new).is_err());
        assert!(crate::browser_manifest::validate_signer_rotation(0, &old, 1, &new).is_err());
        assert!(crate::browser_manifest::validate_signer_rotation(1, "zz", 2, &new).is_err());
    }
}

#[cfg(test)]
mod broker_dispatch_tests {
    use super::*;
    #[test]
    fn browser_broker_dispatch_cold_fence_quarantines_stale_claim() {
        // Pre-seed ledger file with a live-looking claim from a
        // crashed incarnation, then dispatch: cold fence must
        // quarantine it (old tuple can never ingest) while the new
        // dispatch completes.
        let (_root, cfg, action) =
            tests::setup_pub("coldfence", "echo '<html>M2-DISPATCH-MARKER</html>'");
        std::fs::create_dir_all(cfg.ledger_path.parent().unwrap()).unwrap();
        let stale = {
            let mut ledger = CustodyLedger::open(&cfg.ledger_path).unwrap();
            ledger
                .claim(&crate::browser_custody_ledger::ClaimRequest {
                    owner: "owner-1",
                    agent: "agent-a",
                    session: "stale-session",
                    profile: "profile-stale",
                    origin: "https://127.0.0.1",
                    manifest_sha256: &cfg.worker.expected_manifest_sha256,
                    expected_manifest_sha256: &cfg.worker.expected_manifest_sha256,
                })
                .unwrap()
        };
        let status = dispatch_browser_action(&cfg, &action).unwrap();
        assert!(status.marker_found);
        assert!(
            status.ui_message.contains("result_digest="),
            "{}",
            status.ui_message
        );
        let mut ledger = CustodyLedger::open(&cfg.ledger_path).unwrap();
        assert!(
            ledger.authorize_dispatch(&stale).is_err(),
            "stale quarantined"
        );
        assert!(ledger.ingest_result(&stale).is_err());
    }
}

#[cfg(test)]
mod native_receipt_tests {
    use super::*;

    /// Native enforcing receipt, env-gated on provisioned settings
    /// (TARA_NATIVE_SETTINGS=<browser-worker.json>): cold-restore
    /// quarantine of a stale claim, loopback fixture dispatch,
    /// allowlisted live dispatch when configured, and revoke
    /// fail-closed ingest. Early-returns without the env var so the
    /// default suite never touches the provisioned signer/settings.
    #[test]
    fn browser_dispatch_native_enforcing_receipt() {
        let Ok(settings_path) = std::env::var("TARA_NATIVE_SETTINGS") else {
            return;
        };
        let settings = load_browser_settings(std::path::Path::new(&settings_path)).unwrap();
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let uniq = format!("{}-{stamp}", std::process::id());
        let stale = {
            if let Some(parent) = settings.config.ledger_path.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            let mut ledger = CustodyLedger::open(&settings.config.ledger_path).unwrap();
            ledger
                .claim(&crate::browser_custody_ledger::ClaimRequest {
                    owner: "owner-native",
                    agent: "agent-native",
                    session: &format!("native-stale-{uniq}"),
                    profile: &format!("native-stale-{uniq}"),
                    origin: &settings.fixture_origin,
                    manifest_sha256: &settings.config.worker.expected_manifest_sha256,
                    expected_manifest_sha256: &settings.config.worker.expected_manifest_sha256,
                })
                .unwrap()
        };
        let action = BrowserDispatchAction {
            owner: "owner-native".into(),
            agent: "agent-native".into(),
            session: format!("native-fixture-{uniq}"),
            profile: format!("native-fixture-{uniq}"),
            origin: settings.fixture_origin.clone(),
            url: settings.fixture_url.clone(),
            marker: settings.fixture_marker.clone(),
        };
        let status = dispatch_browser_action(&settings.config, &action).unwrap();
        println!(
            "NATIVE_DISPATCH state={} generation={} exit={:?} marker_found={} msg={}",
            status.state,
            status.generation,
            status.exit_code,
            status.marker_found,
            status.ui_message
        );
        assert_eq!(status.state, "completed");
        assert!(status.marker_found);
        assert_eq!(status.exit_code, Some(0));
        {
            let mut ledger = CustodyLedger::open(&settings.config.ledger_path).unwrap();
            assert!(
                ledger.authorize_dispatch(&stale).is_err(),
                "stale quarantined"
            );
            assert!(ledger.ingest_result(&stale).is_err(), "stale cannot ingest");
            println!(
                "NATIVE_COLD_RESTORE stale_generation={} quarantined=true",
                stale.generation
            );
        }
        if settings
            .allowed_origins
            .iter()
            .any(|o| o == "https://example.com")
        {
            let live = BrowserDispatchAction {
                owner: "owner-native".into(),
                agent: "agent-native".into(),
                session: format!("native-live-{uniq}"),
                profile: format!("native-live-{uniq}"),
                origin: "https://example.com".into(),
                url: "https://example.com/".into(),
                marker: "Example Domain".into(),
            };
            let live_status = dispatch_browser_action(&settings.config, &live).unwrap();
            println!(
                "NATIVE_LIVE state={} generation={} exit={:?} marker_found={} msg={}",
                live_status.state,
                live_status.generation,
                live_status.exit_code,
                live_status.marker_found,
                live_status.ui_message
            );
            assert!(live_status.marker_found);
            assert_eq!(live_status.exit_code, Some(0));
        }
        let mut ledger = CustodyLedger::open(&settings.config.ledger_path).unwrap();
        crate::browser_worker::cold_restore_pause(&mut ledger).unwrap();
        let mut worker_cfg = settings.config.worker.clone();
        worker_cfg.allowed_origins = settings.allowed_origins.clone();
        let session = format!("native-revoke-{uniq}");
        let profile = format!("native-revoke-{uniq}");
        let mut running = crate::browser_worker::spawn_worker(
            &mut ledger,
            &worker_cfg,
            &crate::browser_worker::WorkerRequest {
                owner: "owner-native",
                agent: "agent-native",
                session: &session,
                profile: &profile,
                origin: &settings.fixture_origin,
                url: &settings.fixture_url,
            },
        )
        .unwrap();
        let revoked = running.revoke_and_kill(&mut ledger).unwrap();
        let ingest = running.wait_ingest(&mut ledger, &settings.fixture_marker);
        println!(
            "NATIVE_REVOKE generation={} ingest_denied={}",
            revoked.generation,
            ingest.is_err()
        );
        assert!(ingest.is_err(), "revoked generation cannot ingest");
        assert!(ledger.authorize_dispatch(&revoked).is_err());
        let _ = running.cleanup_profile();
    }

    /// Real separate-process cold restart, env-gated like the native
    /// receipt above. Phase "spawn" (TARA_COLD_PHASE=spawn,
    /// TARA_COLD_STATE=<path>): cold-restore, spawn the fixture
    /// worker, durably record the exact custody tuple, then abort
    /// this process without wait_ingest/revoke/cleanup -- a crashed
    /// incarnation leaving a live-looking reserved row. Phase
    /// "verify" in a brand-new process: reopen the ledger,
    /// cold-restore quarantine must deny authorize+ingest for the
    /// recorded tuple, then a fresh fixture dispatch completes.
    #[test]
    fn browser_dispatch_native_cold_restart_separate_process() {
        let Ok(settings_path) = std::env::var("TARA_NATIVE_SETTINGS") else {
            return;
        };
        let Ok(phase) = std::env::var("TARA_COLD_PHASE") else {
            return;
        };
        let state_path = std::env::var("TARA_COLD_STATE").unwrap();
        let settings = load_browser_settings(std::path::Path::new(&settings_path)).unwrap();
        if phase == "spawn" {
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let uniq = format!("{}-{stamp}", std::process::id());
            let session = format!("native-cold-{uniq}");
            let profile = format!("native-cold-{uniq}");
            let mut ledger = CustodyLedger::open(&settings.config.ledger_path).unwrap();
            crate::browser_worker::cold_restore_pause(&mut ledger).unwrap();
            let mut worker_cfg = settings.config.worker.clone();
            worker_cfg.allowed_origins = settings.allowed_origins.clone();
            let running = crate::browser_worker::spawn_worker(
                &mut ledger,
                &worker_cfg,
                &crate::browser_worker::WorkerRequest {
                    owner: "owner-native",
                    agent: "agent-native",
                    session: &session,
                    profile: &profile,
                    origin: &settings.fixture_origin,
                    url: &settings.fixture_url,
                },
            )
            .unwrap();
            let claim = running.claim().clone();
            let record = format!(
                "{}|{}|{}|{}|{}|{}|{}\n",
                claim.ledger_id,
                claim.owner,
                claim.agent,
                claim.session,
                claim.generation,
                claim.revision,
                profile
            );
            std::fs::write(&state_path, &record).unwrap();
            println!(
                "COLD_SPAWN pid={} generation={} revision={} session={} aborting_without_ingest=true",
                std::process::id(),
                claim.generation,
                claim.revision,
                claim.session
            );
            use std::io::Write;
            let _ = std::io::stdout().flush();
            // Crashed incarnation: no wait_ingest, no revoke, no
            // profile cleanup, ledger connection never closed cleanly.
            std::process::abort();
        }
        assert_eq!(phase, "verify");
        let record = std::fs::read_to_string(&state_path).unwrap();
        let f: Vec<&str> = record.trim().split('|').collect();
        assert_eq!(f.len(), 7);
        let stale = crate::browser_custody_ledger::CustodyClaim {
            ledger_id: f[0].parse().unwrap(),
            owner: f[1].into(),
            agent: f[2].into(),
            session: f[3].into(),
            generation: f[4].parse().unwrap(),
            revision: f[5].parse().unwrap(),
        };
        let profile = f[6].to_string();
        let mut ledger = CustodyLedger::open(&settings.config.ledger_path).unwrap();
        let quarantined = crate::browser_worker::cold_restore_pause(&mut ledger).unwrap();
        let authorize_denied = ledger.authorize_dispatch(&stale).is_err();
        let ingest_denied = ledger.ingest_result(&stale).is_err();
        println!(
            "COLD_VERIFY pid={} generation={} quarantined_rows={} authorize_denied={} ingest_denied={}",
            std::process::id(),
            stale.generation,
            quarantined,
            authorize_denied,
            ingest_denied
        );
        assert!(quarantined >= 1, "cold restore quarantined the crashed row");
        assert!(authorize_denied, "crashed generation cannot dispatch");
        assert!(ingest_denied, "crashed generation cannot ingest");
        drop(ledger);
        let stale_profile = settings
            .config
            .worker
            .profile_root
            .join(format!("{}-gen{}", profile, stale.generation));
        let _ = std::fs::remove_dir_all(&stale_profile);
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let uniq = format!("{}-{stamp}", std::process::id());
        let action = BrowserDispatchAction {
            owner: "owner-native".into(),
            agent: "agent-native".into(),
            session: format!("native-cold-fresh-{uniq}"),
            profile: format!("native-cold-fresh-{uniq}"),
            origin: settings.fixture_origin.clone(),
            url: settings.fixture_url.clone(),
            marker: settings.fixture_marker.clone(),
        };
        let status = dispatch_browser_action(&settings.config, &action).unwrap();
        println!(
            "COLD_FRESH_DISPATCH state={} generation={} exit={:?} marker_found={}",
            status.state, status.generation, status.exit_code, status.marker_found
        );
        assert_eq!(status.state, "completed");
        assert!(status.marker_found);
        assert_eq!(status.exit_code, Some(0));
    }
}
