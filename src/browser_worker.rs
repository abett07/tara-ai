//! M2 browser worker wiring: CustodyLedger-gated isolated Chromium.
//! Signer gap: manifest is a coordinator-pinned SHA-256 digest of the
//! browser binary, verified before claim; no signature verification of
//! the manifest exists yet, so a wrong/empty pin fails closed and no
//! provenance credit is claimed.

use crate::browser_custody_ledger::{ClaimRequest, CustodyClaim, CustodyLedger};
use std::path::PathBuf;
use std::time::Duration;

pub struct WorkerConfig {
    pub chromium: PathBuf,
    pub profile_root: PathBuf,
    pub expected_manifest_sha256: String,
    pub timeout: Duration,
}

pub struct WorkerRequest<'a> {
    pub owner: &'a str,
    pub agent: &'a str,
    pub session: &'a str,
    pub profile: &'a str,
    pub origin: &'a str,
    pub url: &'a str,
}

#[derive(Debug)]
pub struct WorkerOutcome {
    pub dom: String,
    pub marker_found: bool,
    pub generation: i64,
    pub exit_code: Option<i32>,
    pub profile_dir: PathBuf,
}

pub struct RunningWorker {
    claim: CustodyClaim,
    child: std::process::Child,
    profile_dir: PathBuf,
    timeout: Duration,
}

pub fn sha256_file(path: &std::path::Path) -> Result<String, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("manifest: cannot read browser binary: {e}"))?;
    Ok(ring::digest::digest(&ring::digest::SHA256, &bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn valid_profile(profile: &str) -> bool {
    !profile.is_empty()
        && profile.len() <= 64
        && profile
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// URL must match the claimed origin host; plain http is loopback-only
/// (local fixture), everything else must be https on the claimed host.
fn valid_worker_url(origin: &str, url: &str) -> bool {
    let (Ok(origin_url), Ok(parsed)) = (reqwest::Url::parse(origin), reqwest::Url::parse(url))
    else {
        return false;
    };
    let Some(host) = parsed.host_str() else {
        return false;
    };
    if origin_url.host_str() != Some(host)
        || !parsed.username().is_empty()
        || parsed.password().is_some()
    {
        return false;
    }
    let loopback = matches!(host, "127.0.0.1" | "localhost" | "::1");
    if loopback {
        // Local fixture only: http/https on the claimed loopback host.
        return matches!(parsed.scheme(), "http" | "https");
    }
    // Non-loopback: exact origin fence, scheme and port included, so a
    // claim for https://example.com cannot reach :8443 or downgrade.
    origin_url.scheme() == "https"
        && parsed.scheme() == "https"
        && origin_url.port_or_known_default() == parsed.port_or_known_default()
}

pub fn spawn_worker(
    ledger: &mut CustodyLedger,
    cfg: &WorkerConfig,
    req: &WorkerRequest<'_>,
) -> Result<RunningWorker, String> {
    if !valid_profile(req.profile) {
        return Err("denied: invalid profile id".into());
    }
    if !valid_worker_url(req.origin, req.url) {
        return Err("denied: worker url does not match claimed origin".into());
    }
    // Fail closed on signer gap: only an exact coordinator-pinned
    // digest of the actual binary may proceed; empty/wrong pin denies.
    let manifest = sha256_file(&cfg.chromium)?;
    if cfg.expected_manifest_sha256.is_empty() || manifest != cfg.expected_manifest_sha256 {
        return Err("denied: worker manifest pin mismatch (no signer; fail closed)".into());
    }
    let claim = ledger.claim(&ClaimRequest {
        owner: req.owner,
        agent: req.agent,
        session: req.session,
        profile: req.profile,
        origin: req.origin,
        manifest_sha256: &manifest,
        expected_manifest_sha256: &cfg.expected_manifest_sha256,
    })?;
    ledger.authorize_dispatch(&claim)?;
    // Fresh per-generation profile: a stale or planted directory from
    // an earlier incarnation is never reused or trusted.
    let profile_dir = cfg
        .profile_root
        .join(format!("{}-gen{}", req.profile, claim.generation));
    if profile_dir.symlink_metadata().is_ok() {
        let _ = ledger.revoke(&claim);
        return Err("denied: worker profile directory already exists".into());
    }
    let spawn_result = (|| -> Result<std::process::Child, String> {
        std::fs::create_dir_all(&profile_dir).map_err(|e| e.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&profile_dir, std::fs::Permissions::from_mode(0o700))
                .map_err(|e| e.to_string())?;
        }
        let stdout = std::fs::File::create(profile_dir.join("worker-stdout.log"))
            .map_err(|e| e.to_string())?;
        let stderr = std::fs::File::create(profile_dir.join("worker-stderr.log"))
            .map_err(|e| e.to_string())?;
        let mut command = std::process::Command::new(&cfg.chromium);
        command
            .args([
                "--headless=new",
                "--dump-dom",
                "--no-first-run",
                "--disable-gpu",
                "--disable-dev-shm-usage",
                "--no-sandbox",
            ])
            .arg(format!("--user-data-dir={}", profile_dir.display()))
            .arg(req.url)
            .env_clear()
            .env("HOME", &profile_dir)
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null())
            .stdout(stdout)
            .stderr(stderr);
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            command.process_group(0);
        }
        command
            .spawn()
            .map_err(|e| format!("worker spawn failed: {e}"))
    })();
    match spawn_result {
        Ok(child) => Ok(RunningWorker {
            claim,
            child,
            profile_dir,
            timeout: cfg.timeout,
        }),
        Err(e) => {
            let _ = ledger.revoke(&claim);
            let _ = std::fs::remove_dir_all(&profile_dir);
            Err(e)
        }
    }
}

