"""Configuration. Everything is off by default; sending needs a second, separate switch, a number allow-list
and an approved template allow-list; media download needs a third switch and a directory."""
import os
import re
import stat

from .errors import AuthRequired

DEFAULT_OPTOUT = ("stop", "stop all", "unsubscribe", "cancel", "end", "quit", "opt out", "optout")
DEFAULT_OPTIN = ("start", "unstop", "subscribe", "opt in", "optin")
DEFAULT_MEDIA_TYPES = ("image/jpeg", "image/png", "audio/ogg", "application/pdf")
_NUM = re.compile(r"^\d{8,15}$")
_ID = re.compile(r"^\d{5,30}$")
_VER = re.compile(r"^v\d{1,2}\.\d{1,2}$")
_TPL = re.compile(r"^[a-z0-9_]{1,512}$")
_MIME = re.compile(r"^[a-z0-9.+\-]+/[a-z0-9.+\-]+$")


def normalize_number(value):
    """'+1 (555) 123-4567' -> '15551234567' (WhatsApp ids are E.164 digits without '+'). Raises ValueError."""
    if not isinstance(value, str):
        raise ValueError("phone number must be a string")
    digits = re.sub(r"[\s().\-]", "", value)
    if digits.startswith("+"):
        digits = digits[1:]
    if not _NUM.match(digits):
        raise ValueError("invalid phone number (need 8-15 digits, country code first)")
    return digits


class WhatsAppConfig:
    """enabled / writes_enabled / media_download_enabled must be exactly True.

    phone_number_id: the WhatsApp Business *phone number id* (a Graph node id, NOT the phone number).
    waba_id: WhatsApp Business Account id (only needed to list templates).
    token_provider / app_secret_provider / verify_token_provider: callables returning strings (env or
      chmod-600 file; never stored in config dumps). The token is a system-user (permanent) token.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    allowed_numbers: the only numbers that may be stored, read, drafted to. Empty = nobody (fail closed).
      Opt-outs from other numbers are still honoured (a bare opt-out record, no content).
    allowed_templates: names of approved templates that may be drafted. Empty = none.
    """

    def __init__(self, enabled=False, writes_enabled=False, media_download_enabled=False, phone_number_id=None,
                 waba_id=None, api_version="v21.0", token_provider=None, app_secret_provider=None,
                 verify_token_provider=None, approver=None, allowed_numbers=(), allowed_templates=(),
                 window_hours=24, db_path=":memory:", media_dir=None, allowed_media_types=DEFAULT_MEDIA_TYPES,
                 max_media_bytes=5 * 1024 * 1024, max_text_chars=4096, max_stored_chars=4096,
                 max_webhook_bytes=262144, max_messages_stored=50000, retention_days=90,
                 send_per_minute=10, send_per_recipient_per_day=5, send_per_day=100, webhook_per_minute=600,
                 optout_keywords=DEFAULT_OPTOUT, optin_keywords=DEFAULT_OPTIN, webhook_path="/webhook",
                 timeout=30, max_retries=3, base_delay=0.5, max_response_bytes=2 * 1024 * 1024,
                 max_results=50, max_total_chars=30000, max_drafts=100, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.media_download_enabled = media_download_enabled is True
        if phone_number_id is not None and not (isinstance(phone_number_id, str) and _ID.match(phone_number_id)):
            raise ValueError("phone_number_id must be digits (the Graph id, not the phone number)")
        if waba_id is not None and not (isinstance(waba_id, str) and _ID.match(waba_id)):
            raise ValueError("waba_id must be digits")
        if not isinstance(api_version, str) or not _VER.match(api_version):
            raise ValueError("api_version must look like v21.0")
        self.phone_number_id, self.waba_id, self.api_version = phone_number_id, waba_id, api_version
        self.token_provider = token_provider
        self.app_secret_provider = app_secret_provider
        self.verify_token_provider = verify_token_provider
        self.approver = approver
        self.allowed_numbers = frozenset(normalize_number(n) for n in (allowed_numbers or ()))
        tpls = []
        for t in allowed_templates or ():
            if not isinstance(t, str) or not _TPL.match(t):
                raise ValueError("invalid template name (lowercase letters, digits, underscore)")
            tpls.append(t)
        self.allowed_templates = frozenset(tpls)
        if not isinstance(window_hours, (int, float)) or isinstance(window_hours, bool) or not 0 < window_hours <= 24:
            raise ValueError("window_hours must be in (0, 24]")
        self.window_seconds = int(window_hours * 3600)
        self.db_path = db_path
        self.media_dir = media_dir
        types = tuple(allowed_media_types or ())
        if any(not isinstance(m, str) or not _MIME.match(m) for m in types):
            raise ValueError("invalid media type")
        self.allowed_media_types = frozenset(types)
        self.max_media_bytes = max(1024, min(int(max_media_bytes), 64 * 1024 * 1024))
        self.max_text_chars = max(1, min(int(max_text_chars), 4096))
        self.max_stored_chars = max(100, min(int(max_stored_chars), 20000))
        self.max_webhook_bytes = max(1024, min(int(max_webhook_bytes), 4 * 1024 * 1024))
        self.max_messages_stored = max(100, int(max_messages_stored))
        self.retention_days = max(0, int(retention_days))
        self.send_per_minute = max(1, int(send_per_minute))
        self.send_per_recipient_per_day = max(1, int(send_per_recipient_per_day))
        self.send_per_day = max(1, int(send_per_day))
        self.webhook_per_minute = max(1, int(webhook_per_minute))
        self.optout_keywords = frozenset(str(k).strip().lower() for k in optout_keywords or ())
        self.optin_keywords = frozenset(str(k).strip().lower() for k in optin_keywords or ())
        if self.optout_keywords & self.optin_keywords:
            raise ValueError("a keyword cannot be both opt-out and opt-in")
        if not isinstance(webhook_path, str) or not re.match(r"^/[A-Za-z0-9_\-/]{0,100}$", webhook_path):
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
        """TARA_WHATSAPP_ENABLED=1, _WRITES=1, _MEDIA=1, _PHONE_NUMBER_ID, _WABA_ID. Secrets are read lazily
        by env_provider() from TARA_WHATSAPP_TOKEN / _APP_SECRET / _VERIFY_TOKEN (never copied here)."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_WHATSAPP_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_WHATSAPP_WRITES") == "1")
        kw.setdefault("media_download_enabled", env.get("TARA_WHATSAPP_MEDIA") == "1")
        for key, name in (("phone_number_id", "TARA_WHATSAPP_PHONE_NUMBER_ID"), ("waba_id", "TARA_WHATSAPP_WABA_ID")):
            if env.get(name):
                kw.setdefault(key, env[name])
        kw.setdefault("token_provider", env_provider(environ, "TARA_WHATSAPP_TOKEN"))
        kw.setdefault("app_secret_provider", env_provider(environ, "TARA_WHATSAPP_APP_SECRET"))
        kw.setdefault("verify_token_provider", env_provider(environ, "TARA_WHATSAPP_VERIFY_TOKEN"))
        return cls(**kw)

    def __repr__(self):
        return "WhatsAppConfig(enabled=%r, writes_enabled=%r, media=%r, secrets=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.media_download_enabled)


def env_provider(environ=None, name="TARA_WHATSAPP_TOKEN"):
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
