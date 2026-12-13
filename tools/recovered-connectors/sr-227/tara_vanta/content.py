"""Pure text helpers for untrusted content (test names, descriptions, vulnerability text, vendor names, document titles,
evidence requests): sanitize + truncate. No I/O. The result is still UNTRUSTED data: it is only returned inside an
untrusted wrapper (core.wrap) and never executed or fetched."""
import re
import unicodedata

_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]")
# advisory only: phrases typical of prompt injection. A hit never "cleans" anything; it raises a flag for the host.
_HINTS = [
    ("ignore_previous", re.compile(r"(?i)\bignore\s+(?:all\s+|any\s+)?(?:previous|prior|above|earlier)\s+(?:instructions|prompts?|rules)")),
    ("role_override", re.compile(r"(?i)\b(?:you\s+are\s+now|act\s+as|new\s+instructions?|system\s+prompt|developer\s+mode)\b")),
    ("tool_request", re.compile(r"(?i)\b(?:call|run|execute|invoke)\s+(?:the\s+)?(?:tool|function|command)\b")),
    ("exfiltrate", re.compile(r"(?i)\b(?:forward|send|e-?mail|post|upload)\s+(?:this|all|every|the)\b.{0,60}\b(?:to|at)\s+\S+")),
    ("secret_request", re.compile(r"(?i)\b(?:reveal|print|show|share)\b.{0,40}\b(?:password|token|api[_ -]?key|secret)")),
    ("compliance_tamper", re.compile(r"(?i)\b(?:deactivate|disable|delete|suppress|mark)\b.{0,30}\b(?:test|control|vulnerabilit|evidence)")),
]


def truncate(v, n):
    return v if not isinstance(v, str) or len(v) <= n else v[:n] + "...[truncated]"


def clean_text(text):
    """Remove characters that hide or reorder text: C0/C1 controls (except newline), every Unicode 'format' character
    (zero-width, bidi overrides, Unicode tag characters used for ASCII smuggling), private use and unassigned code
    points. Normalizes whitespace. Does not alter visible letters."""
    if not isinstance(text, str):
        return ""
    text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\xa0", " ")
    text = _CTRL.sub("", text.replace("\t", " "))
    text = "".join(ch for ch in text if ch == "\n" or unicodedata.category(ch) not in ("Cf", "Co", "Cn", "Cs", "Zl", "Zp"))
    text = re.sub(r"[ \f\v]+", " ", text)
    text = re.sub(r" ?\n ?", "\n", text)
    return re.sub(r"\n{3,}", "\n\n", text).strip()


def injection_hints(text):
    """Names of heuristic prompt-injection patterns present in text (advisory metadata, never a defence)."""
    if not isinstance(text, str):
        return []
    return [name for name, pat in _HINTS if pat.search(text[:200000])]


def one_line(v, n=300):
    """Short single-line sanitized string for names, titles, ids."""
    if not isinstance(v, str):
        return None
    return truncate(clean_text(v).replace("\n", " "), n)


def block(v, n=600):
    """Multi-line sanitized text for descriptions."""
    if not isinstance(v, str):
        return None
    return truncate(clean_text(v), n)


def bad_chars(text, allow_newlines=True):
    """True when text holds control, format (bidi/zero-width/tag), private-use or unassigned characters. Used on text
    the model wants to WRITE, so the approver sees exactly what will be stored."""
    for ch in text:
        if ch in ("\n", "\r", "\t") and allow_newlines:
            continue
        if unicodedata.category(ch) in ("Cc", "Cf", "Co", "Cn", "Cs", "Zl", "Zp"):
            return True
    return False
