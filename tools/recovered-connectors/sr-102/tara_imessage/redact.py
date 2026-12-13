"""Secret, phone-number and e-mail redaction for log lines and exception messages (best effort)."""
import logging
import re

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization)[\"']?\s*[:=]\s*[\"']?)(?:Bearer\s+)?[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|api_key|relay_token|token)"
                r"[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), 0),
    (re.compile(r"\bappr_[A-Za-z0-9_\-]+"), 0),               # local approval tokens
]
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_PHONE = re.compile(r"\+\d[\d \-]{7,18}\d|\b\d{9,15}\b")


def mask_handle(handle):
    """'+15551234567' -> '***4567'; 'a.b@example.com' -> '***@example.com' (for logs and info output)."""
    s = "" if handle is None else str(handle)
    if "@" in s:
        return "***@" + s.rsplit("@", 1)[1][:60]
    d = "".join(c for c in s if c.isdigit())
    return ("***" + d[-4:]) if len(d) >= 6 else "***"


def redact(text, secrets=(), phones=True, emails=True):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    if emails:
        text = _EMAIL.sub("[EMAIL]", text)
    if phones:
        text = _PHONE.sub("[PHONE]", text)
    return text


class RedactingFilter(logging.Filter):
    def filter(self, record):
        try:
            record.msg = redact(record.getMessage())
            record.args = ()
        except Exception:
            record.msg, record.args = "[unformattable log record]", ()
        return True


def install_log_redaction(name="tara_imessage"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
