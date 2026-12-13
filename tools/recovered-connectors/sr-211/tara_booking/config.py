"""Configuration. Everything is off by default. Money caps default to 0, which refuses every paid booking
until the owner sets them. No secrets live in this object."""
import os
import re

from .model import CAT_RE, CUR_RE

_PROV_RE = re.compile(r"^[a-z0-9_\-]{1,40}$")


class BookingConfig:
    """enabled / writes_enabled must be exactly True.

    allowed_providers / allowed_categories: allow-lists (empty = nothing allowed).
    currency: the ONLY currency accepted (no FX); caps are integers in its minor units (cents).
    per_booking_cap_minor / daily_cap_minor: 0 means no paid booking is allowed.
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate); literal True only.
    utc_offset_minutes: where the spend day starts (default UTC; no DST handling).
    """

    def __init__(self, enabled=False, writes_enabled=False, approver=None, allowed_providers=(),
                 allowed_categories=(), currency="USD", per_booking_cap_minor=0, daily_cap_minor=0,
                 utc_offset_minutes=0, ledger_path=":memory:", draft_ttl_seconds=3600, max_open_drafts=50,
                 max_results=25, max_text_chars=200, max_notes_chars=500, read_retries=2, max_retry_after=30,
                 hold_ttl_seconds=900, max_ics_bytes=1024 * 1024):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.approver = approver
        self.allowed_providers = self._names(allowed_providers, _PROV_RE, "provider")
        self.allowed_categories = self._names(allowed_categories, CAT_RE, "category")
        if not isinstance(currency, str) or not CUR_RE.match(currency):
            raise ValueError("currency must be a 3-letter upper-case code")
        self.currency = currency
        for n, v in (("per_booking_cap_minor", per_booking_cap_minor), ("daily_cap_minor", daily_cap_minor)):
            if isinstance(v, bool) or not isinstance(v, int) or v < 0:
                raise ValueError("%s must be a non-negative integer (minor units)" % n)
        self.per_booking_cap_minor, self.daily_cap_minor = per_booking_cap_minor, daily_cap_minor
        if not isinstance(utc_offset_minutes, int) or abs(utc_offset_minutes) > 14 * 60:
            raise ValueError("utc_offset_minutes out of range")
        self.utc_offset_minutes = utc_offset_minutes
        self.ledger_path = ledger_path
        self.draft_ttl_seconds = draft_ttl_seconds
        self.max_open_drafts = max(1, int(max_open_drafts))
        self.max_results = max(1, min(int(max_results), 100))
        self.max_text_chars = max(20, int(max_text_chars))
        self.max_notes_chars = max(0, min(int(max_notes_chars), 5000))
        self.read_retries = max(0, min(int(read_retries), 5))
        self.max_retry_after = max(0, min(int(max_retry_after), 300))
        self.hold_ttl_seconds = max(60, int(hold_ttl_seconds))
        self.max_ics_bytes = max(1024, min(int(max_ics_bytes), 16 * 1024 * 1024))

    @staticmethod
    def _names(values, rx, what):
        out = []
        for v in values or ():
            if not isinstance(v, str) or not rx.match(v):
                raise ValueError("invalid %s name" % what)
            out.append(v)
        return frozenset(out)

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_BOOKING_ENABLED=1, TARA_BOOKING_WRITES=1. No tokens are read here."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_BOOKING_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_BOOKING_WRITES") == "1")
        return cls(**kw)

    def __repr__(self):
        return "BookingConfig(enabled=%r, writes_enabled=%r, currency=%r, approver=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.currency)
