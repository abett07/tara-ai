"""Configuration. Everything is off by default; writes need a second, separate switch plus a send-target allow-list.
Tokens are never read from anything but a provider you pass in (env var or 0600 local file helpers below)."""
import os
import stat

from .errors import AuthRequired


def env_token_provider(environ=None, var="TARA_TEAMS_ACCESS_TOKEN"):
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


class TeamsConfig:
    """enabled / writes_enabled must be exactly True. token_provider(refresh=False) -> delegated access token.

    granted_scopes: delegated scopes the stored consent really has (the host knows this from sign-in).
    allowed_team_ids / allowed_chat_ids: optional read allow-lists (None = any the signed-in user can see).
    allowed_send_targets: REQUIRED for any send: strings 'channel:<team_id>/<channel_id>' or 'chat:<chat_id>'.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    """

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, granted_scopes=(), approver=None,
                 allowed_team_ids=None, allowed_chat_ids=None, allowed_send_targets=(), timeout=30,
                 max_retries=3, base_delay=0.5, max_retry_after=60.0, max_response_bytes=4 * 1024 * 1024,
                 draft_ttl_seconds=3600, max_body_chars=10000):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.token_provider = token_provider
        self.granted_scopes = frozenset(str(s).strip().rsplit("/", 1)[-1].lower() for s in (granted_scopes or ()))
        self.approver = approver
        self.allowed_team_ids = None if allowed_team_ids is None else frozenset(allowed_team_ids)
        self.allowed_chat_ids = None if allowed_chat_ids is None else frozenset(allowed_chat_ids)
        self.allowed_send_targets = frozenset(allowed_send_targets or ())
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_retry_after = max_retry_after
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.draft_ttl_seconds, self.max_body_chars = draft_ttl_seconds, max(1, min(int(max_body_chars), 25000))

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_TEAMS_ENABLED=1, TARA_TEAMS_WRITES=1, TARA_TEAMS_SCOPES, TARA_TEAMS_ALLOWED_TEAMS,
        TARA_TEAMS_ALLOWED_CHATS, TARA_TEAMS_SEND_TARGETS (space separated). Token: pass token_provider yourself
        (env_token_provider or file_token_provider); it is never stored on the config object's repr."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_TEAMS_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_TEAMS_WRITES") == "1")
        kw.setdefault("granted_scopes", _split(env.get("TARA_TEAMS_SCOPES")))
        if env.get("TARA_TEAMS_ALLOWED_TEAMS"):
            kw.setdefault("allowed_team_ids", _split(env["TARA_TEAMS_ALLOWED_TEAMS"]))
        if env.get("TARA_TEAMS_ALLOWED_CHATS"):
            kw.setdefault("allowed_chat_ids", _split(env["TARA_TEAMS_ALLOWED_CHATS"]))
        kw.setdefault("allowed_send_targets", _split(env.get("TARA_TEAMS_SEND_TARGETS")))
        return cls(**kw)

    def __repr__(self):
        return "TeamsConfig(enabled=%r, writes_enabled=%r, scopes=%d, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled, len(self.granted_scopes))
