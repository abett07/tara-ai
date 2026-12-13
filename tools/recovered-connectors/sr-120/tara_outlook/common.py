"""Small shared helpers: id/argument validation, address lists, text checks, paging loop, link-host collection."""
import re
import unicodedata

from .content import clean_text, one_line, truncate
from .errors import InvalidResponse, RecipientNotAllowed
from .query import valid_address

ID_RE = re.compile(r"^[A-Za-z0-9_\-=.]{1,512}$")
WELL_KNOWN_FOLDERS = ("inbox", "drafts", "sentitems", "archive", "deleteditems", "junkemail", "outbox")
PAGE_MAX, LIMIT_MAX, PAGES_MAX = 50, 200, 5


def check_id(v, what):
    if not isinstance(v, str) or not ID_RE.match(v) or set(v) <= {"."}:
        raise ValueError("invalid %s" % what)
    return v


def check_folder(v, what="folder"):
    if isinstance(v, str) and v.lower() in WELL_KNOWN_FOLDERS:
        return v.lower()
    return check_id(v, what)


def as_int(v, lo, hi, default, what):
    if v is None:
        return default
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ValueError("%s must be an integer %d..%d" % (what, lo, hi))
    return v


def s(v, n=300):
    return one_line(v, n)


def bad_chars(text, allow_newlines=True):
    """True when text holds control, format (bidi/zero-width/tag), private-use or unassigned characters. Used on text
    the model wants to SEND, so the approver sees exactly what recipients will see."""
    for ch in text:
        if ch in ("\n", "\r", "\t") and allow_newlines:
            continue
        if unicodedata.category(ch) in ("Cc", "Cf", "Co", "Cn", "Cs", "Zl", "Zp"):
            return True
    return False


def check_body(text, cfg, what="body"):
    if not isinstance(text, str) or not text.strip():
        raise ValueError("%s must be a non-empty string" % what)
    if len(text) > cfg.max_body_chars:
        raise ValueError("%s exceeds %d characters" % (what, cfg.max_body_chars))
    if bad_chars(text):
        raise ValueError("%s contains control or invisible characters" % what)
    return text.replace("\r\n", "\n").replace("\r", "\n")


def check_optional_text(text, cfg, what, limit=None):
    if text is None:
        return None
    if limit is not None and isinstance(text, str) and len(text) > limit:
        raise ValueError("%s exceeds %d characters" % (what, limit))
    return check_body(text, cfg, what)


def check_subject(text, what="subject"):
    if not isinstance(text, str) or not text.strip() or len(text) > 255:
        raise ValueError("%s must be 1-255 characters" % what)
    if bad_chars(text, allow_newlines=False):
        raise ValueError("%s must be a single line without control or invisible characters" % what)
    return text.strip()


def addr_list(values, what, cfg, required=False):
    """List of plain SMTP addresses -> validated, lower-cased, de-duplicated list."""
    if values is None:
        values = []
    if isinstance(values, str) or not isinstance(values, (list, tuple)):
        raise ValueError("%s must be a list of e-mail addresses" % what)
    out = []
    for v in values:
        a = valid_address(v)
        if a not in out:
            out.append(a)
    if required and not out:
        raise ValueError("%s needs at least one address" % what)
    if len(out) > cfg.max_recipients:
        raise ValueError("%s has more than %d addresses" % (what, cfg.max_recipients))
    return out


def check_recipients_allowed(cfg, addresses):
    """Allow-list check for anything that transmits to other people. Never echoes the address."""
    bad = [a for a in addresses if not cfg.recipient_ok(a)]
    if bad:
        raise RecipientNotAllowed("%d recipient(s) are not on the recipient allow-list" % len(bad))


def to_recipients(addresses):
    return [{"emailAddress": {"address": a}} for a in addresses]


def wrap_page_args(limit, max_pages, default_limit=20):
    limit = as_int(limit, 1, LIMIT_MAX, default_limit, "limit")
    return limit, as_int(max_pages, 1, PAGES_MAX, 3, "max_pages"), {"$top": str(min(limit, PAGE_MAX))}


def collect(http, path, params, limit, max_pages, page_token, norm, prefer=None, loose=False):
    """Follow @odata.nextLink until limit items or max_pages. limit is SOFT: whole pages are returned.
    Returns (items, next_link, delta_link). Links must match the original endpoint (and ids unless loose)."""
    expect = http.expected(path, loose=loose)
    if page_token is not None and not isinstance(page_token, str):
        raise ValueError("page_token must be a string")
    data = http.get_next(page_token, expect, prefer) if page_token else http.get(path, params, prefer)
    items, pages = [], 0
    while True:
        pages += 1
        vals = data.get("value", [])
        if not isinstance(vals, list):
            raise InvalidResponse("Graph returned an unexpected list")
        for v in vals:
            if isinstance(v, dict):
                n = norm(v)
                if n is not None:
                    items.append(n)
        nxt = data.get("@odata.nextLink")
        nxt = nxt if isinstance(nxt, str) and nxt else None
        dl = data.get("@odata.deltaLink")
        dl = dl if isinstance(dl, str) and dl else None
        if nxt is None or len(items) >= limit or pages >= max_pages:
            return items, nxt, dl
        data = http.get_next(nxt, expect, prefer)


def people(rs, n=20):
    out = []
    for r in (rs or [])[:n]:
        ea = r.get("emailAddress") if isinstance(r, dict) else None
        if isinstance(ea, dict):
            out.append({"name": s(ea.get("name"), 120), "address": s(ea.get("address"), 254)})
    return out


def person(r):
    ps = people([r] if isinstance(r, dict) else [], 1)
    return ps[0] if ps else None


__all__ = ["check_id", "check_folder", "as_int", "s", "bad_chars", "check_body", "check_optional_text", "check_subject",
           "addr_list", "check_recipients_allowed", "to_recipients", "wrap_page_args", "collect", "people", "person",
           "clean_text", "truncate", "ID_RE", "PAGE_MAX", "LIMIT_MAX", "PAGES_MAX"]
