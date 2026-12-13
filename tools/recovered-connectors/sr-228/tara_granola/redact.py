"""Secret redaction (always) and PII redaction (for drafts and hand-offs)."""
import re

REDACTED = "[REDACTED]"
_PATTERNS = [
    re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]{8,}"),
    re.compile(r"\b(?:sk|pk|rk)-[A-Za-z0-9_\-]{16,}"),
    re.compile(r"\bgh[pousr]_[A-Za-z0-9]{20,}"),
    re.compile(r"\bxox[a-z]-[A-Za-z0-9\-]{8,}"),
    re.compile(r"\bAKIA[0-9A-Z]{16}\b"),
    re.compile(r"\bappr_[A-Za-z0-9_\-]{8,}"),
    re.compile(r"\beyJ[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}\.[A-Za-z0-9_\-]{8,}"),
    re.compile(r"(?i)\b(token|api[_-]?key|secret|password|passcode)\s*[=:]\s*\S+"),
]
_SSN = re.compile(r"\b\d{3}-\d{2}-\d{4}\b")
_EMAIL = re.compile(r"[A-Za-z0-9._%+\-]+@[A-Za-z0-9.\-]+\.[A-Za-z]{2,}")
_CARD = re.compile(r"(?<![\d\-])\d{4}(?:[ \-]?\d{4}){2}[ \-]?\d{1,7}\b")
_PHONE = re.compile(r"(?<!\w)(?:\+?\d{1,3}[ .\-]?)?(?:\(\d{3}\)|\d{3})[ .\-]?\d{3}[ .\-]?\d{4}(?!\w)")


def redact(text, secrets=()):
    """Remove token-like strings (and any explicitly listed secret values)."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    for p in _PATTERNS:
        text = p.sub(REDACTED, text)
    return text


def redact_pii(text):
    """Replace e-mail addresses, phone numbers, SSN-like and card-like numbers."""
    text = "" if text is None else str(text)
    text = _SSN.sub("[SSN]", text)
    text = _EMAIL.sub("[EMAIL]", text)
    text = _CARD.sub("[CARD]", text)
    return _PHONE.sub("[PHONE]", text)
