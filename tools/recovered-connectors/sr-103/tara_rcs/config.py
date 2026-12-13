"""Configuration. Everything is off by default. Sending needs a second, separate switch, a recipient allow-list,
and a recorded opt-in per recipient. The SMS fallback is a third switch and also needs an injected provider."""
import os
import re
import stat

from .errors import AuthRequired

DEFAULT_OPTOUT = ("stop", "stop all", "unsubscribe", "cancel", "end", "quit", "opt out", "optout")
DEFAULT_OPTIN = ("start", "unstop", "subscribe", "opt in", "optin")
_AGENT = re.compile(r"^[A-Za-z0-9_\-.@]{3,100}\Z")
_HOST = re.compile(r"^(?=.{1,253}$)([a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?\.)+[a-z]{2,24}\Z")
_PATH = re.compile(r"^/[A-Za-z0-9_\-/]{0,100}\Z")


def normalize_number(value):
    """'+1 (555) 123-4567' -> '+15551234567' (E.164, country code required). Raises ValueError."""
    if not isinstance(value, str):
        raise ValueError("phone number must be a string")
    s = re.sub(r"[\s().\-]", "", value)
    if s.startswith("+"):
        s = s[1:]
    if not re.match(r"^[1-9]\d{7,14}\Z", s):
        raise ValueError("invalid phone number (need 8-15 digits, country code first, e.g. +15551234567)")
    return "+" + s


