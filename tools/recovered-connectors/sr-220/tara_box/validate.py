"""Argument validation. All failures raise ValueError (reported as invalid_arguments)."""
import re

from .sanitize import strip_invisible

ID_RE = re.compile(r"^[0-9]{1,20}\Z")
_ISO = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(Z|[+-]\d{2}:\d{2})\Z")
_MARKER = re.compile(r"^[A-Za-z0-9_\-=+/.]{1,500}\Z")
_POS = re.compile(r"^(now|[0-9]{1,30})\Z")


def check_id(value, what="id"):
    if not isinstance(value, str) or not ID_RE.match(value):
        raise ValueError("invalid %s (Box ids are numeric strings)" % what)
    return value


def check_type(value):
    if value not in ("file", "folder"):
        raise ValueError("item_type must be 'file' or 'folder'")
    return value


def check_name(name, what="name"):
    if (not isinstance(name, str) or not name or len(name) > 255 or name != name.strip()
            or name in (".", "..") or "/" in name or "\\" in name
            or strip_invisible(name) != name or "\n" in name or "\r" in name):
        raise ValueError("invalid %s" % what)
    return name


def check_limit(value, default, hi):
    if value is None:
        return default
    if isinstance(value, bool) or not isinstance(value, int):
        raise ValueError("limit must be an integer")
    return max(1, min(value, hi))


def check_marker(value):
    if value is not None and (not isinstance(value, str) or not _MARKER.match(value)):
        raise ValueError("invalid marker")
    return value


def check_stream_position(value):
    if value is None:
        return "now"
    if isinstance(value, int) and not isinstance(value, bool) and value >= 0:
        value = str(value)
    if not isinstance(value, str) or not _POS.match(value):
        raise ValueError("invalid stream_position")
    return value


def check_iso8601(value):
    if not isinstance(value, str) or not _ISO.match(value):
        raise ValueError("expires_at must look like 2030-01-31T12:00:00Z")
    return value
