"""Configuration. Everything is off by default.
  enabled         - any use at all: polling the mailbox (read-only), local drafts, the local SQLite store
  writes_enabled  - approved sends over SMTP (the only write that leaves the machine)
Credentials come only from an env var pair or a chmod-600 file (or a callable you supply). TLS is mandatory: IMAP over
implicit TLS, SMTP over implicit TLS (ssl) or STARTTLS; certificates and host names are always verified."""
import os
import re
import ssl
import stat

from .addresses import valid_address, valid_host
from .errors import AuthRequired, ConfigError, TlsRequired


def env_credential_provider(environ=None, user_var="TARA_AGENTMAIL_USER", pass_var="TARA_AGENTMAIL_PASSWORD"):
    """Re-reads the environment on every call. -> callable() returning (user, secret)."""
    def get():
        env = os.environ if environ is None else environ
        user, secret = (env.get(user_var) or "").strip(), env.get(pass_var) or ""
        if not user or not secret.strip():
            raise AuthRequired("no credentials in the configured environment variables")
        return user, secret
    return get


def file_credential_provider(path):
    """Reads a local file with two lines: user=... and password=... On POSIX it must not be group/other accessible."""
    def get():
        try:
            st = os.stat(path)
            if os.name == "posix" and st.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
                raise AuthRequired("credential file permissions too open (use chmod 600)")
            with open(path, "r", encoding="utf-8") as fh:
                data = fh.read(8192)
        except OSError:
            raise AuthRequired("credential file not readable") from None
        kv = {}
        for line in data.splitlines():
            if "=" in line and not line.lstrip().startswith("#"):
                k, v = line.split("=", 1)
                kv[k.strip().lower()] = v.strip("\r\n")
        user, secret = kv.get("user", "").strip(), kv.get("password", "")
        if not user or not secret.strip():
            raise AuthRequired("credential file needs user= and password= lines")
        return user, secret
    return get


def _split(v):
    return [x for x in (v or "").replace(",", " ").split() if x]


def _allow(entries):
    """Always a frozenset of lower-case addresses and '@domain' entries. EMPTY means nobody (the default)."""
    out = set()
    for e in entries or ():
        e = str(e).strip().lower()
        if e.startswith("@"):
            valid_host(e[1:])
            out.add(e)
        else:
            out.add(valid_address(e))
    return frozenset(out)


def check_tls_context(ctx):
    if not isinstance(ctx, ssl.SSLContext) or ctx.verify_mode != ssl.CERT_REQUIRED or ctx.check_hostname is not True:
        raise TlsRequired("a TLS context with certificate and host name verification is required")
    return ctx


def _port(v, name):
    try:
        p = int(v)
    except (TypeError, ValueError):
        raise ConfigError("%s port must be an integer" % name) from None
    if not 1 <= p <= 65535:
        raise ConfigError("%s port out of range" % name)
    return p


