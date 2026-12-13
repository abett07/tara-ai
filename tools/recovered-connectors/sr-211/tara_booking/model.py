"""Validated value objects: money (integer minor units), cancellation policy, offers and quotes.
Everything that comes from a provider is validated and cleaned here before it can reach a draft."""
import hashlib
import json
import re
from datetime import datetime, timezone

from .errors import InvalidOffer
from .sanitize import clean_text

ID_RE = re.compile(r"^[A-Za-z0-9_.:\-]{1,100}$")
CAT_RE = re.compile(r"^[a-z0-9_\-]{1,40}$")
CUR_RE = re.compile(r"^[A-Z]{3}$")
PAY_MODES = ("none", "online", "at_venue")
MAX_MINOR = 10 ** 9


def parse_dt(value):
    """ISO-8601 with an explicit UTC offset (or Z) -> aware UTC datetime. Naive times are refused."""
    if isinstance(value, datetime):
        d = value
    elif isinstance(value, str):
        s = value.strip()
        if s[-1:] in ("Z", "z"):
            s = s[:-1] + "+00:00"
        d = datetime.fromisoformat(s)
    else:
        raise ValueError("datetime must be an ISO-8601 string")
    if d.tzinfo is None:
        raise ValueError("datetime needs a UTC offset (e.g. 2026-12-20T15:00:00-06:00)")
    return d.astimezone(timezone.utc)


def iso(d):
    return d.astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def minor(value, name="amount"):
    """Money is an int in minor units (cents). Floats and bools are refused."""
    if isinstance(value, bool) or not isinstance(value, int) or not 0 <= value <= MAX_MINOR:
        raise InvalidOffer("%s must be an integer number of minor units (0..%d)" % (name, MAX_MINOR))
    return value


