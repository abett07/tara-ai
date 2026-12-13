"""Order model. Money is Decimal in the currency's own precision. The order hash covers EVERYTHING that matters
(merchant, items, qty, unit prices, tax, shipping, total, currency, return policy, URL, idempotency key, payment ref)."""
import hashlib
import ipaddress
import json
import re
import secrets
from decimal import Decimal
from urllib.parse import parse_qsl, quote, urlencode, urlsplit, urlunsplit

from .config import to_money
from .errors import CardDataRejected, InvalidInput, MerchantNotAllowed
from .redact import contains_card_data
from .sanitize import clean_text

_TRACKING = re.compile(r"^(utm_.*|gclid|dclid|fbclid|msclkid|yclid|mc_eid|mc_cid|igshid|_ga|_gl|ref|ref_|referrer|"
                       r"cmpid|campaign|affid|aff|affiliate|tag|spm|scid|srsltid|trk|trkid)$", re.I)
_KEY_RE = re.compile(r"^[A-Za-z0-9_\-]{8,64}$")
_REF_RE = re.compile(r"^[A-Za-z0-9_\-]{3,64}$")
MAX_URL = 2000


def check_no_card(value, field):
    if contains_card_data(value):
        raise CardDataRejected("%s looks like card data; card numbers/CVV are never accepted here" % field)


def canonical_https_url(url, field="url"):
    if not isinstance(url, str) or not url.strip() or len(url) > MAX_URL:
        raise InvalidInput("%s missing or too long" % field)
    url = url.strip()
    if re.search(r"[\x00-\x20\x7f\\]", url):
        raise InvalidInput("%s contains forbidden characters" % field)
    check_no_card(url, field)
    try:
        u = urlsplit(url)
        port = u.port
    except ValueError:
        raise InvalidInput("%s is malformed" % field) from None
    if u.scheme != "https" or u.username is not None or u.password is not None or "@" in u.netloc:
        raise InvalidInput("%s must be a plain https URL without credentials" % field)
    if port not in (None, 443):
        raise InvalidInput("%s: non-standard ports are not allowed" % field)
    host = (u.hostname or "").lower().rstrip(".")
    if not host or not host.isascii():
        raise InvalidInput("%s has no usable host" % field)
    try:
        ipaddress.ip_address(host)
        raise InvalidInput("%s: IP-address hosts are not allowed" % field)
    except ValueError:
        pass
    q = sorted((k, v) for k, v in parse_qsl(u.query, keep_blank_values=True) if not _TRACKING.match(k))
    path = quote(u.path or "/", safe="/%:@!$&'()*+,;=-._~")
    return urlunsplit(("https", host, path, urlencode(q), "")), host


def host_under(host, merchant):
    return host == merchant or host.endswith("." + merchant)


class LineItem:
    __slots__ = ("title", "url", "qty", "unit_price", "sku", "seller")

    def __init__(self, title, url, qty, unit_price, sku=None, seller=None):
        self.title, self.url, self.qty, self.unit_price, self.sku, self.seller = title, url, qty, unit_price, sku, seller

    @property
    def line_total(self):
        return self.unit_price * self.qty

    def to_dict(self):
        return {"title": self.title, "url": self.url, "qty": self.qty, "unit_price": str(self.unit_price),
                "sku": self.sku, "seller": self.seller}


class Order:
    FIELDS = ("merchant", "currency", "items", "subtotal", "tax", "shipping", "total", "return_policy", "source_url",
              "idempotency_key", "payment_ref")

    def __init__(self, **kw):
        for f in self.FIELDS:
            setattr(self, f, kw[f])

    def canonical(self):
        d = {"v": 1}
        for f in self.FIELDS:
            val = getattr(self, f)
            d[f] = [i.to_dict() for i in val] if f == "items" else str(val) if isinstance(val, Decimal) else val
        return d

    @property
    def order_hash(self):
        return hashlib.sha256(json.dumps(self.canonical(), sort_keys=True, separators=(",", ":")).encode()).hexdigest()

    @classmethod
    def from_canonical(cls, d):
        items = [LineItem(i["title"], i["url"], i["qty"], Decimal(i["unit_price"]), i["sku"], i["seller"]) for i in d["items"]]
        kw = {f: d[f] for f in cls.FIELDS if f != "items"}
        for f in ("subtotal", "tax", "shipping", "total"):
            kw[f] = Decimal(kw[f])
        return cls(items=items, **kw)

    def preview(self):
        return {"merchant": self.merchant, "currency": self.currency, "items": [i.to_dict() for i in self.items],
                "subtotal": str(self.subtotal), "tax": str(self.tax), "shipping": str(self.shipping),
                "total": str(self.total), "return_policy": self.return_policy, "source_url": self.source_url,
                "idempotency_key": self.idempotency_key, "payment_ref": self.payment_ref, "order_hash": self.order_hash}


