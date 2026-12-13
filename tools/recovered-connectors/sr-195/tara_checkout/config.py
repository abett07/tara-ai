"""Configuration. Everything is off by default; money can move only if enabled AND writes_enabled are literal True."""
import ipaddress
import re
from decimal import Decimal, InvalidOperation

from .errors import InvalidInput

_HOST_RE = re.compile(r"^(?=.{1,253}$)([a-z0-9]([a-z0-9\-]{0,61}[a-z0-9])?\.)+[a-z][a-z0-9\-]{1,62}$")
_BLOCKED_SUFFIX = (".local", ".localhost", ".internal", ".lan", ".home", ".corp", ".intranet", ".test", ".invalid")
ZERO_DEC = frozenset(["JPY", "KRW", "VND", "CLP", "ISK", "UGX", "PYG"])
THREE_DEC = frozenset(["BHD", "KWD", "OMR", "JOD", "TND"])
MAX_AMOUNT = Decimal("1000000")


def valid_domain(name):
    if not isinstance(name, str):
        return False
    n = name.strip().lower().rstrip(".")
    try:
        ipaddress.ip_address(n.strip("[]"))
        return False
    except ValueError:
        pass
    return bool(_HOST_RE.match(n)) and not n.endswith(_BLOCKED_SUFFIX) and n != "localhost"


def exponent(currency):
    return 0 if currency in ZERO_DEC else 3 if currency in THREE_DEC else 2


def to_money(value, currency, field="amount", allow_zero=True):
    """Decimal with exactly the currency's number of places. Floats and over-precise values are REJECTED (never rounded)."""
    if isinstance(value, bool) or isinstance(value, float) or value is None:
        raise InvalidInput("%s must be a decimal string or integer" % field)
    s = str(value).strip()
    if not re.fullmatch(r"\d{1,9}(\.\d{1,6})?", s):
        raise InvalidInput("%s must be a plain non-negative decimal like 12.34" % field)
    try:
        d = Decimal(s)
    except (InvalidOperation, ValueError):
        raise InvalidInput("%s is not a valid amount" % field) from None
    if not d.is_finite() or d < 0 or d >= MAX_AMOUNT or (d == 0 and not allow_zero):
        raise InvalidInput("%s is out of range" % field)
    q = Decimal(1).scaleb(-exponent(currency))
    if d != d.quantize(q):
        raise InvalidInput("%s has more decimal places than %s allows" % (field, currency))
    return d.quantize(q)


def minor(amount, currency):
    return int(amount.scaleb(exponent(currency)))


class CheckoutConfig:
    """enabled / writes_enabled must be exactly True.
    merchants: required allow-list of merchant domains (d allows d and *.d).
    limits: {"USD": {"per_order": "200", "daily": "300", "monthly": "1000"}}. All three are required for every currency
      that may be spent; a currency without limits cannot be spent at all. Day/month windows are UTC.
    price_tolerance: fraction (0 = the re-verified unit price must equal the draft price exactly; max 0.02).
    kill_switch_path: if this file exists, nothing can be bought.
    db_path: SQLite order log (chmod 600) or ":memory:".
    """

    def __init__(self, enabled=False, writes_enabled=False, merchants=(), limits=None, price_tolerance="0",
                 kill_switch_path=None, db_path=":memory:", approval_ttl=600, draft_ttl=3600, max_items=50,
                 max_qty=100, max_text_chars=200, max_open_drafts=100, allowed_payment_refs=None):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        doms = []
        for d in merchants or ():
            if not valid_domain(d):
                raise ValueError("invalid merchant domain: %r" % (d,))
            doms.append(d.strip().lower().rstrip("."))
        self.merchants = frozenset(doms)
        self.limits = {}
        for cur, lim in (limits or {}).items():
            if not (isinstance(cur, str) and re.fullmatch(r"[A-Z]{3}", cur)) or not isinstance(lim, dict):
                raise ValueError("limits must map ISO currency codes to dicts")
            if set(lim) != {"per_order", "daily", "monthly"}:
                raise ValueError("limits for %s need exactly per_order, daily and monthly" % cur)
            vals = {k: to_money(v, cur, "limit " + k, allow_zero=False) for k, v in lim.items()}
            if not (vals["per_order"] <= vals["daily"] <= vals["monthly"]):
                raise ValueError("limits for %s must satisfy per_order <= daily <= monthly" % cur)
            self.limits[cur] = vals
        tol = Decimal(str(price_tolerance))
        if not (Decimal(0) <= tol <= Decimal("0.02")):
            raise ValueError("price_tolerance must be between 0 and 0.02")
        self.price_tolerance = tol
        self.kill_switch_path = kill_switch_path
        self.db_path = db_path
        self.approval_ttl = max(1, min(int(approval_ttl), 600))      # never longer than 600 s
        self.draft_ttl = max(60, min(int(draft_ttl), 24 * 3600))
        self.max_items = max(1, min(int(max_items), 100))
        self.max_qty = max(1, min(int(max_qty), 1000))
        self.max_text_chars = max(20, min(int(max_text_chars), 1000))
        self.max_open_drafts = max(1, min(int(max_open_drafts), 1000))
        self.allowed_payment_refs = None if allowed_payment_refs is None else frozenset(allowed_payment_refs)

    def host_allowed(self, host):
        h = (host or "").lower().rstrip(".")
        return any(h == d or h.endswith("." + d) for d in self.merchants)

    def __repr__(self):
        return "CheckoutConfig(enabled=%r, writes_enabled=%r, merchants=%d, currencies=%s)" % (
            self.enabled, self.writes_enabled, len(self.merchants), sorted(self.limits))
