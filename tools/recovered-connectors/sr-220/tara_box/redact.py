"""Secret redaction for log lines and exception messages (tokens and Box capability URLs)."""
import re

REDACTED = "[REDACTED]"
_PATTERNS = [
    (re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"), "Bearer " + REDACTED),
    (re.compile(r"(?i)\b((?:access|refresh|id)_token|api_key|client_secret|password|code)=[^&\s\"']+"),
     r"\1=" + REDACTED),
    (re.compile(r"(?i)(\"(?:access|refresh|id)_token\"\s*:\s*)\"[^\"]*\""), r"\1\"" + REDACTED + "\""),
    (re.compile(r"(?i)(\"(?:password|client_secret)\"\s*:\s*)\"[^\"]*\""), r"\1\"" + REDACTED + "\""),
    # shared links and signed download URLs are capability URLs: whoever holds them has access
    (re.compile(r"(?i)https://[a-z0-9.\-]*box(?:cloud)?\.com/(?:s|d|shared)/[A-Za-z0-9_\-./]+"),
     "https://box.example/" + REDACTED),
    (re.compile(r"(?i)https://[a-z0-9.\-]*boxcloud\.com/[^\s\"']+"), "https://boxcloud.example/" + REDACTED),
]


def redact(text, secrets=()):
    """Remove known secrets and token-looking patterns from *text*."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    for pat, rep in _PATTERNS:
        text = pat.sub(rep, text)
    return text
