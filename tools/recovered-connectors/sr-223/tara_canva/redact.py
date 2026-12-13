"""Secret and e-mail redaction for log lines and exception messages (best effort)."""
import logging
import re

REDACTED = "[REDACTED]"
EMAIL_MASK = "[EMAIL]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization)[\"']?\s*[:=]\s*[\"']?)(?:(?:Bearer|Basic)\s+)?[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|client_secret|code_verifier|api_key|token)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)([?&](?:code|state|code_challenge)=)[^\s&\"']+"), 1),
    (re.compile(r"(?i)\b(?:bearer|basic)\s+[A-Za-z0-9._~+/=\-]+"), 0),
    (re.compile(r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{4,}\.[A-Za-z0-9_\-]*"), 0),   # JWT-shaped tokens
    (re.compile(r"\bappr_[A-Za-z0-9_\-]+"), 0),              # local approval tokens
    (re.compile(r"(?i)(https://[A-Za-z0-9.\-]+\.canva\.com/[^\s\"']*[?&](?:X-Amz-Signature|Signature|token)=)[^\s&\"']+"), 1),
]
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")


def redact(text, secrets=(), emails=True):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    if emails:
        text = _EMAIL.sub(EMAIL_MASK, text)
    return text


class RedactingFilter(logging.Filter):
    def filter(self, record):
        try:
            record.msg = redact(record.getMessage())
            record.args = ()
        except Exception:
            record.msg, record.args = "[unformattable log record]", ()
        return True


def install_log_redaction(name="tara_canva"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
