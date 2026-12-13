"""Notification model: priorities, validation, and the outgoing message that backends serialize."""
import re

from .errors import InvalidNotification

PRIORITIES = {"min": 1, "low": 2, "default": 3, "high": 4, "urgent": 5}
_NAMES = {v: k for k, v in PRIORITIES.items()}
_SLUG = re.compile(r"^[a-z][a-z0-9_\-]{0,31}$")
_REF = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_KEY = re.compile(r"^[\x21-\x7e]{1,64}$")


def parse_priority(value):
    if isinstance(value, bool):
        raise InvalidNotification("priority must be min, low, default, high or urgent")
    if isinstance(value, int) and 1 <= value <= 5:
        return value
    if isinstance(value, str):
        v = value.strip().lower()
        if v in PRIORITIES:
            return PRIORITIES[v]
        if v.isdigit() and 1 <= int(v) <= 5:
            return int(v)
    raise InvalidNotification("priority must be min, low, default, high or urgent")


def priority_name(n):
    return _NAMES.get(n, "default")


def check_category(value):
    if not isinstance(value, str) or not _SLUG.match(value):
        raise InvalidNotification("category must be a short lowercase slug")
    return value


def check_ref(value):
    """Opaque id of the thing to open in the local approval UI (never free text)."""
    if value is None:
        return None
    if not isinstance(value, str) or not _REF.match(value):
        raise InvalidNotification("ref must be 1-64 chars of letters, digits, _ or -")
    if value.lower().startswith(("appr_", "drf_")):
        raise InvalidNotification("ref must not look like an approval token or draft id")
    return value


def check_dedup_key(value):
    if value is None:
        return None
    if not isinstance(value, str) or not _KEY.match(value):
        raise InvalidNotification("dedup_key must be 1-64 printable ASCII chars without spaces")
    return value


class OutMessage:
    """What a backend sends. mode: minimal | detailed | digest. click: link to the LOCAL approval UI, or None."""

    def __init__(self, title, body, priority=3, click=None, mode="minimal"):
        self.title, self.body, self.priority, self.click, self.mode = title, body, priority, click, mode
