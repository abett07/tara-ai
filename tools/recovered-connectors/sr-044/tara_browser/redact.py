"""Secret, card-number, e-mail and URL-query redaction for log lines and exception messages."""
import logging
import re
from urllib.parse import urlsplit

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization|cookie|set-cookie)[\"']?\s*[:=]\s*[\"']?)[^\r\n\"']+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|api_key|apikey|token|key|sig|session|password|passwd|otp|cvv|cvc)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), 0),
    (re.compile(r"\bappr_[A-Za-z0-9_\-]+"), 0),
]
_CARD = re.compile(r"\b(?:\d[ -]?){13,19}\b")
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_URL = re.compile(r"(?:https?|wss?)://[^\s\"'<>]+")


def redact(text, secrets=()):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _URL.sub(lambda m: log_url(m.group(0)), text)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    text = _CARD.sub("[NUMBER]", text)
    return _EMAIL.sub("[EMAIL]", text)


def log_url(url):
    """scheme://host/path only: no userinfo, query or fragment ever reaches a log line or error message.
    (Browser websocket paths carry a session id, so ws URLs are cut to scheme://host:port.)"""
    try:
        u = urlsplit(url)
        host = u.hostname or ""
        port = ":%s" % u.port if u.port else ""
        if u.scheme in ("ws", "wss"):
            return "%s://%s%s" % (u.scheme, host, port)
        return "%s://%s%s%s" % (u.scheme, host, port, u.path[:120])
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


def install_log_redaction(name="tara_browser"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