def fmt_money(amount, currency):
    return "%s %d.%02d" % (currency, amount // 100, amount % 100)


def canonical(obj):
    return json.dumps(obj, sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def sha(obj):
    return hashlib.sha256(canonical(obj).encode("ascii")).hexdigest()


class CancellationPolicy:
    """tiers: (hours_before_start, refund_percent); the first tier (largest hours first) that the
    remaining time satisfies applies; if none applies the refund is 0. non_refundable overrides tiers."""

    def __init__(self, tiers=(), text="", non_refundable=False):
        self.tiers = tuple(sorted(tiers, reverse=True))
        self.text = text or ""
        self.non_refundable = bool(non_refundable)

    @classmethod
    def from_dict(cls, d, max_text=300):
        if not isinstance(d, dict) or not ("tiers" in d or d.get("non_refundable") is True):
            raise InvalidOffer("a cancellation policy (tiers or non_refundable) is required")
        tiers = []
        for t in d.get("tiers") or ():
            try:
                h, p = t["hours_before"], t["refund_pct"]
            except (TypeError, KeyError):
                raise InvalidOffer("bad cancellation tier") from None
            if any(isinstance(x, bool) or not isinstance(x, int) for x in (h, p)) or not (0 <= h <= 8760 and 0 <= p <= 100):
                raise InvalidOffer("bad cancellation tier values")
            tiers.append((h, p))
        return cls(tiers, clean_text(d.get("text") or "", max_text), d.get("non_refundable") is True)

    def refund_pct(self, start, now):
        if self.non_refundable:
            return 0
        hours = (start - now).total_seconds() / 3600.0
        for h, p in self.tiers:
            if hours >= h:
                return p
        return 0

    def to_dict(self):
        return {"non_refundable": self.non_refundable, "text": self.text,
                "tiers": [{"hours_before": h, "refund_pct": p} for h, p in self.tiers]}

    def describe(self):
        if self.non_refundable:
            base = "Non-refundable"
        elif not self.tiers:
            base = "No refund"
        else:
            base = "; ".join("%d%% refund if cancelled %dh or more before start" % (p, h) for h, p in self.tiers)
            base += "; otherwise no refund"
        return base + (" (provider text: %s)" % self.text if self.text else "")


class Offer:
    def __init__(self, provider, offer_id, category, title, start, end, currency, base_minor, taxes_minor,
                 fees_minor, policy, payment_mode="none", location=None, party_size=1, expires=None):
        self.provider, self.offer_id, self.category, self.title = provider, offer_id, category, title
        self.start, self.end, self.currency = start, end, currency
        self.base_minor, self.taxes_minor, self.fees_minor = base_minor, taxes_minor, fees_minor
        self.policy, self.payment_mode, self.location = policy, payment_mode, location
        self.party_size, self.expires = party_size, expires

    @property
    def total_minor(self):
        return self.base_minor + self.taxes_minor + self.fees_minor

    @classmethod
    def from_dict(cls, provider, d, max_text=200):
        if not isinstance(d, dict):
            raise InvalidOffer("offer must be an object")
        try:
            oid, cat = d["offer_id"], d["category"]
            if not isinstance(oid, str) or not ID_RE.match(oid):
                raise InvalidOffer("bad offer_id")
            if not isinstance(cat, str) or not CAT_RE.match(cat):
                raise InvalidOffer("bad category")
            title = clean_text(d["title"], max_text)
            if not title:
                raise InvalidOffer("title required")
            start, end = parse_dt(d["start"]), parse_dt(d["end"])
            cur = d["currency"]
            if not isinstance(cur, str) or not CUR_RE.match(cur):
                raise InvalidOffer("bad currency")
            base = minor(d["base_minor"], "base_minor")
            taxes = minor(d.get("taxes_minor", 0), "taxes_minor")
            fees = minor(d.get("fees_minor", 0), "fees_minor")
            policy = CancellationPolicy.from_dict(d.get("cancellation"))
        except KeyError as e:
            raise InvalidOffer("missing field %s" % e) from None
        except (ValueError, TypeError):
            raise InvalidOffer("invalid field value") from None
        if end <= start:
            raise InvalidOffer("end must be after start")
        mode = d.get("payment_mode", "none")
        if mode not in PAY_MODES:
            raise InvalidOffer("bad payment_mode")
        ps = d.get("party_size", 1)
        if isinstance(ps, bool) or not isinstance(ps, int) or not 1 <= ps <= 100:
            raise InvalidOffer("bad party_size")
        o = cls(provider, oid, cat, title, start, end, cur, base, taxes, fees, policy, mode,
                clean_text(d.get("location"), max_text), ps, None)
        if d.get("total_minor") is not None and d["total_minor"] != o.total_minor:
            raise InvalidOffer("total does not equal base + taxes + fees")
        if d.get("expires"):
            try:
                o.expires = parse_dt(d["expires"])
            except (ValueError, TypeError):
                raise InvalidOffer("bad expires") from None
        return o

    def to_dict(self, with_expires=True):
        out = {"provider": self.provider, "offer_id": self.offer_id, "category": self.category,
               "title": self.title, "start": iso(self.start), "end": iso(self.end), "currency": self.currency,
               "base_minor": self.base_minor, "taxes_minor": self.taxes_minor, "fees_minor": self.fees_minor,
               "total_minor": self.total_minor, "cancellation": self.policy.to_dict(),
               "payment_mode": self.payment_mode, "location": self.location, "party_size": self.party_size}
        if with_expires and self.expires:
            out["expires"] = iso(self.expires)
        return out

    def fingerprint(self):
        return sha(self.to_dict(with_expires=False))


def parse_modify_quote(provider, d):
    if not isinstance(d, dict) or "offer" not in d:
        raise InvalidOffer("modify quote needs an offer")
    return {"offer": Offer.from_dict(provider, d["offer"]), "charge_minor": minor(d.get("charge_minor"), "charge_minor"),
            "refund_minor": minor(d.get("refund_minor", 0), "refund_minor")}


def parse_cancel_quote(d):
    if not isinstance(d, dict):
        raise InvalidOffer("cancel quote must be an object")
    return {"fee_minor": minor(d.get("fee_minor"), "fee_minor"), "refund_minor": minor(d.get("refund_minor", 0), "refund_minor"),
            "forfeited_minor": minor(d.get("forfeited_minor", 0), "forfeited_minor")}


def modify_fingerprint(q):
    return sha({"offer": q["offer"].fingerprint(), "charge": q["charge_minor"], "refund": q["refund_minor"]})


def cancel_fingerprint(q, total_minor):
    return sha({"fee": q["fee_minor"], "refund": q["refund_minor"], "forfeited": q["forfeited_minor"], "total": total_minor})
