"""Provider-neutral task model. All text fields are cleaned (control chars removed, capped)."""
import datetime
import re

from .sanitize import clean_block, clean_line

_DATE = re.compile(r"^[0-9]{4}-[0-9]{2}-[0-9]{2}$")
STATUSES = ("open", "in_progress", "done", "canceled", "unknown")


def parse_date(value):
    """'YYYY-MM-DD' (or an ISO timestamp starting with one) -> 'YYYY-MM-DD' or None."""
    if not isinstance(value, str) or len(value) < 10:
        return None
    try:
        return datetime.date.fromisoformat(value[:10]).isoformat()
    except ValueError:
        return None


def strict_date(value):
    """Validate user input for a due date: exactly YYYY-MM-DD."""
    if not isinstance(value, str) or not _DATE.match(value):
        raise ValueError("due must be a date like 2026-12-31")
    try:
        return datetime.date.fromisoformat(value).isoformat()
    except ValueError:
        raise ValueError("due must be a date like 2026-12-31") from None


def person(pid, name):
    if not pid and not name:
        return None
    return {"id": clean_line(pid, 80), "name": clean_line(name, 120)}


def make_task(provider, tid, title, status, status_name=None, notes=None, assignee=None, due=None,
              labels=(), projects=(), url=None, created=None, updated=None, ref=None, scope=(), max_text=4000):
    """Build the neutral task dict. 'ref' is a human reference (e.g. ENG-12)."""
    if status not in STATUSES:
        status = "unknown"
    return {
        "provider": provider, "id": clean_line(tid, 80), "ref": clean_line(ref, 40),
        "title": clean_line(title, 500) or "(untitled)", "status": status,
        "status_name": clean_line(status_name, 80), "notes": clean_block(notes, max_text),
        "assignee": assignee, "due": parse_date(due),
        "labels": [x for x in (clean_line(l, 60) for l in labels or ()) if x][:30],
        "projects": [p for p in projects or () if p][:10],
        "url": url if isinstance(url, str) and url.startswith("https://") and len(url) < 500 else None,
        "created": clean_line(created, 40), "updated": clean_line(updated, 40),
        "scope": [str(s).lower() for s in scope or () if s][:10],   # ids used for read/write allow-lists
    }


def make_comment(cid, author, body, created, max_text=4000):
    return {"id": clean_line(cid, 80), "author": clean_line(author, 120), "created": clean_line(created, 40),
            "body": clean_block(body, max_text) or ""}


def is_open(task):
    return task.get("status") not in ("done", "canceled")
