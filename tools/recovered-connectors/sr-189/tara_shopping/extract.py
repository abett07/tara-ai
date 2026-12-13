"""Generic product extractor: schema.org Product/Offer in JSON-LD (primary), OpenGraph product meta (fallback).

stdlib html.parser + json only. Page text is untrusted: only a fixed set of short fields is extracted
(no descriptions, no reviews text, no HTML is kept), each cleaned and length-capped. Microdata/RDFa are NOT parsed.
"""
import json
import re
from html.parser import HTMLParser
from urllib.parse import urljoin, urlsplit

from .models import (Offer, norm_availability, norm_condition, norm_count, norm_currency, norm_rating,
                     parse_price)
from .sanitize import clean_text
from .urls import canonical_url

MAX_BLOCKS, MAX_BLOCK_CHARS, MAX_NODES, MAX_DEPTH = 25, 400000, 3000, 10
_PRODUCT_TYPES = frozenset(["product", "productgroup", "individualproduct"])
_LIST_PRICE = re.compile(r"list|srp|msrp|strike|retail", re.I)


class _Scan(HTMLParser):
    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.blocks, self.meta, self._ld, self._title, self.title = [], {}, None, None, ""

    def handle_starttag(self, tag, attrs):
        a = {k.lower(): (v or "") for k, v in attrs}
        if tag == "script" and "ld+json" in a.get("type", "").lower():
            self._ld = []
        elif tag == "meta":
            key = (a.get("property") or a.get("name") or a.get("itemprop") or "").strip().lower()
            if key and "content" in a and key not in self.meta:
                self.meta[key] = a["content"]
        elif tag == "title" and not self.title:
            self._title = []

    def handle_endtag(self, tag):
        if tag == "script" and self._ld is not None:
            if len(self.blocks) < MAX_BLOCKS:
                self.blocks.append("".join(self._ld)[:MAX_BLOCK_CHARS])
            self._ld = None
        elif tag == "title" and self._title is not None:
            self.title, self._title = "".join(self._title)[:500], None

    def handle_data(self, data):
        if self._ld is not None:
            self._ld.append(data)
        elif self._title is not None:
            self._title.append(data)


def _types(node):
    t = node.get("@type")
    t = t if isinstance(t, list) else [t]
    return {str(x).rsplit("/", 1)[-1].rsplit(":", 1)[-1].lower() for x in t if x is not None}


def _load_block(text):
    t = text.strip()
    t = re.sub(r"^<!--|-->$", "", t).strip()
    t = re.sub(r"^//\s*<!\[CDATA\[|//\s*\]\]>$", "", t).strip()
    t = re.sub(r"^<!\[CDATA\[|\]\]>$", "", t).strip()
    try:
        return json.loads(t, strict=False)
    except (ValueError, RecursionError):
        return None


def _walk(obj, out, ids, state, depth=0):
    if depth > MAX_DEPTH or state[0] <= 0:
        return
    if isinstance(obj, list):
        for x in obj:
            _walk(x, out, ids, state, depth + 1)
    elif isinstance(obj, dict):
        state[0] -= 1
        if "@id" in obj and isinstance(obj["@id"], str) and len(obj) > 1:
            ids.setdefault(obj["@id"], obj)
        if _types(obj) & _PRODUCT_TYPES:
            out.append(obj)
        for key in ("@graph", "mainEntity", "mainEntityOfPage", "itemListElement", "item"):
            if key in obj:
                _walk(obj[key], out, ids, state, depth + 1)


def _resolve(v, ids):
    if isinstance(v, dict) and set(v) == {"@id"} and v["@id"] in ids:
        return ids[v["@id"]]
    return v


def _name_of(v, ids, cap):
    v = _resolve(v, ids)
    if isinstance(v, dict):
        v = v.get("name")
    if isinstance(v, list):
        v = v[0] if v else None
    return clean_text(v, cap)


def _first(v):
    return v[0] if isinstance(v, list) and v else v


def _price_of(o, ids):
    """Return (price, currency) from price / priceSpecification, ignoring list/strike prices."""
    price, cur = parse_price(o.get("price")), norm_currency(o.get("priceCurrency"))
    if price is None:
        specs = _resolve(o.get("priceSpecification"), ids)
        for s in (specs if isinstance(specs, list) else [specs]):
            s = _resolve(s, ids)
            if not isinstance(s, dict) or _LIST_PRICE.search(str(s.get("priceType", ""))):
                continue
            p = parse_price(s.get("price"))
            if p is not None:
                price, cur = p, cur or norm_currency(s.get("priceCurrency"))
                break
    return price, cur