class RcsConfig:
    """enabled / writes_enabled / sms_fallback_enabled must be exactly True.

    agent_id: the launched RBM agent id (an identifier, not a secret).
    token_provider: callable returning an OAuth2 access token (scope rcsbusinessmessaging): see auth.py.
    webhook_secret_provider: callable returning the secret used to verify X-Goog-Signature (ASSUMPTION).
    client_token_provider: callable returning the clientToken used for the webhook verification handshake.
    signature_mode: "body" (HMAC over the raw request body) or "data" (HMAC over message.data). Unverified:
      confirm against the RBM webhook docs before going live.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    allowed_numbers: the only numbers that may be stored, read, checked, drafted to. Empty = nobody (fail closed).
      Opt-outs from other numbers are still honoured (a bare opt-out record, no content).
    allowed_url_hosts: hosts (https only) that may appear in media or link suggestions. Empty = no URLs at all.
    """

    def __init__(self, enabled=False, writes_enabled=False, sms_fallback_enabled=False, agent_id=None,
                 token_provider=None, webhook_secret_provider=None, client_token_provider=None,
                 signature_mode="body", approver=None, allowed_numbers=(), allowed_url_hosts=(),
                 db_path=":memory:", max_text_chars=3072, max_card_title_chars=200, max_card_desc_chars=2000,
                 max_suggestions=11, max_card_suggestions=4, max_suggestion_chars=25, max_postback_chars=256,
                 max_stored_chars=4096, max_webhook_bytes=262144, max_messages_stored=50000, retention_days=90,
                 optin_max_age_days=365, capability_cache_seconds=3600, send_per_minute=5,
                 send_per_recipient_per_day=5, send_per_day=50, capability_per_minute=10, tester_per_day=5,
                 webhook_per_minute=600, optout_keywords=DEFAULT_OPTOUT, optin_keywords=DEFAULT_OPTIN,
                 webhook_path="/rcs/webhook", timeout=30, max_retries=3, base_delay=0.5,
                 max_response_bytes=1024 * 1024, max_results=50, max_total_chars=30000, max_drafts=100,
                 draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.sms_fallback_enabled = sms_fallback_enabled is True
        if agent_id is not None and not (isinstance(agent_id, str) and _AGENT.match(agent_id)):
            raise ValueError("invalid agent_id")
        self.agent_id = agent_id
        self.token_provider = token_provider
        self.webhook_secret_provider = webhook_secret_provider
        self.client_token_provider = client_token_provider
        if signature_mode not in ("body", "data"):
            raise ValueError("signature_mode must be 'body' or 'data'")
        self.signature_mode = signature_mode
        self.approver = approver
        self.allowed_numbers = frozenset(normalize_number(n) for n in (allowed_numbers or ()))
        hosts = []
        for h in allowed_url_hosts or ():
            h = str(h).strip().lower()
            if not _HOST.match(h):
                raise ValueError("invalid host in allowed_url_hosts (plain DNS names only)")
            hosts.append(h)
        self.allowed_url_hosts = frozenset(hosts)
        self.db_path = db_path
        self.max_text_chars = max(1, min(int(max_text_chars), 3072))
        self.max_card_title_chars = max(1, min(int(max_card_title_chars), 200))
        self.max_card_desc_chars = max(1, min(int(max_card_desc_chars), 2000))
        self.max_suggestions = max(0, min(int(max_suggestions), 11))
        self.max_card_suggestions = max(0, min(int(max_card_suggestions), 4))
        self.max_suggestion_chars = max(1, min(int(max_suggestion_chars), 25))
        self.max_postback_chars = max(1, min(int(max_postback_chars), 2048))
        self.max_stored_chars = max(100, min(int(max_stored_chars), 20000))
        self.max_webhook_bytes = max(1024, min(int(max_webhook_bytes), 4 * 1024 * 1024))
        self.max_messages_stored = max(100, int(max_messages_stored))
        self.retention_days = max(0, int(retention_days))
        self.optin_max_age_seconds = max(0, int(optin_max_age_days)) * 86400
        self.capability_cache_seconds = max(0, int(capability_cache_seconds))
        self.send_per_minute = max(1, int(send_per_minute))
        self.send_per_recipient_per_day = max(1, int(send_per_recipient_per_day))
        self.send_per_day = max(1, int(send_per_day))
        self.capability_per_minute = max(1, int(capability_per_minute))
        self.tester_per_day = max(1, int(tester_per_day))
        self.webhook_per_minute = max(1, int(webhook_per_minute))
        self.optout_keywords = frozenset(str(k).strip().lower() for k in optout_keywords or ())
        self.optin_keywords = frozenset(str(k).strip().lower() for k in optin_keywords or ())
        if self.optout_keywords & self.optin_keywords:
            raise ValueError("a keyword cannot be both opt-out and opt-in")
        if not isinstance(webhook_path, str) or not _PATH.match(webhook_path):
            raise ValueError("invalid webhook_path")
        self.webhook_path = webhook_path
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_results = max(1, min(int(max_results), 100))
        self.max_total_chars = max(1000, int(max_total_chars))
        self.max_drafts = max(1, int(max_drafts))
        self.draft_ttl_seconds = draft_ttl_seconds

    def number_allowed(self, number):
        return number in self.allowed_numbers

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_RCS_ENABLED=1, _WRITES=1, _SMS_FALLBACK=1, _AGENT_ID. Secrets are read lazily by env_provider()
        from TARA_RCS_TOKEN / _WEBHOOK_SECRET / _CLIENT_TOKEN (never copied here)."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_RCS_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_RCS_WRITES") == "1")
        kw.setdefault("sms_fallback_enabled", env.get("TARA_RCS_SMS_FALLBACK") == "1")
        if env.get("TARA_RCS_AGENT_ID"):
            kw.setdefault("agent_id", env["TARA_RCS_AGENT_ID"])
        kw.setdefault("token_provider", env_provider(environ, "TARA_RCS_TOKEN"))
        kw.setdefault("webhook_secret_provider", env_provider(environ, "TARA_RCS_WEBHOOK_SECRET"))
        kw.setdefault("client_token_provider", env_provider(environ, "TARA_RCS_CLIENT_TOKEN"))
        return cls(**kw)

    def __repr__(self):
        return "RcsConfig(enabled=%r, writes_enabled=%r, sms_fallback=%r, secrets=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.sms_fallback_enabled)


def env_provider(environ=None, name="TARA_RCS_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider


def file_provider(path):
    """Read a secret from a local file only its owner can access (chmod 600). Refuses symlinks, non-regular
    files, files readable by group/other, files owned by someone else and files over 4 KB."""
    def provider():
        try:
            st = os.lstat(path)
        except OSError:
            raise AuthRequired("secret file not readable") from None
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
            raise AuthRequired("secret file must be a regular file")
        if st.st_mode & 0o077:
            raise AuthRequired("secret file permissions too open (chmod 600)")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise AuthRequired("secret file is not owned by the current user")
        if st.st_size > 4096:
            raise AuthRequired("secret file too large")
        try:
            with open(path, "r", encoding="utf-8") as f:
                return f.read().strip()
        except (OSError, UnicodeDecodeError):
            raise AuthRequired("secret file not readable") from None
    return provider
