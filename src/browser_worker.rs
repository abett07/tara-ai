//! M2 browser worker wiring: CustodyLedger-gated isolated Chromium.
//! Manifest is digest-pinned AND ed25519-signed; only the staged,
//! re-hashed copy executes. Non-loopback egress is allowlist-only:
//! exact https origins from settings, reached through a local
//! deny-by-default CONNECT proxy (direct-IP/unlisted denied, resolved
//! IPs must be public), with QUIC/WebRTC UDP bypass fenced off. Live
//! bubblewrap runs additionally get a private network namespace
//! (--unshare-net): the only route out is an in-netns bridge to the
//! proxy's unix socket inside the 0700 profile dir, so a compromised
//! renderer cannot dial direct IPs or host loopback services and no
//! same-uid process can reach the proxy over TCP. The loopback
//! fixture keeps the shared netns (documented; it is local-only).

use crate::browser_custody_ledger::{
    ClaimRequest, CustodyClaim, CustodyLedger, ReviewedWorkerPermit,
};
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
    /// boundary is the enforcing layer. Live (non-loopback) runs
    /// unshare the network namespace and reach the egress proxy
    /// only through the unix-socket bridge; the loopback fixture
    /// keeps the shared netns so it stays reachable. DNS is
    /// fenced by host-resolver-rules to the claimed host.
    Bubblewrap { bwrap: PathBuf },
}

#[derive(Clone)]
pub struct WorkerConfig {
    pub chromium: PathBuf,
    pub profile_root: PathBuf,
    pub expected_manifest_sha256: String,
    pub manifest_public_key_hex: String,
    pub manifest_signature_hex: String,
    /// Signer-root generation bound into the manifest signature and
    /// the reservation permit. 0 is invalid, fail closed.
    pub signer_epoch: u64,
    pub sandbox: SandboxMode,
    /// Exact https origins (normalized) allowed for non-loopback
    /// dispatch. Empty = loopback fixture only, fail closed.
    pub allowed_origins: Vec<String>,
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
    /// sha256 of the exact stdout bytes ingested, bound into the
    /// reservation CAS at consume time.
    pub result_digest: String,
    pub profile_dir: PathBuf,
}

pub struct RunningWorker {
    // Held for its Drop: stops the egress proxy accept loop.
    _proxy: Option<EgressProxy>,
    claim: CustodyClaim,
    permit: ReviewedWorkerPermit,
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

/// Normalize an allowlist entry to an exact https origin, or None.
/// Rejects wildcards, IP literals, localhost/internal names, paths,
/// queries, credentials: an entry can never widen beyond one origin.
pub fn normalize_allowed_origin(text: &str) -> Option<String> {
    let url = reqwest::Url::parse(text).ok()?;
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return None;
    }
    let host = url.host_str()?;
    if host.parse::<std::net::IpAddr>().is_ok()
        || !host.contains('.')
        || host.ends_with('.')
        || host.split('.').any(|label| {
            label.is_empty()
                || label.len() > 63
                || label.starts_with('-')
                || label.ends_with('-')
                // Punycode labels need a separate homograph review;
            // an exact-origin entry must never smuggle one in.
                || label.starts_with("xn--")
                || !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
        || matches!(
            host.rsplit('.').next().unwrap_or(""),
            "local" | "internal" | "lan" | "home" | "corp" | "localhost"
        )
    {
        return None;
    }
    match url.port() {
        Some(port) if port != 443 => Some(format!("https://{host}:{port}")),
        _ => Some(format!("https://{host}")),
    }
}

/// True only when origin+url sit exactly on an allowlisted origin.
pub fn origin_allowlisted(allowed: &[String], origin: &str, url: &str) -> bool {
    let Some(normalized) = normalize_allowed_origin(origin) else {
        return false;
    };
    if !allowed.iter().any(|entry| entry == &normalized) {
        return false;
    }
    let (Ok(origin_url), Ok(parsed)) = (reqwest::Url::parse(origin), reqwest::Url::parse(url))
    else {
        return false;
    };
    parsed.scheme() == "https"
        && parsed.host_str() == origin_url.host_str()
        && parsed.port_or_known_default() == origin_url.port_or_known_default()
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

/// CONNECT authority decision: exact allowlisted host:port only.
/// Direct-IP, subdomain, unlisted, and wrong-port all denied.
pub fn proxy_connect_allowed(authority: &str, allowed_host: &str, allowed_port: u16) -> bool {
    let Some((host, port)) = authority.rsplit_once(':') else {
        return false;
    };
    host == allowed_host && port.parse::<u16>().ok() == Some(allowed_port)
}

fn public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_multicast()
                || v4.is_broadcast()
                || v4.is_unspecified()
                || v4.is_documentation()
                || v4.octets()[0] == 0
                || (v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1])))
        }
        std::net::IpAddr::V6(v6) => {
            // IPv4-mapped (::ffff:a.b.c.d) and IPv4-compatible
            // (::a.b.c.d) forms are judged by the IPv4 rules, so a
            // mapped loopback/private address can never pass as a
            // public IPv6 dial target.
            if let Some(v4) = v6.to_ipv4_mapped().or_else(|| v6.to_ipv4()) {
                return public_ip(std::net::IpAddr::V4(v4));
            }
            let seg = v6.segments();
            !(v6.is_loopback()
                || v6.is_multicast()
                || v6.is_unspecified()
                || (seg[0] & 0xfe00) == 0xfc00
                || (seg[0] & 0xffc0) == 0xfe80
                // documentation 2001:db8::/32, discard 100::/64,
                // benchmarking 2001:2::/48
                || (seg[0] == 0x2001 && seg[1] == 0x0db8)
                || (seg[0] == 0x0100 && seg[1] == 0 && seg[2] == 0 && seg[3] == 0)
                || (seg[0] == 0x2001 && seg[1] == 0x0002 && seg[2] == 0))
        }
    }
}

