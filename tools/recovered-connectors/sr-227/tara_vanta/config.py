"""Configuration. Everything is off by default; allow-lists start empty.
  enabled         - any use at all (reads, local drafts)
  writes_enabled  - approved writes: upload an evidence file to a document, add a comment
Credentials come only from providers you pass in (env var, 0600 file, callable). See auth.py for client-credentials."""
import os
import stat

from .errors import AuthRequired


def env_token_provider(environ=None, var="TARA_VANTA_ACCESS_TOKEN"):
    """A pre-minted access token from the environment (re-read on every call)."""
    def get_token(refresh=False):
        tok = (os.environ if environ is None else environ).get(var, "")
        if not tok.strip():
            raise AuthRequired("no token in the configured environment variable")
        return tok.strip()
    return get_token


def _read_secret_file(path, what):
    try:
        st = os.stat(path)
        if os.name == "posix" and st.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
            raise AuthRequired("%s file permissions too open (use chmod 600)" % what)
        with open(path, "r", encoding="utf-8") as fh:
            val = fh.read(16384).strip()
    except OSError:
        raise AuthRequired("%s file not readable" % what) from None
    if not val:
        raise AuthRequired("%s file is empty" % what)
    return val


def file_secret(path, what="secret"):
    """Callable returning the contents of a local 0600 file (client id or client secret)."""
    return lambda: _read_secret_file(path, what)


def env_secret(var, environ=None):
    """Callable returning an environment variable (client id or client secret)."""
    def get():
        v = (os.environ if environ is None else environ).get(var, "")
        if not v.strip():
            raise AuthRequired("environment variable for the credential is not set")
        return v.strip()
    return get


def file_token_provider(path):
    return lambda refresh=False: _read_secret_file(path, "token")


def _split(v, sep=None):
    return [x for x in (v or "").replace(",", " ").split(sep) if x] if sep is None else [x for x in (v or "").split(sep) if x]


class VantaConfig:
    """enabled / writes_enabled must be exactly True. token_provider(refresh=False) -> access token.
    granted_scopes: OAuth scopes your API app really has (empty = every call refused).
    upload_dirs: ALLOW-LIST of existing local directories evidence files may be read from (empty = uploads refused).
    include_people_email: people results omit e-mail addresses unless True.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate)."""

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, granted_scopes=(), approver=None,
                 upload_dirs=(), max_upload_bytes=5 * 1024 * 1024, include_people_email=False, timeout=30,
                 max_retries=3, base_delay=0.5, max_retry_after=60.0, max_response_bytes=4 * 1024 * 1024,
                 draft_ttl_seconds=3600, max_comment_chars=4000):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.token_provider = token_provider
        self.granted_scopes = frozenset(str(s).strip().lower() for s in (granted_scopes or ()) if str(s).strip())
        self.approver = approver
        self.upload_dirs = tuple(os.path.realpath(d) for d in (upload_dirs or ()) if isinstance(d, str) and d)
        self.max_upload_bytes = max(1, min(int(max_upload_bytes), 20 * 1024 * 1024))
        self.include_people_email = include_people_email is True
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_retry_after = max_retry_after
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.draft_ttl_seconds = draft_ttl_seconds
        self.max_comment_chars = max(1, min(int(max_comment_chars), 10000))

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_VANTA_ENABLED=1, _WRITES=1, _SCOPES (space/comma list), _UPLOAD_DIRS (os.pathsep list),
        _PEOPLE_EMAIL=1. Credentials are never read here: pass token_provider yourself."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_VANTA_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_VANTA_WRITES") == "1")
        kw.setdefault("granted_scopes", _split(env.get("TARA_VANTA_SCOPES")))
        kw.setdefault("include_people_email", env.get("TARA_VANTA_PEOPLE_EMAIL") == "1")
        if env.get("TARA_VANTA_UPLOAD_DIRS"):
            kw.setdefault("upload_dirs", _split(env["TARA_VANTA_UPLOAD_DIRS"], os.pathsep))
        return cls(**kw)

    def __repr__(self):
        return "VantaConfig(enabled=%r, writes=%r, scopes=%d, upload_dirs=%d, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled, len(self.granted_scopes), len(self.upload_dirs))