def build_order(cfg, merchant, currency, items, tax="0", shipping="0", return_policy=None, source_url=None,
                idempotency_key=None, payment_ref="default", total=None, new_key=None):
    cap = cfg.max_text_chars
    if not isinstance(currency, str) or not re.fullmatch(r"[A-Z]{3}", currency):
        raise InvalidInput("currency must be a 3-letter ISO code (symbols are never guessed)")
    mer = (merchant or "").strip().lower().rstrip(".") if isinstance(merchant, str) else ""
    if not mer or not cfg.host_allowed(mer):
        raise MerchantNotAllowed("merchant is not in the allow-list")
    if not isinstance(items, (list, tuple)) or not 1 <= len(items) <= cfg.max_items:
        raise InvalidInput("items must be a list of 1 to %d line items" % cfg.max_items)
    out = []
    for n, it in enumerate(items, 1):
        if not isinstance(it, dict) or set(it) - {"title", "url", "qty", "unit_price", "sku", "seller"}:
            raise InvalidInput("item %d: unexpected or missing fields" % n)
        title = clean_text(it.get("title"), cap)
        qty = it.get("qty", 1)
        if not title or isinstance(qty, bool) or not isinstance(qty, int) or not 1 <= qty <= cfg.max_qty:
            raise InvalidInput("item %d: title required and qty must be an integer 1..%d" % (n, cfg.max_qty))
        url, host = canonical_https_url(it.get("url"), "item %d url" % n)
        if not cfg.host_allowed(host) or not host_under(host, mer):
            raise MerchantNotAllowed("item %d url is not on the merchant's allow-listed domain" % n)
        sku, seller = clean_text(it.get("sku"), 64), clean_text(it.get("seller"), cap)
        for fld, v in (("title", title), ("sku", sku), ("seller", seller)):
            check_no_card(v, "item %d %s" % (n, fld))
        price = to_money(it.get("unit_price"), currency, "item %d unit_price" % n, allow_zero=False)
        out.append(LineItem(title, url, qty, price, sku, seller))
    sub = sum((i.line_total for i in out), Decimal(0)).quantize(to_money("0", currency))
    tax_d, ship_d = to_money(tax, currency, "tax"), to_money(shipping, currency, "shipping")
    tot = sub + tax_d + ship_d
    if total is not None and to_money(total, currency, "total") != tot:
        raise InvalidInput("total does not equal items + tax + shipping")
    policy = clean_text(return_policy, 500) or "not stated"
    check_no_card(policy, "return_policy")
    if source_url is None:
        source_url = out[0].url
    surl, shost = canonical_https_url(source_url, "source_url")
    if not cfg.host_allowed(shost) or not host_under(shost, mer):
        raise MerchantNotAllowed("source_url is not on the merchant's allow-listed domain")
    if idempotency_key is None:
        idempotency_key = new_key() if new_key else "idem_" + secrets.token_hex(12)
    if isinstance(idempotency_key, str):
        check_no_card(idempotency_key, "idempotency_key")
    if not isinstance(idempotency_key, str) or not _KEY_RE.match(idempotency_key):
        raise InvalidInput("idempotency_key must be 8-64 chars of A-Z a-z 0-9 _ -")
    if (not isinstance(payment_ref, str) or not _REF_RE.match(payment_ref) or re.fullmatch(r"[0-9\-]{10,}", payment_ref)
            or contains_card_data(payment_ref)):
        raise CardDataRejected("payment_ref must be an opaque token label (never a card number)")
    if cfg.allowed_payment_refs is not None and payment_ref not in cfg.allowed_payment_refs:
        raise InvalidInput("payment_ref is not in the configured list")
    return Order(merchant=mer, currency=currency, items=out, subtotal=sub, tax=tax_d, shipping=ship_d, total=tot,
                 return_policy=policy, source_url=surl, idempotency_key=idempotency_key, payment_ref=payment_ref)
