"""Secret redaction for log lines and exception messages."""
import re

REDACTED = "[REDACTED]"
_PATTERNS = [
    re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+"),
    re.compile(r"ya29\.[A-Za-z0-9._\-]+"),
    re.compile(r"AIza[0-9A-Za-z_\-]{20,}"),
    re.compile(r"appr_[A-Za-z0-9_\-]{8,}"),
    re.compile(r"(?i)((?:access|refresh|id)_token|api_key|key|client_secret)=[^&\s\"']+"),
    re.compile(r"(?i)(\"(?:access|refresh|id)_token\"\s*:\s*)\"[^\"]*\""),
]


def redact(text, secrets=()):
    """Remove known secrets and token-looking patterns from *text*."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _PATTERNS[0].sub("Bearer " + REDACTED, text)
    text = _PATTERNS[1].sub(REDACTED, text)
    text = _PATTERNS[2].sub(REDACTED, text)
    text = _PATTERNS[3].sub(REDACTED, text)
    text = _PATTERNS[4].sub(lambda m: m.group(1) + "=" + REDACTED, text)
    text = _PATTERNS[5].sub(lambda m: m.group(1) + '"' + REDACTED + '"', text)
    return text
