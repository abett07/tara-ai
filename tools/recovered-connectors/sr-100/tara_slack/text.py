"""Pure text helpers: invisible-char stripping, mrkdwn -> plain text, truncation, Slack timestamps."""
import re
import unicodedata
from datetime import datetime, timezone

_TOKEN_RE = re.compile(r"<([^<>\n]{1,2000})>")
_TS_RE = re.compile(r"^\d{1,10}(?:\.\d{1,6})?$")
STRICT_TS_RE = re.compile(r"^\d{10}\.\d{6}$")
_DROP = ("Cc", "Cf", "Cs", "Co", "Cn")


def strip_invisible(s):
    """Normalize newlines; drop control/format chars (zero-width, bidi overrides: hiding places for injections)."""
    s = str(s).replace("\r\n", "\n").replace("\r", "\n").replace("\u2028", "\n").replace("\u2029", "\n")
    return "".join(c for c in s if c in "\n\t" or unicodedata.category(c) not in _DROP)


def truncate(s, n):
    """Return (text, was_truncated)."""
    return (s, False) if len(s) <= n else (s[:n] + "...[truncated]", True)


def short(v, n=200):
    """Sanitized, length-capped string for metadata fields (None stays None)."""
    return None if v is None else truncate(strip_invisible(v), n)[0]


def _token(m, names):
    target, _, label = m.group(1).partition("|")
    if target.startswith("@"):
        uid = target[1:]
        return "@" + (names.get(uid) or label or uid)
    if target.startswith("#"):
        return "#" + (label or target[1:])
    if target.startswith("!"):
        cmd = target[1:]
        if cmd in ("here", "channel", "everyone"):
            return "@" + cmd
        return label or "@" + cmd.split("^", 1)[0]
    if target.startswith("mailto:"):
        target = target[7:]
    if label and label != target:
        return "%s (%s)" % (label, target)     # show the real URL: a label can lie
    return target


def mrkdwn_to_plain(text, names=None):
    """Slack mrkdwn entities -> readable text. Link labels always show the real target."""
    names = names or {}
    out = _TOKEN_RE.sub(lambda m: _token(m, names), text)
    return out.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")


def normalize_ts(value, what="timestamp"):
    """Slack ts string, epoch number or ISO-8601 string -> 'SSSSSSSSSS.uuuuuu'."""
    if isinstance(value, bool):
        raise ValueError("invalid " + what)
    if isinstance(value, (int, float)):
        if value < 0 or value > 9999999999:
            raise ValueError("invalid " + what)
        whole = int(value)
        return "%d.%06d" % (whole, int((value - whole) * 1000000))
    s = str(value).strip()
    if _TS_RE.match(s):
        whole, _, frac = s.partition(".")
        return whole + "." + (frac + "000000")[:6]
    try:
        dt = datetime.fromisoformat(s.replace("Z", "+00:00"))
        if dt.tzinfo is None:
            dt = dt.replace(tzinfo=timezone.utc)
        return "%d.%06d" % (int(dt.timestamp()), dt.microsecond)
    except (ValueError, OverflowError, OSError):
        raise ValueError("invalid " + what) from None


def strict_ts(value, what="ts"):
    if not isinstance(value, str) or not STRICT_TS_RE.match(value):
        raise ValueError("invalid %s (expected a Slack ts like 1700000000.000100)" % what)
    return value


def ts_to_iso(ts):
    try:
        return datetime.fromtimestamp(float(ts), timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    except (TypeError, ValueError, OverflowError, OSError):
        return None
