"""Secret, key, e-mail and URL-query redaction for log lines and exception messages (best effort)."""
import logging
import re
from urllib.parse import urlsplit

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization|cookie|set-cookie|x-amz-security-token)[\"']?\s*[:=]\s*[\"']?)[^\r\n\"']+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|secret_key|secret|password|passphrase|api_key|apikey|"
                r"token|key|sig|signature|session)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9._~+/=\-]+"), 0),
    (re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b"), 0),
]
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_URL = re.compile(r"https?://[^\s\"'<>]+")


def redact(text, secrets=()):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _URL.sub(lambda m: log_url(m.group(0)), text)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    return _EMAIL.sub("[EMAIL]", text)


def log_url(url):
    """scheme://host/path only: no userinfo, query or fragment ever reaches a log line or error message."""
    try:
        u = urlsplit(url)
        return "%s://%s%s" % (u.scheme, u.hostname or "", u.path[:120])
    except ValueError:
        return "[url]"


class RedactingFilter(logging.Filter):
    def filter(self, record):
        try:
            record.msg = redact(record.getMessage())
            record.args = ()
        except Exception:
            record.msg, record.args = "[unformattable log record]", ()
        return True


def install_log_redaction(name="tara_cloud"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
