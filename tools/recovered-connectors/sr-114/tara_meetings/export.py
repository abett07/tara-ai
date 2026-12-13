"""Markdown rendering and local file export. Everything from a transcript is escaped, secrets always redacted,
PII optionally redacted."""
import os
import time

from .errors import PathNotAllowed
from .redact import redact, redact_pii
from .text import md_escape, sanitize

BANNER = "Machine-generated from an untrusted transcript. Verify before relying on it."


def _t(text, pii, n=600):
    s = sanitize(redact(text), n)
    return md_escape(redact_pii(s) if pii else s)


def _when(ts):
    return time.strftime("%Y-%m-%d %H:%M UTC", time.gmtime(ts))


def _mmss(sec):
    return "" if sec is None else "[%02d:%02d] " % (int(sec) // 60, int(sec) % 60)


def render_markdown(meeting, turns=None, redact_pii_flag=True, max_chars=200000):
    """meeting: store dict. turns: optional list of turn dicts to include as a transcript section."""
    p, notes = redact_pii_flag, meeting.get("notes") or {}
    out = ["# " + _t(meeting["title"], p, 120), "", "> " + BANNER, "",
           "- Meeting: %s" % meeting["id"], "- Source: %s" % _t(meeting["source"], False, 40),
           "- Created: %s" % _when(meeting["created"]), "- Auto-delete after: %s" % _when(meeting["retention_until"]),
           "- Consent given by: %s" % _t(meeting["consent"].get("by", ""), p, 80), ""]
    if notes.get("warnings"):
        out += ["Warnings: " + ", ".join(_t(w, False, 80) for w in notes["warnings"]), ""]
    out += ["## Summary", "", _t(notes.get("summary") or "(no summary yet)", p, 3000), ""]
    out += ["## Decisions", ""] + (["- " + _t(d["text"], p) for d in notes.get("decisions", [])] or ["- (none found)"]) + [""]
    acts = []
    for a in notes.get("action_items", []):
        extra = [x for x in (("owner: " + _t(a["owner"], p, 60)) if a.get("owner") else "",
                             ("due: " + _t(a["due"], p, 60)) if a.get("due") else "") if x]
        acts.append("- [ ] " + _t(a["text"], p) + (" (%s)" % ", ".join(extra) if extra else ""))
    out += ["## Action items", ""] + (acts or ["- (none found)"]) + [""]
    people = [_t(x, p, 40) for x in notes.get("participants", [])]
    if people:
        out += ["## Participants", "", ", ".join(people), ""]
    if turns:
        out += ["## Transcript", ""]
        for t in turns:
            who = ("**%s** " % _t(t["speaker"], p, 40)) if t.get("speaker") else ""
            out.append("%s%s%s" % (who, _mmss(t.get("start")), _t(t["text"], p, 4000)))
            out.append("")
    text = "\n".join(out).rstrip() + "\n"
    return text if len(text) <= max_chars else text[:max_chars].rstrip() + "\n\n(truncated)\n"


def write_export(text, path, export_dirs, overwrite=False):
    """Write only inside export_dirs, 0600, never through symlinks, no overwrite unless asked."""
    if not isinstance(path, str) or not path or "\x00" in path or not path.endswith(".md"):
        raise PathNotAllowed("export path must be a .md file inside an export directory")
    real_dirs = [os.path.realpath(d) for d in export_dirs]
    parent = os.path.realpath(os.path.dirname(os.path.abspath(path)))
    target = os.path.join(parent, os.path.basename(path))
    if not any(parent == d or parent.startswith(d + os.sep) for d in real_dirs):
        raise PathNotAllowed("path is outside the allowed export directories")
    if os.path.islink(target):
        raise PathNotAllowed("refusing to write through a symlink")
    flags = os.O_WRONLY | os.O_CREAT | os.O_NOFOLLOW | (os.O_TRUNC if overwrite else os.O_EXCL)
    try:
        fd = os.open(target, flags, 0o600)
    except FileExistsError:
        raise PathNotAllowed("file exists; pass overwrite=True to replace it")
    with os.fdopen(fd, "w", encoding="utf-8") as f:
        f.write(text)
    return {"path": target, "bytes": len(text.encode("utf-8"))}
