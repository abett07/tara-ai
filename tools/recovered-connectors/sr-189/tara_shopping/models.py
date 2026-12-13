"""Normalized offer model and value parsers (price, currency, availability, condition, rating)."""
import re
from decimal import Decimal, InvalidOperation

from .sanitize import clean_text

AVAILABILITY = {
    "instock": "in_stock", "onlineonly": "in_stock", "available": "in_stock", "inventoryavailable": "in_stock",
    "limitedavailability": "limited", "lowstock": "limited",
    "outofstock": "out_of_stock", "soldout": "out_of_stock", "oos": "out_of_stock", "unavailable": "out_of_stock",
    "preorder": "preorder", "presale": "preorder",
    "backorder": "backorder", "madetoorder": "backorder",
    "instoreonly": "in_store_only", "discontinued": "discontinued",
}
AVAILABLE_STATES = frozenset(["in_stock", "limited"])
CONDITION = {"newcondition": "new", "new": "new", "usedcondition": "used", "used": "used",
             "refurbishedcondition": "refurbished", "refurbished": "refurbished",
             "damagedcondition": "damaged", "damaged": "damaged"}
_ZERO_DEC = frozenset(["JPY", "KRW", "VND", "CLP", "ISK", "UGX", "PYG"])
MAX_PRICE = Decimal("1000000000")


def _tail(value):
    s = str(value).strip().rsplit("/", 1)[-1]
    return re.sub(r"[\s_\-]", "", s).lower()


def norm_availability(value):
    if value is None or isinstance(value, (dict, list)):
        return "unknown"
    return AVAILABILITY.get(_tail(value), "unknown")


def norm_condition(value):
    if value is None or isinstance(value, (dict, list)):
        return "unknown"
    return CONDITION.get(_tail(value), "unknown")


def norm_currency(value):
    """ISO-4217-shaped code only (three ASCII letters). Symbols are NOT guessed."""
    if isinstance(value, str):
        v = value.strip().upper()
        if re.fullmatch(r"[A-Z]{3}", v):
            return v
    return None


def parse_price(value):
    """Return a normalized decimal string (e.g. "1299.99") or None. Never guesses a currency.
    "1,299" is read as one thousand two hundred ninety-nine; "19,99" as 19.99; "1.299,99" as 1299.99."""
    if value is None or isinstance(value, (bool, dict, list)):
        return None
    raw = str(value).strip()
    if re.search(r"\d[eE][+\-]?\d", raw):
        return None      # scientific notation is not a price
    s = re.sub(r"[^\d.,\-]", "", raw)
    if not s or s.startswith("-") or "-" in s or not re.search(r"\d", s):
        return None
    if "," in s and "." in s:
        dec = "," if s.rfind(",") > s.rfind(".") else "."
        thou = "." if dec == "," else ","
        s = s.replace(thou, "").replace(dec, ".")
    elif "," in s:
        s = s.replace(",", "") if re.fullmatch(r"\d{1,3}(,\d{3})+", s) else s.replace(",", ".")
    elif s.count(".") > 1:
        if not re.fullmatch(r"\d{1,3}(\.\d{3})+", s):
            return None
        s = s.replace(".", "")
    try:
        d = Decimal(s)
    except InvalidOperation:
        return None
    if not d.is_finite() or d <= 0 or d >= MAX_PRICE:
        return None
    q = d.quantize(Decimal("0.01")) if d == d.quantize(Decimal("0.01")) else d.normalize()
    return format(q, "f")


def decimal_of(price):
    return Decimal(price)


def norm_rating(value, best=None):
    """Return a 0-5 float (rounded to 2 places) or None. bestRating other than 5 is rescaled."""
    try:
        v = float(str(value).strip())
        b = 5.0 if best in (None, "") else float(str(best).strip())
    except (TypeError, ValueError):
        return None
    if not (v == v) or not (b == b) or b <= 0 or v < 0 or v > b:
        return None
    return round(v * 5.0 / b, 2)


def norm_count(value):
    try:
        n = int(float(str(value).strip().replace(",", "")))
    except (TypeError, ValueError):
        return None
    return n if 0 <= n < 10 ** 9 else None


FIELDS = ("title", "price", "currency", "seller", "availability", "condition", "url", "offer_url", "rating",
          "rating_count", "brand", "sku", "gtin", "source", "source_url", "fetched_at", "extraction",
          "price_is_from", "valid_until", "notes")


class Offer:
    """One normalized offer. Every text field came from an untrusted page (already cleaned and capped)."""
    __slots__ = FIELDS

    def __init__(self, **kw):
        for f in FIELDS:
            setattr(self, f, None)
        self.availability, self.condition = "unknown", "unknown"
        self.price_is_from, self.notes = False, []
        for k, v in kw.items():
            if k not in FIELDS:
                raise TypeError("unknown offer field: %s" % k)
            setattr(self, k, v)

    def to_dict(self):
        d = {f: getattr(self, f) for f in FIELDS}
        d["notes"] = list(self.notes or [])
        return d

    @property
    def available(self):
        return self.availability in AVAILABLE_STATES

    def __repr__(self):
        return "Offer(%r, %s %s, %s)" % (self.title, self.price, self.currency, self.availability)
