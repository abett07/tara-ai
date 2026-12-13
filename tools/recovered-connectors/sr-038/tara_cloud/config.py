"""Configuration. Everything is off by default; nothing leaves the device unless enabled, a backend host is
allow-listed, a key is configured and the user approves a draft."""
import ipaddress
import os
import re

_NAME_RE = re.compile(r"^[a-z0-9][a-z0-9_\-]{0,31}$")
_HOST_RE = re.compile(r"^(?=.{1,253}$)[a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?(\.[a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?)*$")

DEFAULT_EXCLUDES = (
    ".git", ".ssh", ".gnupg", ".tara_cloud_trash", "__pycache__", "*.pyc", "*.tmp", "*.lock", "*.sqlite-journal",
    "*.token", "*.key", "*.pem", "*.p12", "*.pfx", "*.kdbx", "id_rsa*", "id_ed25519*", "id_ecdsa*", ".env", "*.env",
    "*secret*", "*credential*", "*password*",
)
PUBLIC_CLOUD_SUFFIXES = ("amazonaws.com", "googleapis.com", "google.com", "dropbox.com", "dropboxapi.com",
                         "microsoft.com", "live.com", "onedrive.com", "windows.net", "azure.com", "backblazeb2.com",
                         "cloudflare.com", "r2.cloudflarestorage.com", "digitaloceanspaces.com", "wasabisys.com")


def valid_name(value):
    return isinstance(value, str) and bool(_NAME_RE.match(value))


def valid_host(value):
    if not isinstance(value, str):
        return False
    h = value.strip().lower().rstrip(".")
    if "://" in h or "/" in h or "@" in h or ":" in h:
        return False
    return bool(_HOST_RE.match(h))


def is_private_host(host):
    """Loopback, RFC1918, Tailscale CGNAT (100.64.0.0/10), link-local or a *.ts.net / .local / .lan name:
    the only hosts for which plain http is tolerated (the payload is end-to-end encrypted anyway)."""
    h = (host or "").lower().rstrip(".")
    if h == "localhost" or h.endswith((".ts.net", ".local", ".lan", ".internal")):
        return True
    try:
        ip = ipaddress.ip_address(h.strip("[]"))
    except ValueError:
        return False
    return ip.is_loopback or ip.is_private or ip.is_link_local or ip in ipaddress.ip_network("100.64.0.0/10")


def is_public_cloud_host(host):
    h = (host or "").lower().rstrip(".")
    return any(h == s or h.endswith("." + s) for s in PUBLIC_CLOUD_SUFFIXES)


