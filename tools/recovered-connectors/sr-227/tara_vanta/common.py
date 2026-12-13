"""Small shared helpers: id/argument validation, date parsing, cursor paging loop."""
import datetime
import re

from .content import block, bad_chars, clean_text, one_line, truncate
from .errors import InvalidResponse

ID_RE = re.compile(r"^[A-Za-z0-9_\-.]{1,128}$")
CURSOR_RE = re.compile(r"^[A-Za-z0-9_\-=+/.]{1,1024}$")
PAGE_MAX, LIMIT_MAX, PAGES_MAX = 100, 500, 5
UTC = datetime.timezone.utc


def check_id(v, what):
    if not isinstance(v, str) or not ID_RE.match(v) or set(v) <= {"."}:
        raise ValueError("invalid %s" % what)
    return v


def check_cursor(v):
    if v is None:
        return None
    if not isinstance(v, str) or not CURSOR_RE.match(v):
        raise ValueError("invalid page_token")
    return v


def check_enum(v, allowed, what):
    if v is None:
        return None
    if not isinstance(v, str) or v.lower() not in allowed:
        raise ValueError("%s must be one of: %s" % (what, ", ".join(sorted(allowed))))
    return v.lower()


def as_int(v, lo, hi, default, what):
    if v is None:
        return default
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ValueError("%s must be an integer %d..%d" % (what, lo, hi))
    return v


def s(v, n=300):
    return one_line(v, n)


def pick(d, *keys):
    """First non-None value among keys (field names are ASSUMED, so several spellings are tried)."""
    for k in keys:
        if isinstance(d, dict) and d.get(k) is not None:
            return d[k]
    return None


def num(v):
    return v if isinstance(v, int) and not isinstance(v, bool) else None


def pct(a, b):
    return round(100.0 * a / b, 1) if a is not None and b else None


def parse_dt(v):
    """ISO date or datetime string -> aware UTC datetime, else None. Fractions are dropped; naive means UTC."""
    if not isinstance(v, str) or not v.strip():
        return None
    t = re.sub(r"\.\d+", "", v.strip())
    try:
        if re.match(r"^\d{4}-\d{2}-\d{2}$", t):
            return datetime.datetime.strptime(t, "%Y-%m-%d").replace(tzinfo=UTC)
        d = datetime.datetime.fromisoformat(t[:-1] + "+00:00" if t.endswith("Z") else t)
    except ValueError:
        return None
    return d.replace(tzinfo=UTC) if d.tzinfo is None else d.astimezone(UTC)


def date_out(v):
    """Keep a date field only when it parses; return it in a short normalized form."""
    d = parse_dt(v)
    return d.strftime("%Y-%m-%dT%H:%M:%SZ") if d else None


def extract_page(data):
    """ASSUMED list shape: {"results": {"data": [...], "pageInfo": {"endCursor", "hasNextPage"}}}. A bare
    {"data": [...]} or {"results": [...]} is accepted too. Returns (items, end_cursor, has_next)."""
    r = data.get("results", data) if isinstance(data, dict) else None
    pi = None
    if isinstance(r, dict):
        pi = r.get("pageInfo") if isinstance(r.get("pageInfo"), dict) else (
            data.get("pageInfo") if isinstance(data.get("pageInfo"), dict) else None)
        r = r.get("data")
    elif isinstance(data, dict) and isinstance(data.get("pageInfo"), dict):
        pi = data["pageInfo"]
    if not isinstance(r, list):
        raise InvalidResponse("Vanta returned an unexpected list")
    end = pi.get("endCursor") if pi else None
    has = bool(pi and pi.get("hasNextPage") is True)
    return r, (end if isinstance(end, str) and CURSOR_RE.match(end) else None), has


def unwrap_one(data):
    """Single-object responses: {"results": {...}} is unwrapped when the object has no id of its own."""
    if isinstance(data, dict) and isinstance(data.get("results"), dict) and "id" not in data:
        return data["results"]
    return data


def page_args(limit, max_pages, default_limit=25):
    return as_int(limit, 1, LIMIT_MAX, default_limit, "limit"), as_int(max_pages, 1, PAGES_MAX, 3, "max_pages")


def collect(http, path, params, limit, max_pages, cursor, norm):
    """Follow the cursor until limit items or max_pages. limit is SOFT: whole pages are returned.
    Returns (items, next_cursor_or_None, pages_read)."""
    cur = check_cursor(cursor)
    base = dict(params or {})
    base.setdefault("pageSize", str(min(limit, PAGE_MAX)))
    items, pages = [], 0
    while True:
        p = dict(base)
        if cur:
            p["pageCursor"] = cur
        vals, end, has = extract_page(http.get(path, p))
        pages += 1
        for v in vals:
            if isinstance(v, dict):
                n = norm(v)
                if n is not None:
                    items.append(n)
        if not has or not end:
            return items, None, pages
        cur = end
        if len(items) >= limit or pages >= max_pages:
            return items, end, pages


__all__ = ["check_id", "check_cursor", "check_enum", "as_int", "s", "pick", "num", "pct", "parse_dt", "date_out",
           "extract_page", "unwrap_one", "page_args", "collect", "bad_chars", "block", "clean_text", "truncate",
           "ID_RE", "PAGE_MAX", "LIMIT_MAX", "PAGES_MAX", "UTC"]