def _offers_of(raw, ids, depth=0):
    raw = _resolve(raw, ids)
    if depth > 3 or raw is None:
        return
    if isinstance(raw, list):
        for x in raw:
            for y in _offers_of(x, ids, depth + 1):
                yield y
        return
    if not isinstance(raw, dict):
        return
    if "aggregateoffer" in _types(raw):
        nested = list(_offers_of(raw.get("offers"), ids, depth + 1))
        if nested:
            for n in nested:
                yield n
            return
        p = parse_price(raw.get("lowPrice"))
        if p is not None:
            yield dict(raw, _agg_from=True, price=p)
        return
    yield raw


def _rating(prod, ids):
    r = _resolve(prod.get("aggregateRating"), ids)
    if not isinstance(r, dict):
        return None, None
    return (norm_rating(r.get("ratingValue"), r.get("bestRating")),
            norm_count(r.get("ratingCount", r.get("reviewCount"))))


def _http_url(v, base, source_url):
    if not isinstance(v, str) or not v.strip():
        return None
    try:
        u = urljoin(base, v.strip())
        if urlsplit(u).scheme not in ("http", "https") or len(u) > 2000:
            return None
        return canonical_url(u)
    except ValueError:
        return None


def _from_product(prod, ids, url, cap, parent=None):
    parent = parent or {}
    out = []
    title = clean_text(prod.get("name") or parent.get("name"), cap)
    brand = _name_of(prod.get("brand") or parent.get("brand"), ids, cap)
    sku = clean_text(prod.get("sku") or parent.get("sku"), 64)
    gtin = None
    for k in ("gtin", "gtin13", "gtin12", "gtin14", "gtin8"):
        g = re.sub(r"\D", "", str(prod.get(k) or ""))
        if 8 <= len(g) <= 14:
            gtin = g
            break
    rating, count = _rating(prod, ids) if prod.get("aggregateRating") else _rating(parent, ids)
    for o in _offers_of(prod.get("offers"), ids):
        price, cur = _price_of(o, ids)
        if price is None:
            continue
        notes = []
        if o.get("_agg_from"):
            notes.append("price is the low end of an AggregateOffer range")
        seller = _name_of(o.get("seller"), ids, cap)
        out.append(Offer(
            title=title, price=price, currency=cur, seller=seller,
            availability=norm_availability(o.get("availability")), condition=norm_condition(o.get("itemCondition")),
            url=url, offer_url=_http_url(o.get("url"), url, url), rating=rating, rating_count=count, brand=brand,
            sku=sku, gtin=gtin, extraction="jsonld", price_is_from=bool(o.get("_agg_from")),
            valid_until=clean_text(o.get("priceValidUntil"), 32), notes=notes))
    return out


def _from_opengraph(meta, title, url, cap):
    amount = meta.get("product:price:amount") or meta.get("og:price:amount") or meta.get("twitter:data1")
    price = parse_price(amount)
    is_product = meta.get("og:type", "").lower().startswith(("product", "og:product"))
    if price is None or not (is_product or "product:price:amount" in meta or "og:price:amount" in meta):
        return []
    cur = norm_currency(meta.get("product:price:currency") or meta.get("og:price:currency"))
    avail = norm_availability(meta.get("product:availability") or meta.get("og:availability"))
    return [Offer(title=clean_text(meta.get("og:title") or title, cap), price=price, currency=cur,
                  availability=avail, condition=norm_condition(meta.get("product:condition")), url=url,
                  brand=clean_text(meta.get("product:brand"), cap), extraction="opengraph")]


def extract_offers(html, page_url, max_offers=20, max_text_chars=200):
    """Return a list of Offer (possibly empty). Never raises on malformed markup or JSON."""
    if not isinstance(html, str):
        return []
    scan = _Scan()
    try:
        scan.feed(html)
        scan.close()
    except Exception:
        pass
    products, ids, state = [], {}, [MAX_NODES]
    for block in scan.blocks:
        data = _load_block(block)
        if data is not None:
            _walk(data, products, ids, state)
    offers = []
    for prod in products:
        if "productgroup" in _types(prod):
            variants = _resolve(prod.get("hasVariant"), ids)
            variants = [v for v in (variants if isinstance(variants, list) else [variants]) if isinstance(_resolve(v, ids), dict)]
            for v in variants:
                offers += _from_product(_resolve(v, ids), ids, page_url, max_text_chars, parent=prod)
            if prod.get("offers"):
                offers += _from_product(prod, ids, page_url, max_text_chars)
        else:
            offers += _from_product(prod, ids, page_url, max_text_chars)
        if len(offers) >= max_offers:
            break
    if not offers:
        offers = _from_opengraph(scan.meta, scan.title, page_url, max_text_chars)
    return offers[:max_offers]