/// Local deny-by-default egress proxy: the only network path for a
/// non-loopback worker. CONNECT to the exact allowlisted host:port
/// is dialed by the parent after a public-IP check (DNS-rebinding
/// fence); everything else, including direct-IP subresources and
/// plain-HTTP proxy form, gets 403 and is never dialed.
pub struct EgressProxy {
    port: u16,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    sock_path: Option<PathBuf>,
}

/// Fixed in-netns bridge port (private netns, so no host collision).
pub const PROXY_BRIDGE_PORT: u16 = 18080;

impl EgressProxy {
    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for EgressProxy {
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(path) = &self.sock_path {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Stream the proxy handler serves: host TCP (Chromium-sandbox mode,
/// no netns available) or the profile-dir unix socket (live
/// bubblewrap netns mode; unreachable from other local processes).
trait ProxyStream: std::io::Read + std::io::Write + Send {
    fn clone_stream(&self) -> std::io::Result<Box<dyn ProxyStream>>;
    fn set_blocking(&self);
    fn set_read_timeout_opt(&self, timeout: Option<Duration>);
    fn shutdown_write(&self);
}

impl ProxyStream for std::net::TcpStream {
    fn clone_stream(&self) -> std::io::Result<Box<dyn ProxyStream>> {
        Ok(Box::new(self.try_clone()?))
    }
    fn set_blocking(&self) {
        let _ = self.set_nonblocking(false);
    }
    fn set_read_timeout_opt(&self, timeout: Option<Duration>) {
        let _ = self.set_read_timeout(timeout);
    }
    fn shutdown_write(&self) {
        let _ = self.shutdown(std::net::Shutdown::Write);
    }
}

#[cfg(unix)]
impl ProxyStream for std::os::unix::net::UnixStream {
    fn clone_stream(&self) -> std::io::Result<Box<dyn ProxyStream>> {
        Ok(Box::new(self.try_clone()?))
    }
    fn set_blocking(&self) {
        let _ = self.set_nonblocking(false);
    }
    fn set_read_timeout_opt(&self, timeout: Option<Duration>) {
        let _ = self.set_read_timeout(timeout);
    }
    fn shutdown_write(&self) {
        let _ = self.shutdown(std::net::Shutdown::Write);
    }
}

pub fn start_egress_proxy(host: String, port: u16) -> Result<EgressProxy, String> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
        .map_err(|e| format!("egress proxy bind failed: {e}"))?;
    let bound_port = listener.local_addr().map_err(|e| e.to_string())?.port();
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_thread = stop.clone();
    std::thread::spawn(move || {
        while !stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let host = host.clone();
                    std::thread::spawn(move || handle_proxy_client(Box::new(stream), &host, port));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });
    Ok(EgressProxy {
        port: bound_port,
        stop,
        sock_path: None,
    })
}

/// Unix-socket variant for live bubblewrap runs: the socket lives in
/// the 0700 per-generation profile dir (bind-mounted into the netns),
/// mode 0600, and is removed on drop. No TCP listener exists, so the
/// proxy is unreachable from other local processes.
#[cfg(unix)]
pub fn start_egress_proxy_unix(
    sock_path: &std::path::Path,
    host: String,
    port: u16,
) -> Result<EgressProxy, String> {
    use std::os::unix::fs::PermissionsExt;
    let listener = std::os::unix::net::UnixListener::bind(sock_path)
        .map_err(|e| format!("egress proxy unix bind failed: {e}"))?;
    std::fs::set_permissions(sock_path, std::fs::Permissions::from_mode(0o600))
        .map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let stop_thread = stop.clone();
    std::thread::spawn(move || {
        while !stop_thread.load(std::sync::atomic::Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let host = host.clone();
                    std::thread::spawn(move || handle_proxy_client(Box::new(stream), &host, port));
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(25));
                }
                Err(_) => break,
            }
        }
    });
    Ok(EgressProxy {
        port: 0,
        stop,
        sock_path: Some(sock_path.to_path_buf()),
    })
}

