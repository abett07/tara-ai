"""Safe builders for Graph $search and $filter values, and address validation. Callers never pass raw query text.

$filter: only whitelisted properties; strings become OData literals (single quote doubled); times must parse.
$search: KQL. Free text can neither close the quoted expression nor introduce operators: only word characters,
'.', '@' and '-' survive, AND/OR/NOT are lowercased, leading '-'/'+' are stripped, ':' is dropped.
Graph rules honoured (from the list-messages page): properties in $orderby must also be in $filter, first and in
the same order, so receivedDateTime ordering always comes with a receivedDateTime filter. $search is never
combined with $filter or $orderby (conservative; the exact Graph rule is not verified here)."""
import re
from datetime import datetime

_CTRL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
_WORD = re.compile(r"[\w.@\-]+", re.UNICODE)
_LABEL = r"[A-Za-z0-9](?:[A-Za-z0-9\-]{0,61}[A-Za-z0-9])?"
_ADDR = re.compile(r"^[A-Za-z0-9._%+'\-]{1,64}@(?:" + _LABEL + r"\.)+[A-Za-z]{2,24}$")
_ISO_UTC = re.compile(r"^(\d{4}-\d{2}-\d{2})(?:T(\d{2}:\d{2}:\d{2})Z)?$")
IMPORTANCE = ("low", "normal", "high")
EPOCH_FLOOR = "1900-01-01T00:00:00Z"
MAX_SEARCH_CHARS, MAX_WORDS, MAX_WORD = 200, 12, 64
_OPS = {"and", "or", "not", "near", "onear"}


def odata_str(value, max_len=255):
    """OData string literal: single quotes doubled; control characters refused."""
    if not isinstance(value, str) or not value or len(value) > max_len or _CTRL.search(value):
        raise ValueError("invalid text value (non-empty, no control characters, max %d chars)" % max_len)
    return "'" + value.replace("'", "''") + "'"


def valid_address(value):
    """Return the lower-cased SMTP address or raise ValueError. No display names, no angle brackets, no CR/LF."""
    if not isinstance(value, str):
        raise ValueError("address must be a string")
    v = value.strip(" ")
    if len(v) > 254 or not _ADDR.match(v) or ".." in v:
        raise ValueError("invalid e-mail address")
    return v.lower()


def utc_time(value, what="time"):
    """'2026-12-01' or '2026-12-01T10:00:00Z' -> 'YYYY-MM-DDTHH:MM:SSZ' (validated)."""
    m = _ISO_UTC.match(value) if isinstance(value, str) else None
    if not m:
        raise ValueError("%s must be YYYY-MM-DD or YYYY-MM-DDTHH:MM:SSZ (UTC)" % what)
    out = "%sT%sZ" % (m.group(1), m.group(2) or "00:00:00")
    try:
        datetime.strptime(out, "%Y-%m-%dT%H:%M:%SZ")
    except ValueError:
        raise ValueError("%s is not a real date" % what) from None
    return out


def build_filter(received_after=None, received_before=None, is_read=None, has_attachments=None, importance=None,
                 from_address=None, subject_contains=None, conversation_id=None, newest_first=True):
    """-> (filter or None, orderby or None). Time clauses come first so receivedDateTime ordering is accepted."""
    times = []
    if received_after is not None:
        times.append("receivedDateTime ge " + utc_time(received_after, "received_after"))
    if received_before is not None:
        times.append("receivedDateTime lt " + utc_time(received_before, "received_before"))
    rest = []
    for name, val in (("isRead", is_read), ("hasAttachments", has_attachments)):
        if val is not None:
            if not isinstance(val, bool):
                raise ValueError("%s must be true or false" % name)
            rest.append("%s eq %s" % (name, "true" if val else "false"))
    if importance is not None:
        if importance not in IMPORTANCE:
            raise ValueError("importance must be low, normal or high")
        rest.append("importance eq '%s'" % importance)
    if from_address is not None:
        rest.append("from/emailAddress/address eq " + odata_str(valid_address(from_address)))
    if subject_contains is not None:
        rest.append("contains(subject," + odata_str(subject_contains, 100) + ")")
    if conversation_id is not None:
        rest.append("conversationId eq " + odata_str(conversation_id, 512))
    orderby = None
    if newest_first and conversation_id is None:
        if not times:
            times.append("receivedDateTime ge " + EPOCH_FLOOR)
        orderby = "receivedDateTime desc"
    clauses = times + rest
    return (" and ".join(clauses) if clauses else None), orderby


def _words(text, limit=MAX_WORDS):
    out = []
    for w in _WORD.findall(text.replace(":", " ")):
        w = w.strip("-.@")
        w = w.lstrip("-+")
        if not w:
            continue
        w = w[:MAX_WORD]
        out.append(w.lower() if w.lower() in _OPS else w)
        if len(out) >= limit:
            break
    return out


def build_search(text=None, from_address=None, to_address=None, subject_words=None, has_attachments=None):
    """-> the complete $search value, including its surrounding double quotes. At least one term is required."""
    terms = []
    if text is not None:
        if not isinstance(text, str):
            raise ValueError("text must be a string")
        terms += _words(text)
    if from_address is not None:
        terms.append("from:" + valid_address(from_address))
    if to_address is not None:
        terms.append("to:" + valid_address(to_address))
    if subject_words is not None:
        if not isinstance(subject_words, str):
            raise ValueError("subject_words must be a string")
        terms += ["subject:" + w for w in _words(subject_words, 6)]
    if has_attachments is not None:
        if not isinstance(has_attachments, bool):
            raise ValueError("has_attachments must be true or false")
        terms.append("hasattachment:" + ("true" if has_attachments else "false"))
    if not terms:
        raise ValueError("search needs at least one usable term")
    q = " ".join(terms)
    if len(q) > MAX_SEARCH_CHARS:
        raise ValueError("search is too long (max %d characters)" % MAX_SEARCH_CHARS)
    return '"' + q + '"'