impl RunningWorker {
    pub fn claim(&self) -> &CustodyClaim {
        &self.claim
    }

    fn kill_group(&mut self) {
        #[cfg(unix)]
        {
            if let Some(pid) = rustix::process::Pid::from_raw(self.child.id() as i32) {
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::TERM);
                std::thread::sleep(Duration::from_millis(200));
                let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn wait_ingest(
        &mut self,
        ledger: &CustodyLedger,
        marker: &str,
    ) -> Result<WorkerOutcome, String> {
        // Ingest gate first: revoked/superseded/unknown generation can
        // never ingest, even if the process already produced output.
        ledger.ingest_result(&self.claim)?;
        let deadline = std::time::Instant::now() + self.timeout;
        let status = loop {
            match self.child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status,
                None if std::time::Instant::now() >= deadline => {
                    self.kill_group();
                    return Err("worker timeout; process group killed".into());
                }
                None => std::thread::sleep(Duration::from_millis(25)),
            }
        };
        // Re-check after exit: a revoke during the run fences ingest.
        ledger.ingest_result(&self.claim)?;
        let dom =
            std::fs::read_to_string(self.profile_dir.join("worker-stdout.log")).unwrap_or_default();
        Ok(WorkerOutcome {
            marker_found: !marker.is_empty() && dom.contains(marker),
            dom,
            generation: self.claim.generation,
            exit_code: status.code(),
            profile_dir: self.profile_dir.clone(),
        })
    }

    pub fn revoke_and_kill(&mut self, ledger: &mut CustodyLedger) -> Result<CustodyClaim, String> {
        let result = ledger.revoke(&self.claim);
        self.kill_group();
        result
    }

    pub fn kill_and_cleanup(&mut self) -> Result<(), String> {
        self.kill_group();
        self.cleanup_profile()
    }

    pub fn cleanup_profile(&self) -> Result<(), String> {
        match std::fs::remove_dir_all(&self.profile_dir) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
}

pub fn run_worker(
    ledger: &mut CustodyLedger,
    cfg: &WorkerConfig,
    req: &WorkerRequest<'_>,
    marker: &str,
) -> Result<WorkerOutcome, String> {
    let mut worker = spawn_worker(ledger, cfg, req)?;
    let outcome = worker.wait_ingest(ledger, marker);
    let _ = worker.cleanup_profile();
    outcome
}

pub fn cold_restore_pause(ledger: &mut CustodyLedger) -> Result<usize, String> {
    ledger.cold_restore()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use std::os::unix::fs::PermissionsExt;

    fn temp_root(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("tara-m2-worker-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_chromium(root: &std::path::Path, body: &str) -> PathBuf {
        let path = root.join("fake-chromium");
        let mut f = std::fs::File::create(&path).unwrap();
        writeln!(f, "#!/bin/sh").unwrap();
        writeln!(f, "{body}").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn config(root: &std::path::Path, chromium: PathBuf) -> WorkerConfig {
        WorkerConfig {
            expected_manifest_sha256: sha256_file(&chromium).unwrap(),
            chromium,
            profile_root: root.join("profiles"),
            timeout: Duration::from_secs(10),
        }
    }

    fn request<'a>(session: &'a str, profile: &'a str) -> WorkerRequest<'a> {
        WorkerRequest {
            owner: "owner-1",
            agent: "agent-a",
            session,
            profile,
            origin: "https://127.0.0.1",
            url: "http://127.0.0.1:18099/fixture",
        }
    }

    #[test]
    fn browser_worker_extracts_marker_and_cleans_profile() {
        let root = temp_root("extract");
        let chromium = fake_chromium(
            &root,
            "for a in \"$@\"; do case \"$a\" in --user-data-dir=*) mkdir -p \"${a#--user-data-dir=}\"; echo ran > \"${a#--user-data-dir=}/ran\";; esac; done; echo '<html>M2-WORKER-MARKER</html>'",
        );
        let cfg = config(&root, chromium);
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let outcome = run_worker(
            &mut ledger,
            &cfg,
            &request("s-extract", "profile-a"),
            "M2-WORKER-MARKER",
        )
        .unwrap();
        assert!(outcome.marker_found);
        assert_eq!(outcome.generation, 1);
        assert_eq!(outcome.exit_code, Some(0));
        assert!(!outcome.profile_dir.exists(), "profile cleaned");
    }

    #[test]
    fn browser_worker_manifest_pin_mismatch_fails_closed() {
        let root = temp_root("pin");
        let chromium = fake_chromium(&root, "echo should-not-run");
        let mut cfg = config(&root, chromium);
        cfg.expected_manifest_sha256 = "0".repeat(64);
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let err = run_worker(&mut ledger, &cfg, &request("s-pin", "profile-pin"), "x").unwrap_err();
        assert!(err.contains("manifest"), "{err}");
    }

    #[test]
    fn browser_worker_revoke_kills_process_group_and_blocks_ingest() {
        let root = temp_root("revoke");
        let chromium = fake_chromium(&root, "exec sleep 30");
        let cfg = config(&root, chromium);
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let mut worker =
            spawn_worker(&mut ledger, &cfg, &request("s-revoke", "profile-r")).unwrap();
        let revoked = worker.revoke_and_kill(&mut ledger).unwrap();
        assert_eq!(revoked.generation, 1);
        assert!(ledger.authorize_dispatch(worker.claim()).is_err());
        assert!(worker.wait_ingest(&ledger, "x").is_err());
        worker.cleanup_profile().unwrap();
        assert!(!worker.profile_dir.exists());
    }

    #[test]
    fn browser_worker_cold_restore_pauses_and_old_generation_cannot_ingest() {
        let root = temp_root("cold");
        let chromium = fake_chromium(&root, "exec sleep 30");
        let cfg = config(&root, chromium);
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let mut worker = spawn_worker(&mut ledger, &cfg, &request("s-cold", "profile-c")).unwrap();
        let old_claim = worker.claim().clone();
        assert_eq!(cold_restore_pause(&mut ledger).unwrap(), 1);
        assert!(ledger.authorize_dispatch(&old_claim).is_err());
        assert!(ledger.ingest_result(&old_claim).is_err());
        worker.kill_and_cleanup().unwrap();
    }

    #[test]
    fn browser_worker_url_fence_rejects_port_and_scheme_escape() {
        assert!(valid_worker_url(
            "https://example.com",
            "https://example.com/page"
        ));
        assert!(!valid_worker_url(
            "https://example.com",
            "https://example.com:8443/page"
        ));
        assert!(!valid_worker_url(
            "https://example.com",
            "http://example.com/page"
        ));
        assert!(!valid_worker_url(
            "http://example.com",
            "https://example.com/page"
        ));
        assert!(valid_worker_url(
            "https://127.0.0.1",
            "http://127.0.0.1:18134/fixture"
        ));
        assert!(!valid_worker_url(
            "https://127.0.0.1",
            "http://127.0.0.1.evil.example/fixture"
        ));
    }

    #[test]
    fn browser_worker_real_chromium_fixture_marker() {
        let Ok(chromium) = std::env::var("TARA_CHROMIUM") else {
            return;
        };
        let url = std::env::var("TARA_FIXTURE_URL").unwrap();
        let marker = std::env::var("TARA_FIXTURE_MARKER").unwrap();
        let root = temp_root("real");
        let cfg = config(&root, PathBuf::from(chromium));
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let mut req = request("s-real", "profile-real");
        req.url = &url;
        let outcome = run_worker(&mut ledger, &cfg, &req, &marker).unwrap();
        assert!(outcome.marker_found, "dom: {}", outcome.dom);
        assert!(!outcome.profile_dir.exists());
        println!(
            "REAL_CHROMIUM generation={} exit={:?} marker_found={}",
            outcome.generation, outcome.exit_code, outcome.marker_found
        );
    }
}
