"""Normalise one raw meeting (from any adapter) into a clean, capped, redacted, sanitised dict:
{"ref","title","created","participants":[str],"notes":str,"turns":[{"speaker","text","start"}],
 "action_items":[{"text","owner","due","source"}],"source","warnings":[str]}
Field names are tolerant (several aliases) because the real Granola formats are unverified."""
import datetime
import hashlib
import re

from .redact import redact
from .text import injection_flags, sanitize

_CLOCK = re.compile(r"^(?:(\d{1,2}):)?(\d{1,2}):(\d{2})(?:\.\d+)?$")


def parse_ts(v):
    """Epoch seconds (float) from an epoch number (s or ms), ISO-8601 text or YYYY-MM-DD; else None."""
    if isinstance(v, bool):
        return None
    if isinstance(v, (int, float)):
        x = float(v)
        if x > 1e12:
            x /= 1000.0
        return x if 0 < x < 4e9 else None
    if not isinstance(v, str) or not v.strip():
        return None
    s = v.strip()
    if re.fullmatch(r"\d+(\.\d+)?", s):
        return parse_ts(float(s))
    if s.endswith("Z"):
        s = s[:-1] + "+00:00"
    s = re.sub(r"\.(\d+)", lambda m: "." + (m.group(1) + "000000")[:6], s)
    try:
        d = datetime.datetime.fromisoformat(s)
    except ValueError:
        return None
    if d.tzinfo is None:
        d = d.replace(tzinfo=datetime.timezone.utc)
    try:
        return d.timestamp()
    except (OverflowError, OSError, ValueError):
        return None


def parse_offset(v):
    """Seconds from 'mm:ss' / 'hh:mm:ss' / a number; absolute ISO times come back as epoch seconds."""
    if isinstance(v, bool) or v is None:
        return None
    if isinstance(v, (int, float)):
        return float(v) if v >= 0 else None
    if isinstance(v, str):
        m = _CLOCK.match(v.strip())
        if m:
            return int(m.group(1) or 0) * 3600 + int(m.group(2)) * 60 + int(m.group(3))
        return parse_ts(v)
    return None


def _first(d, keys):
    for k in keys:
        if k in d and d[k] not in (None, "", [], {}):
            return d[k]
    return None


def prose_text(node, depth=0, budget=None):
    """Plain text out of a ProseMirror-like JSON tree (UNVERIFIED guess of an editor format)."""
    budget = budget if budget is not None else [200000]
    if depth > 30 or budget[0] <= 0:
        return ""
    if isinstance(node, str):
        budget[0] -= len(node)
        return node
    if isinstance(node, list):
        return "\n".join(x for x in (prose_text(n, depth + 1, budget) for n in node) if x)
    if isinstance(node, dict):
        if isinstance(node.get("text"), str):
            budget[0] -= len(node["text"])
            return node["text"]
        kids = node.get("content")
        if kids is not None:
            sep = "" if node.get("type") in ("paragraph", "heading", "listItem", "bulletList") and all(
                isinstance(k, dict) and k.get("type") == "text" for k in (kids if isinstance(kids, list) else [])) else "\n"
            if isinstance(kids, list):
                return sep.join(x for x in (prose_text(k, depth + 1, budget) for k in kids) if x)
    return ""


def _person(p):
    if isinstance(p, str):
        return p
    if isinstance(p, dict):
        d = p.get("details") if isinstance(p.get("details"), dict) else {}
        nm = _first(p, ("name", "display_name", "full_name"))
        if nm is None and isinstance(d.get("person"), dict):
            nm = _first(d["person"], ("name",))
            nm = nm.get("fullName") if isinstance(nm, dict) else nm
        return nm or _first(p, ("email",)) or ""
    return ""


def _speaker(t):
    if isinstance(t.get("speaker"), dict):
        return _person(t["speaker"])
    sp = _first(t, ("speaker", "speaker_name", "name", "role"))
    if sp is None:
        src = t.get("source")
        sp = {"microphone": "Me", "mic": "Me", "system": "Them"}.get(str(src).lower(), "") if src else ""
    return sp if isinstance(sp, str) else ""


def make_id(source, ref):
    return "gm_" + hashlib.sha256((source + "\0" + ref).encode("utf-8", "replace")).hexdigest()[:12]


def _clean(s, n):
    return sanitize(redact(s), n)


def normalize_meeting(raw, source, ref, cfg):
    """raw: dict from an adapter. Never raises on odd field types; unusable fields are dropped with a warning."""
    warnings = []
    if not isinstance(raw, dict):
        raw = {}
    title = _first(raw, ("title", "name", "meeting_title"))
    notes_raw = _first(raw, ("notes_markdown", "notes_plain", "notes", "summary", "content"))
    if isinstance(notes_raw, (dict, list)):
        notes_raw = prose_text(notes_raw)
    notes = sanitize(redact(notes_raw if isinstance(notes_raw, str) else ""), cfg.max_text_chars, keep_newlines=True)
    parts = _first(raw, ("attendees", "participants", "people"))
    people = []
    for p in (parts if isinstance(parts, list) else []):
        n = _clean(_person(p), 80)
        if n and n not in people:
            people.append(n)
    people = people[:50]
    tr = _first(raw, ("transcript", "segments", "utterances"))
    turns = []
    if isinstance(tr, str):
        tr = [{"text": ln} for ln in tr.split("\n") if ln.strip()]
    for t in (tr if isinstance(tr, list) else []):
        if len(turns) >= cfg.max_turns:
            warnings.append("transcript-truncated")
            break
        if isinstance(t, str):
            t = {"text": t}
        if not isinstance(t, dict):
            continue
        txt = _clean(_first(t, ("text", "content", "utterance")) or "", 4000)
        if txt:
            turns.append({"speaker": _clean(_speaker(t), 40), "text": txt,
                          "start": parse_offset(_first(t, ("start", "start_time", "start_timestamp", "timestamp", "offset")))})
    starts = [t["start"] for t in turns if t["start"] is not None]
    if starts and min(starts) > 1e8:        # absolute timestamps -> offsets from the first segment
        base = min(starts)
        for t in turns:
            t["start"] = None if t["start"] is None else round(t["start"] - base, 3)
    acts = []
    for a in (_first(raw, ("action_items", "actionItems", "todos")) or []):
        if isinstance(a, str):
            a = {"text": a}
        if isinstance(a, dict):
            txt = _clean(_first(a, ("text", "title", "task", "description")) or "", 300)
            if txt:
                acts.append({"text": txt, "owner": _clean(_first(a, ("owner", "assignee")) or "", 60) if not isinstance(
                    _first(a, ("owner", "assignee")), (dict, list)) else _clean(_person(_first(a, ("owner", "assignee"))), 60),
                    "due": _clean(_first(a, ("due", "due_date", "deadline")) or "", 60), "source": "explicit"})
    flags = injection_flags("\n".join([str(title or ""), notes] + [t["text"] for t in turns]))
    warnings += ["injection:" + f for f in flags]
    return {"ref": _clean(ref, 160), "title": _clean(title or "(untitled)", 200) or "(untitled)",
            "created": parse_ts(_first(raw, ("created_at", "start", "start_time", "date", "created"))),
            "participants": people, "notes": notes, "turns": turns, "action_items": acts[:cfg.max_action_items],
            "source": source, "warnings": warnings}