class CloudConfig:
    """enabled and writes_enabled must be exactly True.

    namespace: separates independent sync sets on one backend. device_id: names this machine in manifests.
    sync_root + sync_paths: only these relative paths under sync_root are ever read for upload.
    restore_targets: extra absolute directories a restore may write to (sync_root is always allowed).
    approver: callable(draft_id, approval, preview) that must return the literal True for any write.
    state_path: JSON file (chmod 600) remembering the last synced snapshot and highest head seq seen (rollback check);
    None keeps it in memory only.
    """

    def __init__(self, enabled=False, writes_enabled=False, namespace="tara", device_id="device", sync_root=None,
                 sync_paths=(), exclude_patterns=DEFAULT_EXCLUDES, restore_targets=(), allowed_hosts=(),
                 allow_public_cloud=False, approver=None, state_path=None, chunk_size=1 << 20,
                 max_file_bytes=64 << 20, max_files=5000, max_total_bytes=2 << 30, max_manifest_bytes=8 << 20,
                 max_list_results=2000, max_verify_bytes=256 << 20, retention_keep_last=10, retention_keep_days=90,
                 gc_grace_seconds=86400, draft_ttl_seconds=3600, timeout=30, max_retries=2, max_retry_wait=30.0,
                 max_preview_items=100):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        if not valid_name(namespace):
            raise ValueError("namespace must match [a-z0-9][a-z0-9_-]{0,31}")
        if not valid_name(device_id):
            raise ValueError("device_id must match [a-z0-9][a-z0-9_-]{0,31}")
        self.namespace, self.device_id = namespace, device_id
        if sync_root is not None and not (isinstance(sync_root, str) and os.path.isabs(sync_root)):
            raise ValueError("sync_root must be an absolute path")
        self.sync_root = os.path.normpath(sync_root) if sync_root else None
        paths = []
        for p in sync_paths or ():
            if not isinstance(p, str) or not p or os.path.isabs(p) or ".." in p.replace("\\", "/").split("/") \
                    or "\x00" in p:
                raise ValueError("sync_paths must be relative paths without '..'")
            paths.append(os.path.normpath(p).replace(os.sep, "/"))
        self.sync_paths = tuple(paths)
        self.exclude_patterns = tuple(str(x) for x in exclude_patterns)
        rt = []
        for t in restore_targets or ():
            if not (isinstance(t, str) and os.path.isabs(t)) or os.path.normpath(t) == "/":
                raise ValueError("restore_targets must be absolute directories other than /")
            rt.append(os.path.normpath(t))
        self.restore_targets = tuple(rt)
        hosts = []
        for h in allowed_hosts or ():
            if not valid_host(h):
                raise ValueError("invalid allowed host: %r" % (h,))
            hosts.append(h.strip().lower().rstrip("."))
        self.allowed_hosts = frozenset(hosts)
        self.allow_public_cloud = allow_public_cloud is True
        self.approver = approver
        self.state_path = state_path
        self.chunk_size = max(64 << 10, min(int(chunk_size), 8 << 20))
        self.max_object_bytes = self.chunk_size + 4096
        self.max_file_bytes = max(1, min(int(max_file_bytes), 1 << 32))
        self.max_files = max(1, min(int(max_files), 100000))
        self.max_total_bytes = max(1, min(int(max_total_bytes), 1 << 40))
        self.max_manifest_bytes = max(10000, min(int(max_manifest_bytes), 64 << 20))
        self.max_list_results = max(10, min(int(max_list_results), 100000))
        self.max_verify_bytes = max(0, int(max_verify_bytes))
        self.retention_keep_last = max(1, int(retention_keep_last))
        self.retention_keep_days = max(0, int(retention_keep_days))
        self.gc_grace_seconds = max(0, int(gc_grace_seconds))
        self.draft_ttl_seconds = max(60, int(draft_ttl_seconds))
        self.timeout = max(1, min(int(timeout), 120))
        self.max_retries = max(0, min(int(max_retries), 5))
        self.max_retry_wait = max(0.0, float(max_retry_wait))
        self.max_preview_items = max(10, min(int(max_preview_items), 500))

    def host_allowed(self, host):
        return (host or "").lower().rstrip(".") in self.allowed_hosts

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_CLOUD_ENABLED=1, TARA_CLOUD_WRITES=1, TARA_CLOUD_NAMESPACE, TARA_CLOUD_DEVICE, TARA_CLOUD_ROOT,
        TARA_CLOUD_PATHS=a,b  TARA_CLOUD_HOSTS=h1,h2  TARA_CLOUD_STATE=/path/state.json"""
        env = os.environ if environ is None else environ

        def lst(name):
            return [x for x in env.get(name, "").replace(" ", "").split(",") if x]
        kw.setdefault("enabled", env.get("TARA_CLOUD_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_CLOUD_WRITES") == "1")
        for var, arg in (("TARA_CLOUD_NAMESPACE", "namespace"), ("TARA_CLOUD_DEVICE", "device_id"),
                         ("TARA_CLOUD_ROOT", "sync_root"), ("TARA_CLOUD_STATE", "state_path")):
            if env.get(var):
                kw.setdefault(arg, env[var])
        kw.setdefault("sync_paths", lst("TARA_CLOUD_PATHS"))
        kw.setdefault("allowed_hosts", lst("TARA_CLOUD_HOSTS"))
        return cls(**kw)

    def __repr__(self):
        return "CloudConfig(enabled=%r, writes_enabled=%r, namespace=%r, hosts=%d)" % (
            self.enabled, self.writes_enabled, self.namespace, len(self.allowed_hosts))
