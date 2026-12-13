"""Configuration. Everything is off by default. Three separate switches:
  enabled          - any use at all (reads, local drafts)
  writes_enabled   - approved writes that notify nobody: create a draft in Outlook Drafts, create/update an event
                     with no attendees, RSVP without sending a response
  sending_enabled  - approved actions that e-mail or notify OTHER people: send, reply, forward, event invitations or
                     updates to attendees, RSVP responses to the organizer
Tokens come only from a provider you pass in (env var, 0600 file, callable, or an injected MSAL-like app)."""
import os
import re
import stat

from .errors import AuthRequired
from .query import valid_address
from .tz import DEFAULT_TZ, resolve_tz


def env_token_provider(environ=None, var="TARA_OUTLOOK_ACCESS_TOKEN"):
    """Re-reads the environment on every call, so an externally refreshed token is picked up."""
    def get_token(refresh=False):
        tok = (os.environ if environ is None else environ).get(var, "")
        if not tok.strip():
            raise AuthRequired("no token in the configured environment variable")
        return tok.strip()
    return get_token


def file_token_provider(path):
    """Reads a local file holding only the access token. On POSIX it must not be group/other accessible."""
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


def msal_token_provider(app, scopes, account=None):
    """Adapter for an MSAL-style public client you built and signed in yourself (this package never imports msal).
    app.acquire_token_silent(scopes, account=...) must return a dict with 'access_token'. refresh=True forces a
    new token when the app supports force_refresh. Error details from the result are never copied into messages."""
    scopes = list(scopes)

    def get_token(refresh=False):
        try:
            kw = {"account": account}
            if refresh:
                kw["force_refresh"] = True
            res = app.acquire_token_silent(scopes, **kw)
        except Exception as e:
            raise AuthRequired("token app failed (%s)" % type(e).__name__) from None
        tok = res.get("access_token") if isinstance(res, dict) else None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("no cached token: sign in again with the host's login flow")
        return tok
    return get_token


def _split(v):
    return [x for x in (v or "").replace(",", " ").split() if x]


def _allow(entries):
    """None = no allow-list. Otherwise a frozenset of lower-case addresses and '@domain' entries."""
    if entries is None:
        return None
    out = set()
    for e in entries:
        if re.search(r"[\x00-\x1f\x7f]", str(e)):
            raise ValueError("bad allow-list entry")
        e = str(e).strip().lower()
        if e.startswith("@"):
            if len(e) < 4 or "@" in e[1:] or " " in e:
                raise ValueError("bad allow-list domain entry")
            out.add(e)
        else:
            out.add(valid_address(e))
    return frozenset(out)


class OutlookConfig:
    """enabled / writes_enabled / sending_enabled must be exactly True. token_provider(refresh=False) -> delegated
    access token. granted_scopes: delegated scopes the stored consent really has. allowed_recipients: optional
    allow-list of addresses or '@domain' entries that may receive mail or invitations (None = no list; the approver
    still sees every exact recipient). download_dir: where attachments may be saved (None = downloads refused).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate)."""

    def __init__(self, enabled=False, writes_enabled=False, sending_enabled=False, token_provider=None,
                 granted_scopes=(), approver=None, allowed_recipients=None, default_timezone=DEFAULT_TZ,
                 download_dir=None, max_attachment_bytes=5 * 1024 * 1024, timeout=30, max_retries=3, base_delay=0.5,
                 max_retry_after=60.0, max_response_bytes=4 * 1024 * 1024, draft_ttl_seconds=3600,
                 max_body_chars=20000, max_recipients=20):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.sending_enabled = sending_enabled is True
        self.token_provider = token_provider
        self.granted_scopes = frozenset(str(s).strip().rsplit("/", 1)[-1].lower() for s in (granted_scopes or ()))
        self.approver = approver
        self.allowed_recipients = _allow(allowed_recipients)
        self.default_timezone = resolve_tz(default_timezone)[0]
        self.download_dir = download_dir
        self.max_attachment_bytes = max(1, min(int(max_attachment_bytes), 10 * 1024 * 1024))
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_retry_after = max_retry_after
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.draft_ttl_seconds = draft_ttl_seconds
        self.max_body_chars = max(1, min(int(max_body_chars), 50000))
        self.max_recipients = max(1, min(int(max_recipients), 100))

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_OUTLOOK_ENABLED=1, _WRITES=1, _SENDING=1, _SCOPES, _ALLOWED_RECIPIENTS, _TIMEZONE, _DOWNLOAD_DIR.
        The token is never read here: pass token_provider yourself."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_OUTLOOK_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_OUTLOOK_WRITES") == "1")
        kw.setdefault("sending_enabled", env.get("TARA_OUTLOOK_SENDING") == "1")
        kw.setdefault("granted_scopes", _split(env.get("TARA_OUTLOOK_SCOPES")))
        if env.get("TARA_OUTLOOK_ALLOWED_RECIPIENTS"):
            kw.setdefault("allowed_recipients", _split(env["TARA_OUTLOOK_ALLOWED_RECIPIENTS"]))
        if env.get("TARA_OUTLOOK_TIMEZONE"):
            kw.setdefault("default_timezone", env["TARA_OUTLOOK_TIMEZONE"])
        if env.get("TARA_OUTLOOK_DOWNLOAD_DIR"):
            kw.setdefault("download_dir", env["TARA_OUTLOOK_DOWNLOAD_DIR"])
        return cls(**kw)

    def recipient_ok(self, address):
        if self.allowed_recipients is None:
            return True
        a = address.lower()
        return a in self.allowed_recipients or ("@" + a.rsplit("@", 1)[-1]) in self.allowed_recipients

    def __repr__(self):
        return "OutlookConfig(enabled=%r, writes=%r, sending=%r, scopes=%d, tz=%s, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.sending_enabled, len(self.granted_scopes), self.default_timezone)