#[cfg(not(unix))]
pub fn start_egress_proxy_unix(
    _sock_path: &std::path::Path,
    _host: String,
    _port: u16,
) -> Result<EgressProxy, String> {
    Err("egress proxy unix socket requires unix".into())
}

fn handle_proxy_client(mut client: Box<dyn ProxyStream>, host: &str, port: u16) {
    use std::io::{Read as _, Write as _};
    let deny = |client: &mut Box<dyn ProxyStream>| {
        let _ = client.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
        let _ = client.flush();
    };
    client.set_blocking();
    client.set_read_timeout_opt(Some(Duration::from_secs(10)));
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    while header.len() < 8192 && !header.ends_with(b"\r\n\r\n") {
        match client.read(&mut byte) {
            Ok(1) => header.push(byte[0]),
            _ => return,
        }
    }
    let text = String::from_utf8_lossy(&header);
    let mut parts = text.lines().next().unwrap_or("").split_whitespace();
    let (Some(method), Some(authority)) = (parts.next(), parts.next()) else {
        return deny(&mut client);
    };
    if method != "CONNECT" || !proxy_connect_allowed(authority, host, port) {
        return deny(&mut client);
    }
    // Resolve in the parent and dial only a public IP: an allowlisted
    // name rebinding to loopback/private space is denied, not dialed.
    use std::net::ToSocketAddrs as _;
    let Ok(addrs) = (host, port).to_socket_addrs() else {
        return deny(&mut client);
    };
    let addrs: Vec<_> = addrs.collect();
    let Some(addr) = addrs.into_iter().find(|a| public_ip(a.ip())) else {
        return deny(&mut client);
    };
    let Ok(mut upstream) = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(10))
    else {
        return deny(&mut client);
    };
    if client
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
        .is_err()
    {
        return;
    }
    let _ = client.flush();
    client.set_read_timeout_opt(None);
    if let (Ok(mut client_read), Ok(mut upstream_write)) =
        (client.clone_stream(), upstream.try_clone())
    {
        std::thread::spawn(move || {
            let _ = std::io::copy(&mut client_read, &mut upstream_write);
            let _ = upstream_write.shutdown(std::net::Shutdown::Write);
        });
    }
    let _ = std::io::copy(&mut upstream, &mut client);
    client.shutdown_write();
}

/// Chromium argv. Network fence: DNS resolves only the claimed host
/// (MAP * ~NOTFOUND,EXCLUDE <host>); non-loopback runs also route
/// through the deny-by-default egress proxy with QUIC and
/// non-proxied WebRTC UDP disabled, so direct-IP subresources are
/// denied at the proxy instead of dialed.
pub fn chromium_args(
    sandbox: &SandboxMode,
    profile_dir: &std::path::Path,
    url: &str,
    host: &str,
) -> Vec<String> {
    chromium_args_proxied(sandbox, profile_dir, url, host, None)
}

