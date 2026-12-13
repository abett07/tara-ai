"""Redaction of secrets, e-mail, URL queries and CARD DATA (card numbers that pass Luhn, CVV-style values)."""
import logging
import re
from urllib.parse import urlsplit

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization|cookie|set-cookie)[\"']?\s*[:=]\s*[\"']?)[^\r\n\"']+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|api_key|apikey|secret|token|key|sig|session)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), 0),
]
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")
_URL = re.compile(r"https?://[^\s\"'<>]+")
_DIGITS = re.compile(r"(?<!\d)\d(?:[ -]?\d){12,18}(?!\d)")
_CVV = re.compile(r"(?i)\b(cvv2?|cvc2?|cid|security[ _-]?code|card[ _-]?verification)\b[\"']?\s*[:=#]?\s*[\"']?\d{3,4}\b")
_EXP = re.compile(r"(?i)\b(exp(?:iry|iration)?[ _-]?(?:date)?)\b[\"']?\s*[:=]\s*[\"']?\d{1,2}\s*[/-]\s*\d{2,4}")


def luhn_ok(digits):
    s = [int(c) for c in digits if c.isdigit()]
    if not 13 <= len(s) <= 19:
        return False
    total = 0
    for i, d in enumerate(reversed(s)):
        if i % 2:
            d *= 2
            if d > 9:
                d -= 9
        total += d
    return total % 10 == 0


def contains_card_data(text):
    """True if text holds a Luhn-valid 13-19 digit number (spaces/dashes allowed), a CVV-style value or card expiry."""
    if not isinstance(text, str):
        return False
    if any(luhn_ok(m.group(0)) for m in _DIGITS.finditer(text)):
        return True
    return bool(_CVV.search(text) or _EXP.search(text))


def redact(text, secrets=()):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _DIGITS.sub(lambda m: "[CARD]" if luhn_ok(m.group(0)) else m.group(0), text)
    text = _CVV.sub("[CARD]", text)
    text = _EXP.sub("[CARD]", text)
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


def install_log_redaction(name="tara_checkout"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
