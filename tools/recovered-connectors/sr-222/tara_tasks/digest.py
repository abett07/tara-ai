"""'My tasks due today' digest. Pure functions: the caller supplies today's date and the tasks."""
import datetime

from .model import is_open
from .sanitize import clean_line


def local_today(clock, utc_offset_minutes=None):
    """Today's date (YYYY-MM-DD) from an injectable clock; machine local time when no offset is configured."""
    if utc_offset_minutes is None:
        return datetime.datetime.fromtimestamp(clock()).date().isoformat()
    tz = datetime.timezone(datetime.timedelta(minutes=int(utc_offset_minutes)))
    return datetime.datetime.fromtimestamp(clock(), tz=tz).date().isoformat()


def _key(t):
    return (t.get("due") or "9999-12-31", t.get("provider") or "", (t.get("title") or "").lower())


def _line(t):
    who = t.get("ref") or t.get("id") or ""
    return "- [%s] %s%s (due %s)%s" % (t.get("provider"), (who + " ") if who else "", clean_line(t.get("title"), 120),
                                       t.get("due"), " " + t["url"] if t.get("url") else "")


def build_digest(tasks, today, include_overdue=True, errors=(), truncated=False):
    """Open tasks due today (and optionally overdue). Tasks without a due date are ignored."""
    open_tasks = [t for t in tasks if is_open(t) and t.get("due")]
    due_today = sorted((t for t in open_tasks if t["due"] == today), key=_key)
    overdue = sorted((t for t in open_tasks if t["due"] < today), key=_key) if include_overdue else []
    lines = ["Tasks for %s: %d due today, %d overdue" % (today, len(due_today), len(overdue))]
    if due_today:
        lines += ["Due today:"] + [_line(t) for t in due_today]
    if overdue:
        lines += ["Overdue:"] + [_line(t) for t in overdue]
    for e in errors:
        lines.append("(%s unavailable: %s)" % (e.get("provider"), e.get("error")))
    if truncated:
        lines.append("(list may be incomplete: item cap reached)")
    return {"date": today, "due_today": due_today, "overdue": overdue,
            "counts": {"due_today": len(due_today), "overdue": len(overdue)},
            "errors": list(errors), "truncated": bool(truncated), "text": "\n".join(lines)}
