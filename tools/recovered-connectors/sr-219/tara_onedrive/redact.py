"""Secret, link and e-mail redaction for log lines and exception messages (best effort)."""
import logging
import re

REDACTED = "[REDACTED]"
EMAIL_MASK = "[EMAIL]"
LINK_MASK = "[LINK]"
_PATTERNS = [
    (re.compile(r"(?i)((?:authorization|x-api-key)[\"']?\s*[:=]\s*[\"']?)(?:Bearer\s+)?[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)((?:access_token|refresh_token|id_token|client_secret|api_key|token|skiptoken|deltatoken|"
                r"tempauth|sig|password)[\"']?\s*[:=]\s*[\"']?)[^\s\"',&}]+"), 1),
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), 0),
    (re.compile(r"\beyJ[A-Za-z0-9_\-]{5,}\.[A-Za-z0-9_\-]{5,}\.?[A-Za-z0-9_\-]*"), 0),   # JWT-shaped access tokens
    (re.compile(r"\bappr_[A-Za-z0-9_\-]+"), 0),                                          # local approval tokens
]
# pre-authenticated download URLs and sharing links are bearer secrets: anyone holding the URL has access
_LINKS = re.compile(r"(?i)https?://[^\s\"'<>]*(?:1drv\.ms|1drv\.com|sharepoint\.com|sharepoint\.us|"
                    r"microsoftpersonalcontent\.com|onedrive\.live\.com|files\.1drv)[^\s\"'<>]*")
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9\-]+(?:\.[A-Za-z0-9\-]+)*\.[A-Za-z]{2,}")


def redact(text, secrets=(), emails=True):
    """Remove known secrets, token-looking patterns, OneDrive/SharePoint URLs and (by default) e-mail addresses."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _LINKS.sub(LINK_MASK, text)
    for pat, keep in _PATTERNS:
        text = pat.sub((lambda m: m.group(1) + REDACTED) if keep else REDACTED, text)
    if emails:
        text = _EMAIL.sub(EMAIL_MASK, text)
    return text


class RedactingFilter(logging.Filter):
    """Attach to a logger or handler so formatted messages are redacted before they are emitted."""

    def filter(self, record):
        try:
            record.msg = redact(record.getMessage())
            record.args = ()
        except Exception:
            record.msg, record.args = "[unformattable log record]", ()
        return True


def install_log_redaction(name="tara_onedrive"):
    lg = logging.getLogger(name)
    if not any(isinstance(f, RedactingFilter) for f in lg.filters):
        lg.addFilter(RedactingFilter())
    return lg
