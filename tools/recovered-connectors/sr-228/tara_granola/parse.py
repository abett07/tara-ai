"""Parsers for user-made Granola exports: Markdown (.md/.markdown/.txt) and JSON (.json).
The layout is an ASSUMPTION (the real export formats are unverified); parsing is tolerant and never executes anything."""
import json
import re

from .errors import ParseError

_H1 = re.compile(r"^#\s+(.+?)\s*$")
_H2 = re.compile(r"^#{2,4}\s+(.+?)\s*$")
_KV = re.compile(r"^([A-Za-z_][A-Za-z0-9_ \-]{0,30}):\s*(.*)$")
_BULLET = re.compile(r"^\s*(?:[-*+]|\d+[.)])\s+(?:\[[ xX]\]\s*)?(.*)$")
_TURN = re.compile(r"^(?:\[(\d{1,2}:\d{2}(?::\d{2})?)\]\s*)?([^:\n]{1,40}?):(?:\*\*)?\s+(.+)$")
_PAREN = re.compile(r"\s*\(([^()]*)\)\s*$")
_KEYS = {"title": "title", "date": "date", "created": "created_at", "created_at": "created_at", "id": "id",
         "attendees": "attendees", "participants": "attendees", "people": "attendees"}


def _split_names(s):
    return [x.strip() for x in re.split(r"[,;]", s) if x.strip()]


def _action(line):
    """'text (owner: X, due: Y)' -> dict."""
    m = _BULLET.match(line)
    body = (m.group(1) if m else line).strip()
    out = {"text": body}
    pm = _PAREN.search(body)
    if pm and re.search(r"(?i)\b(owner|due|assignee)\s*:", pm.group(1)):
        for k, v in re.findall(r"(?i)\b(owner|assignee|due)\s*:\s*([^,;]+)", pm.group(1)):
            out["due" if k.lower() == "due" else "owner"] = v.strip()
        out["text"] = body[:pm.start()].strip()
    return out


def parse_markdown(text):
    lines = text.replace("\r\n", "\n").replace("\r", "\n").split("\n")
    raw, i = {}, 0
    if lines and lines[0].strip() == "---":          # simple front matter: key: value lines only
        for j in range(1, min(len(lines), 60)):
            if lines[j].strip() == "---":
                i = j + 1
                break
            m = _KV.match(lines[j])
            if m and m.group(1).strip().lower() in _KEYS:
                k = _KEYS[m.group(1).strip().lower()]
                v = m.group(2).strip().strip("\"'")
                raw[k] = _split_names(v.strip("[]")) if k == "attendees" else v
        else:
            i = 0
    section, notes, acts, turns, att, seen_h1 = "notes", [], [], [], [], False
    for ln in lines[i:]:
        m1, m2 = _H1.match(ln), _H2.match(ln)
        if m1 and not seen_h1:
            seen_h1 = True
            raw.setdefault("title", m1.group(1))
            continue
        if m2:
            h = m2.group(1).lower()
            section = ("actions" if "action" in h or "todo" in h or "next step" in h else
                       "transcript" if "transcript" in h else
                       "attendees" if "attendee" in h or "participant" in h else "notes")
            if section == "notes":
                notes.append(ln)
            continue
        if section == "actions":
            if ln.strip():
                acts.append(_action(ln))
        elif section == "attendees":
            b = _BULLET.match(ln)
            if ln.strip():
                att.extend(_split_names(b.group(1) if b else ln))
        elif section == "transcript":
            s = ln.strip().replace("**", "")
            if not s:
                continue
            m = _TURN.match(s)
            if m:
                turns.append({"start": m.group(1), "speaker": m.group(2).strip(), "text": m.group(3).strip()})
            elif turns:
                turns[-1]["text"] += " " + s
            else:
                turns.append({"text": s})
        else:
            notes.append(ln)
    raw["notes"] = "\n".join(notes).strip()
    if acts:
        raw["action_items"] = acts
    if turns:
        raw["transcript"] = turns
    if att and "attendees" not in raw:
        raw["attendees"] = att
    if not raw.get("notes") and not turns and not acts and "title" not in raw:
        raise ParseError("no recognisable meeting content")
    return raw


def parse_export_bytes(name, data, max_depth_items=500):
    """-> list of raw meeting dicts. name decides the format by extension."""
    low = name.lower()
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        raise ParseError("export is not valid UTF-8 text")
    if low.endswith(".json"):
        try:
            obj = json.loads(text)
        except (ValueError, RecursionError):
            raise ParseError("export is not valid JSON")
        if isinstance(obj, dict) and isinstance(obj.get("meetings"), list):
            obj = obj["meetings"]
        if isinstance(obj, dict):
            obj = [obj]
        if not isinstance(obj, list) or not obj or not all(isinstance(x, dict) for x in obj):
            raise ParseError("JSON export must be a meeting object, a list of them, or {'meetings': [...]}")
        return obj[:max_depth_items]
    if low.endswith((".md", ".markdown", ".txt")):
        return [parse_markdown(text)]
    raise ParseError("unsupported export type (use .md, .markdown, .txt or .json)")
