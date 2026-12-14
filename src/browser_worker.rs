//! M2 browser worker wiring: CustodyLedger-gated isolated Chromium.
//! Signer gap: manifest is a coordinator-pinned SHA-256 digest of the
//! browser binary, verified before claim; no signature verification of
//! the manifest exists yet, so a wrong/empty pin fails closed and no
//! provenance credit is claimed.

use crate::browser_custody_ledger::{ClaimRequest, CustodyClaim, CustodyLedger};
use crate::browser_manifest::verify_and_stage;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SandboxMode {
    /// Chromium's own sandbox stays on (no --no-sandbox). Verified
    /// working with the distro Chromium on Ubuntu.
    Chromium,
    /// Bubblewrap outer isolation: user/pid/ipc/uts namespaces,
    /// read-only system binds, only the per-generation profile is
    /// writable, die-with-parent. Chromium's inner sandbox is off
    /// in this mode (SUID/userns sandbox cannot nest under bwrap +
    /// AppArmor userns restrictions); the namespace/filesystem
    /// boundary is the enforcing layer. Network namespace is
    /// shared so the loopback fixture stays reachable; DNS is
    /// fenced by host-resolver-rules to the claimed host.
    Bubblewrap { bwrap: PathBuf },
}

pub struct WorkerConfig {
    pub chromium: PathBuf,
    pub profile_root: PathBuf,
    pub expected_manifest_sha256: String,
    pub manifest_public_key_hex: String,
    pub manifest_signature_hex: String,
    pub sandbox: SandboxMode,
    pub max_dom_bytes: usize,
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
    max_dom_bytes: usize,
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

fn host_of(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Chromium argv. Network fence: DNS resolves only the claimed host
/// (MAP * ~NOTFOUND,EXCLUDE <host>); direct-IP subresources remain a
/// documented residual until a proxy/netns fence lands.
pub fn chromium_args(
    sandbox: &SandboxMode,
    profile_dir: &std::path::Path,
    url: &str,
    host: &str,
) -> Vec<String> {
    let mut args = vec![
        "--headless=new".to_string(),
        "--dump-dom".to_string(),
        "--no-first-run".to_string(),
        "--disable-gpu".to_string(),
        "--disable-dev-shm-usage".to_string(),
        "--disable-extensions".to_string(),
        "--mute-audio".to_string(),
        format!("--host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE {host}"),
        format!("--user-data-dir={}", profile_dir.display()),
    ];
    if matches!(sandbox, SandboxMode::Bubblewrap { .. }) {
        args.push("--no-sandbox".to_string());
    }
    args.push(url.to_string());
    args
}

/// Bubblewrap argv (excluding the bwrap binary itself): namespaces,
/// read-only system + Chromium-resource binds, writable profile
/// only, cleared env. Existing system dirs only, so the same argv
/// shape works across distro layouts.
pub fn bwrap_args(
    profile_dir: &std::path::Path,
    chromium_dir: &std::path::Path,
    staged: &std::path::Path,
    inner_args: &[String],
) -> Vec<String> {
    let mut args: Vec<String> = [
        "--unshare-user",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--die-with-parent",
        "--new-session",
        "--clearenv",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for dir in ["/usr", "/lib", "/lib64", "/bin", "/sbin", "/etc"] {
        if std::path::Path::new(dir).exists() {
            args.push("--ro-bind".into());
            args.push(dir.into());
            args.push(dir.into());
        }
    }
    if chromium_dir.exists() {
        args.push("--ro-bind".into());
        args.push(chromium_dir.display().to_string());
        args.push(chromium_dir.display().to_string());
    }
    args.push("--proc".into());
    args.push("/proc".into());
    args.push("--dev".into());
    args.push("/dev".into());
    args.push("--tmpfs".into());
    args.push("/tmp".into());
    args.push("--bind".into());
    args.push(profile_dir.display().to_string());
    args.push(profile_dir.display().to_string());
    args.push("--setenv".into());
    args.push("HOME".into());
    args.push(profile_dir.display().to_string());
    args.push("--setenv".into());
    args.push("PATH".into());
    args.push("/usr/bin:/bin".into());
    args.push(staged.display().to_string());
    args.extend(inner_args.iter().cloned());
    args
}

/// Resource limits via prlimit(1) wrapper (crate forbids unsafe,
/// so no pre_exec setrlimit): CPU, address space, file size,
/// open files, no core dumps. Limits inherit into Chromium/bwrap.
/// (RLIMIT_AS is unusable: Chromium's caged-heap reservation
/// traps under any tested cap, so RLIMIT_DATA bounds instead.)
fn limit_args(timeout: Duration) -> Vec<String> {
    let cpu_secs = timeout.as_secs().saturating_add(10).max(10);
    vec![
        format!("--cpu={cpu_secs}"),
        "--data=4294967296".to_string(),
        "--fsize=67108864".to_string(),
        "--nofile=1024".to_string(),
        "--core=0".to_string(),
        "--".to_string(),
    ]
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
    // Fail closed: exact coordinator-pinned digest AND a valid
    // ed25519 manifest signature are both required; the staged-copy
    // verification below re-checks both over the bytes executed.
    let manifest = sha256_file(&cfg.chromium)?;
    if cfg.expected_manifest_sha256.is_empty() || manifest != cfg.expected_manifest_sha256 {
        return Err("denied: worker manifest pin mismatch (fail closed)".into());
    }
    if cfg.manifest_public_key_hex.is_empty() || cfg.manifest_signature_hex.is_empty() {
        return Err("denied: worker manifest signer not configured (fail closed)".into());
    }
    if cfg.max_dom_bytes == 0 || cfg.max_dom_bytes > 16 * 1024 * 1024 {
        return Err("denied: worker output cap out of bounds".into());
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
        // Verify + stage: only the signed, re-hashed staged copy in
        // the 0700 profile dir is ever executed (no path TOCTOU).
        let staged = verify_and_stage(
            &cfg.chromium,
            &cfg.expected_manifest_sha256,
            &cfg.manifest_public_key_hex,
            &cfg.manifest_signature_hex,
            &profile_dir,
        )?;
        let inner = chromium_args(&cfg.sandbox, &profile_dir, req.url, &host_of(req.url));
        let (program, program_args): (PathBuf, Vec<String>) = match &cfg.sandbox {
            SandboxMode::Chromium => (staged.clone(), inner),
            SandboxMode::Bubblewrap { bwrap } => {
                let chromium_dir = cfg
                    .chromium
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("/usr/bin"));
                (
                    bwrap.clone(),
                    bwrap_args(&profile_dir, &chromium_dir, &staged, &inner),
                )
            }
        };
        let mut command = std::process::Command::new("/usr/bin/prlimit");
        command.args(limit_args(cfg.timeout));
        command.arg(&program);
        command.args(&program_args);
        command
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
            max_dom_bytes: cfg.max_dom_bytes,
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
        ledger: &mut CustodyLedger,
        marker: &str,
    ) -> Result<WorkerOutcome, String> {
        // Gate first: revoked/superseded/consumed generation can
        // never ingest, even if the process already produced output.
        ledger.authorize_dispatch(&self.claim)?;
        let stdout_path = self.profile_dir.join("worker-stdout.log");
        let deadline = std::time::Instant::now() + self.timeout;
        let status = loop {
            match self.child.try_wait().map_err(|e| e.to_string())? {
                Some(status) => break status,
                None if std::time::Instant::now() >= deadline => {
                    self.kill_group();
                    return Err("worker timeout; process group killed".into());
                }
                None => {
                    // Enforcing output cap: kill the group as soon
                    // as stdout grows past the bound.
                    let size = std::fs::metadata(&stdout_path)
                        .map(|m| m.len())
                        .unwrap_or(0);
                    if size > self.max_dom_bytes as u64 {
                        self.kill_group();
                        return Err("worker output cap exceeded; process group killed".into());
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        };
        // Fast producers can finish before the poll sees the cap
        // crossed; enforce on final size before consuming ingest.
        let final_size = std::fs::metadata(&stdout_path)
            .map(|m| m.len())
            .unwrap_or(0);
        if final_size > self.max_dom_bytes as u64 {
            return Err("worker output cap exceeded".into());
        }
        // One-use CAS consume after exit: a revoke during the run,
        // a replay, or a second wait_ingest all fail here.
        ledger.ingest_result(&self.claim)?;
        let dom = {
            use std::io::Read;
            let mut buf = Vec::new();
            if let Ok(file) = std::fs::File::open(&stdout_path) {
                let _ = file.take(self.max_dom_bytes as u64).read_to_end(&mut buf);
            }
            String::from_utf8_lossy(&buf).into_owned()
        };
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
        let bytes = std::fs::read(&chromium).unwrap();
        let sha = crate::browser_manifest::sha256_bytes(&bytes);
        let key = crate::browser_manifest::generate_signing_key().unwrap();
        let sig =
            crate::browser_manifest::sign_manifest(&key.pkcs8, &sha, bytes.len() as u64).unwrap();
        let sandbox = if std::env::var("TARA_SANDBOX").as_deref() == Ok("bubblewrap") {
            SandboxMode::Bubblewrap {
                bwrap: PathBuf::from("/usr/bin/bwrap"),
            }
        } else {
            SandboxMode::Chromium
        };
        WorkerConfig {
            expected_manifest_sha256: sha,
            manifest_public_key_hex: key.public_key_hex,
            manifest_signature_hex: sig,
            sandbox,
            max_dom_bytes: 4 * 1024 * 1024,
            chromium,
            profile_root: root.join("profiles"),
            timeout: Duration::from_secs(20),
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
        assert!(worker.wait_ingest(&mut ledger, "x").is_err());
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

    #[test]
    fn browser_manifest_signed_stage_and_tamper_rejected() {
        use crate::browser_manifest::{
            generate_signing_key, sha256_bytes, sign_manifest, verify_and_stage,
        };
        let root = temp_root("manifest");
        let bin = fake_chromium(&root, "echo signed-ok");
        let bytes = std::fs::read(&bin).unwrap();
        let sha = sha256_bytes(&bytes);
        let key = generate_signing_key().unwrap();
        let sig = sign_manifest(&key.pkcs8, &sha, bytes.len() as u64).unwrap();
        let stage = root.join("stage");
        std::fs::create_dir_all(&stage).unwrap();
        let staged = verify_and_stage(&bin, &sha, &key.public_key_hex, &sig, &stage).unwrap();
        assert_eq!(std::fs::read(&staged).unwrap(), bytes);
        // Tampered binary: digest and signature no longer match.
        std::fs::write(&bin, "#!/bin/sh\necho evil\n").unwrap();
        let stage2 = root.join("stage2");
        std::fs::create_dir_all(&stage2).unwrap();
        assert!(verify_and_stage(&bin, &sha, &key.public_key_hex, &sig, &stage2).is_err());
        // Forged signature over correct digest rejected.
        let bad_sig = "00".repeat(64);
        let stage3 = root.join("stage3");
        std::fs::create_dir_all(&stage3).unwrap();
        assert!(verify_and_stage(&staged, &sha, &key.public_key_hex, &bad_sig, &stage3).is_err());
        // Empty signer material fails closed.
        let stage4 = root.join("stage4");
        std::fs::create_dir_all(&stage4).unwrap();
        assert!(verify_and_stage(&staged, &sha, "", "", &stage4).is_err());
    }

    #[test]
    fn browser_worker_sandbox_modes_and_network_fence_args() {
        let profile = std::path::Path::new("/tmp/profile-gen1");
        let direct_args = chromium_args(
            &SandboxMode::Chromium,
            profile,
            "http://127.0.0.1:18134/fixture",
            "127.0.0.1",
        );
        assert!(!direct_args.iter().any(|a| a == "--no-sandbox"));
        assert!(
            direct_args
                .iter()
                .any(|a| a.contains("host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE 127.0.0.1"))
        );
        let bwrap_mode = SandboxMode::Bubblewrap {
            bwrap: PathBuf::from("/usr/bin/bwrap"),
        };
        let inner = chromium_args(&bwrap_mode, profile, "https://example.com/", "example.com");
        assert!(inner.iter().any(|a| a == "--no-sandbox"));
        let outer = bwrap_args(
            profile,
            std::path::Path::new("/usr/bin"),
            std::path::Path::new("/tmp/profile-gen1/worker-bin"),
            &inner,
        );
        for flag in [
            "--unshare-user",
            "--unshare-pid",
            "--unshare-ipc",
            "--die-with-parent",
            "--new-session",
        ] {
            assert!(outer.iter().any(|a| a == flag), "missing {flag}");
        }
        assert!(
            !outer.iter().any(|a| a == "--unshare-net"),
            "loopback fixture needs shared net"
        );
    }

    #[test]
    fn browser_worker_output_cap_kills_and_double_ingest_rejected() {
        let root = temp_root("cap");
        let chromium = fake_chromium(
            &root,
            "head -c 200000 /dev/zero | tr '\\0' 'x'; echo M2-CAP-MARKER",
        );
        let mut cfg = config(&root, chromium);
        cfg.max_dom_bytes = 4096;
        let mut ledger = CustodyLedger::open_in_memory().unwrap();
        let err = run_worker(
            &mut ledger,
            &cfg,
            &request("s-cap", "profile-cap"),
            "M2-CAP-MARKER",
        )
        .unwrap_err();
        assert!(err.contains("output cap"), "{err}");

        let root2 = temp_root("double");
        let chromium2 = fake_chromium(&root2, "echo '<html>M2-DOUBLE</html>'");
        let cfg2 = config(&root2, chromium2);
        let mut ledger2 = CustodyLedger::open_in_memory().unwrap();
        let mut worker =
            spawn_worker(&mut ledger2, &cfg2, &request("s-double", "profile-double")).unwrap();
        let outcome = worker.wait_ingest(&mut ledger2, "M2-DOUBLE").unwrap();
        assert!(outcome.marker_found);
        assert!(
            worker.wait_ingest(&mut ledger2, "M2-DOUBLE").is_err(),
            "second ingest of same generation rejected"
        );
        worker.cleanup_profile().unwrap();
    }
}
