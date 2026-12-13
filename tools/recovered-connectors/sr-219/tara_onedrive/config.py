"""Configuration. Everything is off by default; writes need a second, separate switch plus a write-drive allow-list.
Tokens are never read from anything but a provider you pass in (env var or 0600 local file helpers below).
Token acquisition (OAuth device-code / auth-code + PKCE, refresh) is NOT done here: the host supplies a provider."""
import os
import re
import stat

from .errors import AuthRequired
from .state import MemoryDeltaStore

HARD_MAX_DOWNLOAD = 256 * 1024 * 1024      # Graph /content is read into memory by the stdlib transport
HARD_MAX_UPLOAD = 64 * 1024 * 1024         # simple PUT upload only (Graph documents up to 250 MB; larger needs an upload session)
DEFAULT_DOWNLOAD_HOSTS = ("sharepoint.com", "1drv.com", "microsoftpersonalcontent.com", "onedrive.live.com")
DRIVE_RE = re.compile(r"^(?:me|[A-Za-z0-9!_.\-=,]{1,256})$")


def env_token_provider(environ=None, var="TARA_ONEDRIVE_ACCESS_TOKEN"):
    """Re-reads the environment on every call, so an externally refreshed token is picked up (refresh=True too)."""
    def get_token(refresh=False):
        tok = (os.environ if environ is None else environ).get(var, "")
        if not tok.strip():
            raise AuthRequired("no token in the configured environment variable")
        return tok.strip()
    return get_token


def file_token_provider(path):
    """Reads a local file holding only the access token. On POSIX the file must not be group/other readable."""
    def get_token(refresh=False):
        try:
            st = os.stat(path)
            if os.name == "posix" and st.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
                raise AuthRequired("token file permissions too open (use chmod 600)")
            with open(path, "r", encoding="utf-8") as fh:
                tok = fh.read(16384).strip()
        except OSError:
            raise AuthRequired("token file not readable") from None
        if not tok:
            raise AuthRequired("token file is empty")
        return tok
    return get_token


def _split(v):
    return [x for x in (v or "").split() if x]


def _bounded(v, lo, hi):
    return max(lo, min(int(v), hi))


class OneDriveConfig:
    """enabled / writes_enabled must be exactly True. token_provider(refresh=False) -> delegated access token.

    granted_scopes: delegated scopes the stored consent really has (the host knows this from sign-in).
    allowed_drive_ids: optional READ allow-list ('me' = the signed-in user's own OneDrive). None = any drive the user can see.
    allowed_write_drive_ids: REQUIRED for any draft/apply of a write; empty = nothing can be changed.
    download_dir / upload_dir: the ONLY local directories downloads are written to / uploads are read from (None = off).
    allow_anonymous_links: anyone-with-the-link sharing. Default False; even when True it needs expires_days <= max_anonymous_days.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    delta_store: where delta tokens live (MemoryDeltaStore by default; FileDeltaStore for persistence).
    """

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, granted_scopes=(), approver=None,
                 allowed_drive_ids=None, allowed_write_drive_ids=(), download_dir=None, upload_dir=None,
                 max_download_bytes=25 * 1024 * 1024, max_upload_bytes=4 * 1024 * 1024,
                 allow_anonymous_links=False, max_anonymous_days=7, download_host_suffixes=DEFAULT_DOWNLOAD_HOSTS,
                 delta_store=None, timeout=60, max_retries=3, base_delay=0.5, max_retry_after=60.0,
                 max_response_bytes=4 * 1024 * 1024, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.token_provider = token_provider
        self.granted_scopes = frozenset(str(s).strip().rsplit("/", 1)[-1].lower() for s in (granted_scopes or ()))
        self.approver = approver
        self.allowed_drive_ids = None if allowed_drive_ids is None else frozenset(allowed_drive_ids)
        self.allowed_write_drive_ids = frozenset(allowed_write_drive_ids or ())
        self.download_dir = download_dir
        self.upload_dir = upload_dir
        self.max_download_bytes = _bounded(max_download_bytes, 1, HARD_MAX_DOWNLOAD)
        self.max_upload_bytes = _bounded(max_upload_bytes, 1, HARD_MAX_UPLOAD)
        self.allow_anonymous_links = allow_anonymous_links is True
        self.max_anonymous_days = _bounded(max_anonymous_days, 1, 30)
        self.download_host_suffixes = tuple(str(h).lower().lstrip(".") for h in (download_host_suffixes or ()))
        self.delta_store = delta_store if delta_store is not None else MemoryDeltaStore()
        self.timeout, self.max_retries, self.base_delay = timeout, _bounded(max_retries, 0, 8), base_delay
        self.max_retry_after = max_retry_after
        self.max_response_bytes = _bounded(max_response_bytes, 1024, 16 * 1024 * 1024)
        self.draft_ttl_seconds = draft_ttl_seconds

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_ONEDRIVE_ENABLED=1, _WRITES=1, _SCOPES, _DRIVES, _WRITE_DRIVES (space separated), _DOWNLOAD_DIR,
        _UPLOAD_DIR. Token: pass token_provider yourself (env_token_provider or file_token_provider)."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_ONEDRIVE_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_ONEDRIVE_WRITES") == "1")
        kw.setdefault("granted_scopes", _split(env.get("TARA_ONEDRIVE_SCOPES")))
        if env.get("TARA_ONEDRIVE_DRIVES"):
            kw.setdefault("allowed_drive_ids", _split(env["TARA_ONEDRIVE_DRIVES"]))
        kw.setdefault("allowed_write_drive_ids", _split(env.get("TARA_ONEDRIVE_WRITE_DRIVES")))
        if env.get("TARA_ONEDRIVE_DOWNLOAD_DIR"):
            kw.setdefault("download_dir", env["TARA_ONEDRIVE_DOWNLOAD_DIR"])
        if env.get("TARA_ONEDRIVE_UPLOAD_DIR"):
            kw.setdefault("upload_dir", env["TARA_ONEDRIVE_UPLOAD_DIR"])
        return cls(**kw)

    def __repr__(self):
        return "OneDriveConfig(enabled=%r, writes_enabled=%r, scopes=%d, write_drives=%d, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled, len(self.granted_scopes), len(self.allowed_write_drive_ids))
