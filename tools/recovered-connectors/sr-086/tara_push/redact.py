"""Redaction. redact() is for logs and errors; redact_content() is for text that may leave the machine."""
import logging
import re
from urllib.parse import urlsplit

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization|cookie|set-cookie|x-gotify-key)[\"']?\s*[:=]\s*[\"']?)[^\r\n\"']+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|api_key|apikey|token|key|sig|session|topic)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), 0),
]
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_URL = re.compile(r"https?://[^\s\"'<>]+")
_NUMBER = re.compile(r"(?<![\w])\+?\d[\d\-\s().]{7,}\d(?![\w])")
_OTP = re.compile(r"(?i)\b(code|otp|pin|passcode|password|passwd)\b(\s*(?:is|:|=))?\s*(?=[A-Za-z0-9]*\d)[A-Za-z0-9]{4,10}\b")
_LONG_TOKEN = re.compile(r"\b[A-Za-z0-9_\-]{32,}\b")
_PREFIXED = re.compile(r"\b(?:sk-|ghp_|gho_|xox[abprs]-|AKIA|ya29\.|AIza)[A-Za-z0-9_\-\.]{8,}")


def redact(text, secrets=()):
    """Log-safe: known secrets, URL query/userinfo, auth headers, bearer tokens and e-mail addresses removed."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _URL.sub(lambda m: log_url(m.group(0)), text)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    return _EMAIL.sub("[EMAIL]", text)


def redact_content(text, secrets=()):
    """Stricter, for notification text that leaves the machine: also links, long numbers/phones, one-time codes and
    long token-looking strings. Best effort: a human must still look at the draft before approving it."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _URL.sub("[link]", text)
    text = _PREFIXED.sub(REDACTED, text)
    text = _OTP.sub(lambda m: m.group(1) + " " + REDACTED, text)
    text = _LONG_TOKEN.sub(REDACTED, text)
    text = _EMAIL.sub("[EMAIL]", text)
    return _NUMBER.sub("[NUMBER]", text)


def log_url(url):
    """scheme://host/path[:120] only: no userinfo, port, query or fragment."""
    try:
        u = urlsplit(url)
        return "%s://%s%s" % (u.scheme, u.hostname or "", u.path[:120])
    except ValueError:
        return "[url]"


def host_only(url):
    try:
        return urlsplit(url).hostname or "[host]"
    except ValueError:
        return "[host]"


class RedactingFilter(logging.Filter):
    def filter(self, record):
        try:
            record.msg = redact(record.getMessage())
            record.args = ()
        except Exception:
            record.msg, record.args = "[unformattable log record]", ()
        return True


def install_log_redaction(name="tara_push"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
