"""Secret redaction for log lines, error messages and text that would be spoken."""
import re

REDACTED = "[REDACTED]"
_PATTERNS = [
    re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]{8,}"),
    re.compile(r"\b(?:sk|pk|rk)-[A-Za-z0-9_\-]{16,}"),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
    re.compile(r"\bxox[a-z]-[A-Za-z0-9\-]{8,}"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
    re.compile(r"\bappr_[A-Za-z0-9_\-]{8,}"),
    re.compile(r"(?i)\b(token|api[_-]?key|secret|password)\s*[=:]\s*\S+"),
]


def redact(text, secrets=()):
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    for p in _PATTERNS:
        text = p.sub(REDACTED, text)
    return text