pub fn chromium_args_proxied(
    sandbox: &SandboxMode,
    profile_dir: &std::path::Path,
    url: &str,
    host: &str,
    proxy: Option<&str>,
) -> Vec<String> {
    let mut args = vec![
        "--headless=new".to_string(),
        "--dump-dom".to_string(),
        "--no-first-run".to_string(),
        "--disable-gpu".to_string(),
        "--disable-dev-shm-usage".to_string(),
        "--disable-extensions".to_string(),
        "--mute-audio".to_string(),
        // With a proxy, the proxy host itself must be excluded or
        // Chromium's resolver fence blocks the proxy connection.
        if proxy.is_some() {
            format!("--host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE {host},EXCLUDE 127.0.0.1")
        } else {
            format!("--host-resolver-rules=MAP * ~NOTFOUND,EXCLUDE {host}")
        },
        "--disable-quic".to_string(),
        "--force-webrtc-ip-handling-policy=disable_non_proxied_udp".to_string(),
        format!("--user-data-dir={}", profile_dir.display()),
    ];
    if let Some(proxy) = proxy {
        args.push(format!("--proxy-server={proxy}"));
        // Remove Chromium's implicit loopback proxy bypass.
        args.push("--proxy-bypass-list=<-loopback>".to_string());
    }
    if matches!(sandbox, SandboxMode::Bubblewrap { .. }) {
        args.push("--no-sandbox".to_string());
    }
    args.push(url.to_string());
    args
}

/// In-netns bridge, written 0700 into the profile dir by the worker
/// and exec'd by bwrap as the namespace init command: listens on
/// 127.0.0.1:PROXY_BRIDGE_PORT inside the private netns, forwards
/// each connection to the proxy unix socket, spawns the staged
/// Chromium, and exits with its code. Bind failure exits before
/// Chromium starts (fail closed). Stdout is inherited, so
/// --dump-dom still lands in worker-stdout.log.
pub const PROXY_BRIDGE_PY: &str = r#"#!/usr/bin/env python3
# T.A.R.A. M2 in-netns egress bridge: 127.0.0.1:<port> -> unix proxy.
import socket
import subprocess
import sys
import threading


def pipe(src, dst):
    try:
        while True:
            data = src.recv(65536)
            if not data:
                break
            dst.sendall(data)
    except OSError:
        pass
    finally:
        try:
            dst.shutdown(socket.SHUT_WR)
        except OSError:
            pass


def handle(client, sock_path):
    try:
        upstream = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        upstream.connect(sock_path)
    except OSError:
        client.close()
        return
    threading.Thread(target=pipe, args=(client, upstream), daemon=True).start()
    pipe(upstream, client)
    client.close()
    upstream.close()


def main():
    sock_path, port = sys.argv[1], int(sys.argv[2])
    if sys.argv[3] != "--" or len(sys.argv) < 5:
        return 2
    server = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
    server.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
    server.bind(("127.0.0.1", port))
    server.listen(16)

    def accept_loop():
        while True:
            client, _ = server.accept()
            threading.Thread(
                target=handle, args=(client, sock_path), daemon=True
            ).start()

    threading.Thread(target=accept_loop, daemon=True).start()
    return subprocess.Popen(sys.argv[4:]).wait()


if __name__ == "__main__":
    sys.exit(main())
"#;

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
    let mut args = bwrap_base_args(profile_dir, chromium_dir, false);
    args.push(staged.display().to_string());
    args.extend(inner_args.iter().cloned());
    args
}

/// Live bubblewrap argv: private netns (--unshare-net) whose only
/// egress is the bridge to the proxy unix socket. The bridge (not
/// Chromium) is the exec'd command; it spawns the staged Chromium
/// after `--`. Direct-IP and host-loopback dialing are impossible
/// in the netns: no route exists except bridge -> unix -> proxy.
pub fn bwrap_args_isolated_net(
    profile_dir: &std::path::Path,
    chromium_dir: &std::path::Path,
    proxy_sock: &std::path::Path,
    bridge_script: &std::path::Path,
    staged: &std::path::Path,
    inner_args: &[String],
) -> Vec<String> {
    let mut args = bwrap_base_args(profile_dir, chromium_dir, true);
    args.push("/usr/bin/python3".into());
    args.push(bridge_script.display().to_string());
    args.push(proxy_sock.display().to_string());
    args.push(PROXY_BRIDGE_PORT.to_string());
    args.push("--".into());
    args.push(staged.display().to_string());
    args.extend(inner_args.iter().cloned());
    args
}