class AgentMailConfig:
    """enabled / writes_enabled must be exactly True. address = the dedicated agent mailbox (NOT the user's own).
    allowed_recipients: who may ever receive mail from the agent (exact addresses or '@domain'); empty = nobody.
    trusted_senders: only used to label inbound mail known_sender (labels, never grants authority).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate)."""

    def __init__(self, enabled=False, writes_enabled=False, address=None, imap_host=None, imap_port=993,
                 smtp_host=None, smtp_port=None, smtp_security="ssl", credential_provider=None, approver=None,
                 allowed_recipients=(), trusted_senders=(), folder="INBOX", db_path=None, download_dir=None,
                 tls_context=None, timeout=30, max_retries=2, base_delay=0.5, max_message_bytes=5 * 1024 * 1024,
                 max_attachment_bytes=5 * 1024 * 1024, download_dir_max_bytes=50 * 1024 * 1024,
                 download_dir_max_files=200, max_body_chars=20000, max_recipients=5, max_polled=25,
                 initial_backfill=25, min_poll_interval=30.0, send_per_hour=5, send_per_day=20,
                 send_per_recipient_per_day=3, retention_days=30, max_store_rows=50000, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.address = valid_address(address) if address else None
        self.imap_host = valid_host(imap_host) if imap_host else None
        self.smtp_host = valid_host(smtp_host) if smtp_host else None
        self.imap_port = _port(imap_port, "IMAP")
        if smtp_security not in ("ssl", "starttls"):
            raise TlsRequired("smtp_security must be 'ssl' or 'starttls' (plain SMTP is refused)")
        self.smtp_security = smtp_security
        self.smtp_port = _port(smtp_port if smtp_port is not None else (465 if smtp_security == "ssl" else 587), "SMTP")
        self.credential_provider = credential_provider
        self.approver = approver
        self.tls_context = check_tls_context(tls_context) if tls_context is not None else None
        self.allowed_recipients = _allow(allowed_recipients)
        self.trusted_senders = _allow(trusted_senders)
        if not isinstance(folder, str) or not re.match(r"^[A-Za-z0-9._/-]{1,100}$", folder):
            raise ConfigError("bad folder name (letters, digits, . _ / - only)")
        self.folder = folder
        self.db_path = db_path
        self.download_dir = download_dir
        self.timeout, self.max_retries, self.base_delay = timeout, max(0, min(int(max_retries), 5)), base_delay
        self.max_message_bytes = max(1024, min(int(max_message_bytes), 25 * 1024 * 1024))
        self.max_attachment_bytes = max(1, min(int(max_attachment_bytes), 25 * 1024 * 1024))
        self.download_dir_max_bytes = max(1, min(int(download_dir_max_bytes), 500 * 1024 * 1024))
        self.download_dir_max_files = max(1, min(int(download_dir_max_files), 5000))
        self.max_body_chars = max(1, min(int(max_body_chars), 50000))
        self.max_recipients = max(1, min(int(max_recipients), 20))
        self.max_polled = max(1, min(int(max_polled), 100))
        self.initial_backfill = max(0, min(int(initial_backfill), 100))
        self.min_poll_interval = max(0.0, float(min_poll_interval))
        self.send_per_hour = max(0, int(send_per_hour))
        self.send_per_day = max(0, int(send_per_day))
        self.send_per_recipient_per_day = max(0, int(send_per_recipient_per_day))
        self.retention_days = max(1, min(int(retention_days), 3650))
        self.max_store_rows = max(100, min(int(max_store_rows), 1000000))
        self.draft_ttl_seconds = draft_ttl_seconds

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_AGENTMAIL_ENABLED=1, _WRITES=1, _ADDRESS, _IMAP_HOST, _IMAP_PORT, _SMTP_HOST, _SMTP_PORT,
        _SMTP_SECURITY, _ALLOWED_RECIPIENTS, _TRUSTED_SENDERS, _DB, _DOWNLOAD_DIR, _CREDENTIALS_FILE.
        Credentials: a chmod-600 file when _CREDENTIALS_FILE is set, else TARA_AGENTMAIL_USER/_PASSWORD."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_AGENTMAIL_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_AGENTMAIL_WRITES") == "1")
        for var, key in (("ADDRESS", "address"), ("IMAP_HOST", "imap_host"), ("IMAP_PORT", "imap_port"),
                         ("SMTP_HOST", "smtp_host"), ("SMTP_PORT", "smtp_port"), ("SMTP_SECURITY", "smtp_security"),
                         ("DB", "db_path"), ("DOWNLOAD_DIR", "download_dir")):
            if env.get("TARA_AGENTMAIL_" + var):
                kw.setdefault(key, env["TARA_AGENTMAIL_" + var])
        if env.get("TARA_AGENTMAIL_ALLOWED_RECIPIENTS"):
            kw.setdefault("allowed_recipients", _split(env["TARA_AGENTMAIL_ALLOWED_RECIPIENTS"]))
        if env.get("TARA_AGENTMAIL_TRUSTED_SENDERS"):
            kw.setdefault("trusted_senders", _split(env["TARA_AGENTMAIL_TRUSTED_SENDERS"]))
        if "credential_provider" not in kw:
            f = env.get("TARA_AGENTMAIL_CREDENTIALS_FILE")
            kw["credential_provider"] = file_credential_provider(f) if f else env_credential_provider(env)
        return cls(**kw)

    def context(self):
        return self.tls_context or ssl.create_default_context()

    def recipient_ok(self, address):
        a = address.lower()
        return a in self.allowed_recipients or ("@" + a.rsplit("@", 1)[-1]) in self.allowed_recipients

    def sender_known(self, address):
        if not address:
            return False
        a = address.lower()
        return a in self.trusted_senders or ("@" + a.rsplit("@", 1)[-1]) in self.trusted_senders

    def __repr__(self):
        return "AgentMailConfig(enabled=%r, writes=%r, imap_port=%d, smtp=%s:%d, allowed=%d, credentials=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.imap_port, self.smtp_security, self.smtp_port,
            len(self.allowed_recipients))
