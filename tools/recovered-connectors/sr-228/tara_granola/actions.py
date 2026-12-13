"""Deterministic action-item extraction (no model). Explicit items win; heuristics add more, labelled as such."""
import re

from .redact import redact
from .text import sanitize

_SENT = re.compile(r"(?<=[.!?])\s+|\n+")
_PREFIX = re.compile(r"^(?:action items?|todo|to-do|follow[- ]?up|next steps?)\s*[:\-]\s*(.+)$", re.I)
_CHECK = re.compile(r"^\s*[-*+]\s*\[ \]\s*(.+)$")
_FIRST = re.compile(r"\b(?:i|we)\s*(?:will|'ll|am going to|'m going to|can take|shall)\b", re.I)
_NEED = re.compile(r"\b(?:needs? to|has to|have to|must)\b", re.I)
_ASK = re.compile(r"^(?:please|can you|could you|would you)\b", re.I)
_NAME = re.compile(r"^([A-Z][a-z]+)\s+(?:will|is going to|needs to|has to)\b")
_NOT_NAME = {"We", "They", "It", "This", "That", "There", "The", "He", "She", "You", "Everyone", "Someone", "What", "Who"}
_DUE = re.compile(r"\b(?:by|before|until|due)\s+((?:next |this )?(?:monday|tuesday|wednesday|thursday|friday|saturday|sunday)|"
                  r"tomorrow|today|end of (?:the )?(?:day|week|month|quarter)|eod|eow|\d{4}-\d{2}-\d{2})", re.I)


def _clean(s, n=300):
    return sanitize(redact(s), n)


def _norm(s):
    return re.sub(r"[^a-z0-9 ]", "", s.lower()).strip()


def _item(text, owner, source):
    m = _DUE.search(text)
    return {"text": _clean(text), "owner": _clean(owner or "", 60), "due": m.group(1).lower() if m else "", "source": source}


def extract_action_items(meeting, max_items=50):
    """meeting: normalised dict. Returns a list of {"text","owner","due","source"} (explicit | heuristic)."""
    out, seen = [], set()

    def add(it):
        k = _norm(it["text"])
        if it["text"] and k and k not in seen and len(out) < max_items:
            seen.add(k)
            out.append(it)

    for a in meeting.get("action_items", []):
        add(dict(a, source="explicit"))
    for ln in (meeting.get("notes") or "").split("\n"):
        m = _CHECK.match(ln)
        if m:
            add(_item(m.group(1), "", "explicit"))
    units = [(None, s) for s in _SENT.split(meeting.get("notes") or "")]
    units += [(t.get("speaker"), s) for t in meeting.get("turns", []) for s in _SENT.split(t["text"])]
    for who, s in units:
        s = s.strip().lstrip("-*+ ").strip()
        if len(s) < 8 or len(s) > 400:
            continue
        m = _PREFIX.match(s)
        if m:
            add(_item(m.group(1), "", "heuristic"))
            continue
        if _FIRST.search(s):
            add(_item(s, who if who and who not in ("Them",) else "", "heuristic"))
            continue
        nm = _NAME.match(s)
        if nm and nm.group(1) not in _NOT_NAME:
            add(_item(s, nm.group(1), "heuristic"))
        elif _NEED.search(s) or _ASK.match(s):
            add(_item(s, "", "heuristic"))
    return out