fn bwrap_base_args(
    profile_dir: &std::path::Path,
    chromium_dir: &std::path::Path,
    unshare_net: bool,
) -> Vec<String> {
    let mut args: Vec<String> = [
        "--unshare-user",
        "--unshare-pid",
        "--unshare-ipc",
        "--unshare-uts",
        "--die-with-parent",
        "--new-session",
        "--clearenv",
        "--cap-drop",
        "ALL",
        "--unshare-cgroup-try",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    if unshare_net {
        args.push("--unshare-net".into());
    }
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
    if cfg
        .allowed_origins
        .iter()
        .any(|entry| normalize_allowed_origin(entry).as_deref() != Some(entry.as_str()))
    {
        return Err("denied: malformed origin allowlist entry (fail closed)".into());
    }
    let host = host_of(req.url);
    let loopback = matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1");
    if !loopback && !origin_allowlisted(&cfg.allowed_origins, req.origin, req.url) {
        return Err(
            "denied: origin not in allowlist (local-fixture only until allowlisted)".into(),
        );
    }
    // Egress proxy starts before claim/spawn; failure fails closed.
    // Live bubblewrap defers to the unix-socket proxy inside the
    // per-generation profile dir (created after the claim); its
    // in-netns bridge port is fixed. Chromium-sandbox mode has no
    // netns, so it keeps the host TCP proxy (documented residual).
    let origin_port = reqwest::Url::parse(req.origin)
        .ok()
        .and_then(|u| u.port_or_known_default())
        .unwrap_or(443);
    let live_bwrap = !loopback && matches!(cfg.sandbox, SandboxMode::Bubblewrap { .. });
    let proxy = if loopback || live_bwrap {
        None
    } else {
        Some(start_egress_proxy(host.clone(), origin_port)?)
    };
    let proxy_url = if live_bwrap {
        Some(format!("http://127.0.0.1:{PROXY_BRIDGE_PORT}"))
    } else {
        proxy
            .as_ref()
            .map(|p| format!("http://127.0.0.1:{}", p.port()))
    };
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
    if cfg.signer_epoch == 0 {
        return Err("denied: signer epoch 0 invalid (fail closed)".into());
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
    // Broker Step1: atomic reservation mints the only permit this
    // worker may spawn/ingest under; a second reservation for the
    // same tuple loses before any process exists.
    let permit = match ledger.reserve_dispatch(&claim, &manifest, cfg.signer_epoch) {
        Ok(permit) => permit,
        Err(e) => {
            let _ = ledger.revoke(&claim);
            return Err(e);
        }
    };
    // Fresh per-generation profile: a stale or planted directory from
    // an earlier incarnation is never reused or trusted.
    let profile_dir = cfg
        .profile_root
        .join(format!("{}-gen{}", req.profile, claim.generation));
    if profile_dir.symlink_metadata().is_ok() {
        let _ = ledger.revoke(&claim);
        return Err("denied: worker profile directory already exists".into());
    }
    let spawn_result = (|| -> Result<(std::process::Child, Option<EgressProxy>), String> {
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
            cfg.signer_epoch,
            &profile_dir,
        )?;
        let inner = chromium_args_proxied(
            &cfg.sandbox,
            &profile_dir,
            req.url,
            &host,
            proxy_url.as_deref(),
        );
        let mut unix_proxy: Option<EgressProxy> = None;
        let (program, program_args): (PathBuf, Vec<String>) = match &cfg.sandbox {
            SandboxMode::Chromium => (staged.clone(), inner),
            SandboxMode::Bubblewrap { bwrap } => {
                let chromium_dir = cfg
                    .chromium
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("/usr/bin"));
                if live_bwrap {
                    // Unix proxy + bridge inside the 0700 profile:
                    // no TCP listener, private netns, bridge-only
                    // egress. Any failure here fails closed.
                    let sock = profile_dir.join("proxy.sock");
                    unix_proxy = Some(start_egress_proxy_unix(&sock, host.clone(), origin_port)?);
                    let bridge = profile_dir.join("proxy-bridge.py");
                    std::fs::write(&bridge, PROXY_BRIDGE_PY).map_err(|e| e.to_string())?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        std::fs::set_permissions(&bridge, std::fs::Permissions::from_mode(0o700))
                            .map_err(|e| e.to_string())?;
                    }
                    (
                        bwrap.clone(),
                        bwrap_args_isolated_net(
                            &profile_dir,
                            &chromium_dir,
                            &sock,
                            &bridge,
                            &staged,
                            &inner,
                        ),
                    )
                } else {
                    (
                        bwrap.clone(),
                        bwrap_args(&profile_dir, &chromium_dir, &staged, &inner),
                    )
                }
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
        let child = command
            .spawn()
            .map_err(|e| format!("worker spawn failed: {e}"))?;
        Ok((child, unix_proxy))
    })();
    match spawn_result {
        Ok((child, unix_proxy)) => Ok(RunningWorker {
            _proxy: unix_proxy.or(proxy),
            claim,
            permit,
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
        let dom_bytes = {
            use std::io::Read;
            let mut buf = Vec::new();
            if let Ok(file) = std::fs::File::open(&stdout_path) {
                let _ = file.take(self.max_dom_bytes as u64).read_to_end(&mut buf);
            }
            buf
        };
        let result_digest = crate::browser_manifest::sha256_bytes(&dom_bytes);
        // One-use CAS consume after exit, bound to the exact result
        // digest + permit nonce: a revoke during the run, a replay,
        // a swapped result, or a second wait_ingest all fail here.
        ledger.ingest_result_digest(&self.claim, &self.permit, &result_digest)?;
        let dom = String::from_utf8_lossy(&dom_bytes).into_owned();
        Ok(WorkerOutcome {
            marker_found: !marker.is_empty() && dom.contains(marker),
            dom,
            generation: self.claim.generation,
            exit_code: status.code(),
            result_digest,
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
        let sig = crate::browser_manifest::sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 1)
            .unwrap();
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
            signer_epoch: 1,
            sandbox,
            allowed_origins: vec!["https://example.com".into()],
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
        let sig = sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 1).unwrap();
        let stage = root.join("stage");
        std::fs::create_dir_all(&stage).unwrap();
        let staged = verify_and_stage(&bin, &sha, &key.public_key_hex, &sig, 1, &stage).unwrap();
        assert_eq!(std::fs::read(&staged).unwrap(), bytes);
        // Tampered binary: digest and signature no longer match.
        std::fs::write(&bin, "#!/bin/sh\necho evil\n").unwrap();
        let stage2 = root.join("stage2");
        std::fs::create_dir_all(&stage2).unwrap();
        assert!(verify_and_stage(&bin, &sha, &key.public_key_hex, &sig, 1, &stage2).is_err());
        // Forged signature over correct digest rejected.
        let bad_sig = "00".repeat(64);
        let stage3 = root.join("stage3");
        std::fs::create_dir_all(&stage3).unwrap();
        assert!(
            verify_and_stage(&staged, &sha, &key.public_key_hex, &bad_sig, 1, &stage3).is_err()
        );
        // Empty signer material fails closed.
        let stage4 = root.join("stage4");
        std::fs::create_dir_all(&stage4).unwrap();
        assert!(verify_and_stage(&staged, &sha, "", "", 1, &stage4).is_err());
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
        assert!(outer.iter().any(|a| a == "--cap-drop"), "{outer:?}");
    }

    #[test]
    fn browser_worker_proxy_fence_denies_direct_ip_and_unlisted() {
        // Decision table: only exact allowlisted host:port CONNECT passes.
        assert!(proxy_connect_allowed("example.com:443", "example.com", 443));
        assert!(
            !proxy_connect_allowed("93.184.216.34:443", "example.com", 443),
            "direct-IP denied"
        );
        assert!(!proxy_connect_allowed("127.0.0.1:443", "example.com", 443));
        assert!(!proxy_connect_allowed(
            "evil.example:443",
            "example.com",
            443
        ));
        assert!(!proxy_connect_allowed(
            "sub.example.com:443",
            "example.com",
            443
        ));
        assert!(!proxy_connect_allowed(
            "example.com:8443",
            "example.com",
            443
        ));
        assert!(!proxy_connect_allowed("example.com", "example.com", 443));
        // Live socket: proxy answers 403 to direct-IP CONNECT, never dials it.
        let proxy = start_egress_proxy("example.com".into(), 443).unwrap();
        use std::io::{Read as _, Write as _};
        for authority in ["127.0.0.1:443", "93.184.216.34:443", "evil.example:443"] {
            let mut sock = std::net::TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            write!(
                sock,
                "CONNECT {authority} HTTP/1.1\r\nHost: {authority}\r\n\r\n"
            )
            .unwrap();
            let mut resp = String::new();
            sock.read_to_string(&mut resp).unwrap();
            assert!(resp.contains("403"), "{authority} -> {resp}");
        }
        // Plain-HTTP proxy form is denied too (https CONNECT only).
        let mut sock = std::net::TcpStream::connect(("127.0.0.1", proxy.port())).unwrap();
        sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(
            sock,
            "GET http://example.com/ HTTP/1.1\r\nHost: example.com\r\n\r\n"
        )
        .unwrap();
        let mut resp = String::new();
        sock.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("403"), "{resp}");
        drop(proxy);
        // Chromium argv carries the proxy + UDP bypass fences.
        let profile = std::path::Path::new("/tmp/profile-gen1");
        let args = chromium_args_proxied(
            &SandboxMode::Bubblewrap {
                bwrap: PathBuf::from("/usr/bin/bwrap"),
            },
            profile,
            "https://example.com/",
            "example.com",
            Some("http://127.0.0.1:18080"),
        );
        assert!(
            args.iter()
                .any(|a| a == "--proxy-server=http://127.0.0.1:18080"),
            "{args:?}"
        );
        assert!(args.iter().any(|a| a == "--disable-quic"), "{args:?}");
        assert!(
            args.iter().any(|a| a.contains("disable_non_proxied_udp")),
            "{args:?}"
        );
        assert!(
            args.iter()
                .any(|a| a.contains("EXCLUDE example.com,EXCLUDE 127.0.0.1")),
            "proxy host excluded from resolver fence: {args:?}"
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

    #[test]
    fn browser_worker_live_bwrap_netns_bridge_args() {
        let profile = std::path::Path::new("/tmp/profile-gen1");
        let inner = chromium_args_proxied(
            &SandboxMode::Bubblewrap {
                bwrap: PathBuf::from("/usr/bin/bwrap"),
            },
            profile,
            "https://example.com/",
            "example.com",
            Some("http://127.0.0.1:18080"),
        );
        let outer = bwrap_args_isolated_net(
            profile,
            std::path::Path::new("/usr/bin"),
            std::path::Path::new("/tmp/profile-gen1/proxy.sock"),
            std::path::Path::new("/tmp/profile-gen1/proxy-bridge.py"),
            std::path::Path::new("/tmp/profile-gen1/worker-bin"),
            &inner,
        );
        assert!(
            outer.iter().any(|a| a == "--unshare-net"),
            "live bwrap must unshare net: {outer:?}"
        );
        let sep = outer.iter().position(|a| a == "--").unwrap();
        assert_eq!(outer[sep - 4], "/usr/bin/python3");
        assert_eq!(outer[sep - 3], "/tmp/profile-gen1/proxy-bridge.py");
        assert_eq!(outer[sep - 2], "/tmp/profile-gen1/proxy.sock");
        assert_eq!(outer[sep - 1], PROXY_BRIDGE_PORT.to_string());
        assert_eq!(outer[sep + 1], "/tmp/profile-gen1/worker-bin");
        assert!(
            inner
                .iter()
                .any(|a| a == "--proxy-server=http://127.0.0.1:18080"),
            "{inner:?}"
        );
        // Loopback fixture argv is unchanged: shared net, no bridge.
        let fixture = bwrap_args(
            profile,
            std::path::Path::new("/usr/bin"),
            std::path::Path::new("/tmp/profile-gen1/worker-bin"),
            &inner,
        );
        assert!(!fixture.iter().any(|a| a == "--unshare-net"));
        assert!(!fixture.iter().any(|a| a.contains("proxy-bridge")));
    }

    #[cfg(unix)]
    #[test]
    fn browser_worker_unix_proxy_bridge_fence_denies_direct_ip() {
        use std::io::{Read as _, Write as _};
        let root = temp_root("unix-bridge");
        let sock = root.join("proxy.sock");
        let proxy = start_egress_proxy_unix(&sock, "example.com".into(), 443).unwrap();
        assert_eq!(proxy.port(), 0, "no TCP listener in netns mode");
        // Direct unix CONNECT to a direct IP is denied, never dialed.
        let mut direct = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        direct
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            direct,
            "CONNECT 127.0.0.1:443 HTTP/1.1\r\nHost: 127.0.0.1:443\r\n\r\n"
        )
        .unwrap();
        let mut resp = String::new();
        direct.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("403"), "{resp}");
        drop(direct);
        // Through the real bridge script: TCP in -> unix -> proxy 403.
        let bridge = root.join("proxy-bridge.py");
        std::fs::write(&bridge, PROXY_BRIDGE_PY).unwrap();
        let free = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let bridge_port = free.local_addr().unwrap().port();
        drop(free);
        let mut child = std::process::Command::new("/usr/bin/python3")
            .arg(&bridge)
            .arg(&sock)
            .arg(bridge_port.to_string())
            .arg("--")
            .arg("/usr/bin/python3")
            .arg("-c")
            .arg("import time; time.sleep(10)")
            .spawn()
            .unwrap();
        let mut via_bridge = None;
        for _ in 0..50 {
            if let Ok(stream) = std::net::TcpStream::connect(("127.0.0.1", bridge_port)) {
                via_bridge = Some(stream);
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let mut via_bridge = via_bridge.expect("bridge listens");
        via_bridge
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        write!(
            via_bridge,
            "CONNECT 93.184.216.34:443 HTTP/1.1\r\nHost: 93.184.216.34:443\r\n\r\n"
        )
        .unwrap();
        let mut resp = String::new();
        via_bridge.read_to_string(&mut resp).unwrap();
        assert!(resp.contains("403"), "bridge direct-IP -> {resp}");
        let _ = child.kill();
        let _ = child.wait();
        drop(proxy);
        assert!(!sock.exists(), "proxy socket removed on drop");
    }
}

#[cfg(test)]
mod broker_worker_tests {
    use super::*;
    #[test]
    fn browser_broker_public_ip_denies_mapped_and_special_v6() {
        for ip in [
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:192.168.1.1",
            "::ffff:169.254.1.1",
            "::ffff:100.64.0.1",
            "::127.0.0.1",
            "2001:db8::1",
            "100::1",
            "fe80::1",
            "fd00::1",
            "::1",
        ] {
            assert!(!public_ip(ip.parse().unwrap()), "{ip} must be denied");
        }
        for ip in [
            "93.184.216.34",
            "2606:2800:21f:cb07:6820:80da:af6b:8b2c",
            "::ffff:93.184.216.34",
        ] {
            assert!(public_ip(ip.parse().unwrap()), "{ip} must be public");
        }
    }
    #[test]
    fn browser_broker_signer_epoch_bound_in_manifest() {
        use crate::browser_manifest::{
            generate_signing_key, sha256_bytes, sign_manifest, verify_and_stage,
        };
        let root = std::env::temp_dir().join(format!("tara-m2-epoch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let bin = root.join("bin");
        std::fs::write(&bin, "#!/bin/sh\necho ok\n").unwrap();
        let bytes = std::fs::read(&bin).unwrap();
        let sha = sha256_bytes(&bytes);
        let key = generate_signing_key().unwrap();
        let sig3 = sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 3).unwrap();
        let stage = root.join("s3");
        std::fs::create_dir_all(&stage).unwrap();
        assert!(verify_and_stage(&bin, &sha, &key.public_key_hex, &sig3, 3, &stage).is_ok());
        // Same signature under a different epoch (rotation rollback) denied.
        let stage2 = root.join("s2");
        std::fs::create_dir_all(&stage2).unwrap();
        assert!(verify_and_stage(&bin, &sha, &key.public_key_hex, &sig3, 2, &stage2).is_err());
        // Epoch 0 never valid.
        assert!(sign_manifest(&key.pkcs8, &sha, bytes.len() as u64, 0).is_err());
        let stage0 = root.join("s0");
        std::fs::create_dir_all(&stage0).unwrap();
        assert!(verify_and_stage(&bin, &sha, &key.public_key_hex, &sig3, 0, &stage0).is_err());
    }
}
