"""High-level read-only tools. Nothing here can buy, reserve, add to a cart, sign in or contact a non-allow-listed host."""
import time
from decimal import Decimal, InvalidOperation

from .adapters import HtmlProductAdapter
from .compare import compare_offers
from .errors import (ConfirmationRequired, FeatureDisabled, InvalidUrl, NotFound, ShoppingError, Unsupported)
from .history import PriceHistory
from .http import Fetcher
from .models import Offer, norm_availability, norm_condition, norm_count, norm_currency, norm_rating, parse_price
from .redact import redact
from .sanitize import clean_text, wrap
from .summary import build_summary
from .urls import host_of, validate_url


def _err(url, e):
    return {"url": url if isinstance(url, str) else None, "code": getattr(e, "code", "adapter_error"),
            "message": redact(str(e))[:200] if isinstance(e, ShoppingError) else "adapter failed (%s)" % type(e).__name__}


class ShoppingTools:
    def __init__(self, config, fetcher=None, adapters=None, history=None, clock=time.time, transport=None, sleep=time.sleep):
        self.cfg, self.clock = config, clock
        self.fetcher = fetcher or Fetcher(config, transport=transport, clock=clock, sleep=sleep)
        self.html = HtmlProductAdapter(self.fetcher, config, clock)
        self.adapters = list(adapters or [])
        self._history = history

    @property
    def history(self):
        if self._history is None and self.cfg.history_enabled:
            self._history = PriceHistory(self.cfg.history_path, self.clock, self.cfg.history_retention_days,
                                         self.cfg.history_dedupe_seconds, self.cfg.max_history_rows)
        return self._history

    def _require(self):
        if not self.cfg.enabled:
            raise FeatureDisabled("shopping research is disabled (config.enabled must be True)")

    def _need_history(self):
        h = self.history
        if h is None:
            raise Unsupported("local price history is disabled in the configuration")
        return h

    def _clean(self, o):
        """Re-normalize every offer, whatever adapter produced it (defence in depth for untrusted data)."""
        cap = self.cfg.max_text_chars
        o.title, o.seller, o.brand = clean_text(o.title, cap), clean_text(o.seller, cap), clean_text(o.brand, cap)
        o.price, o.currency = parse_price(o.price), norm_currency(o.currency)
        o.availability = norm_availability(o.availability) if o.availability not in (
            "in_stock", "limited", "out_of_stock", "preorder", "backorder", "in_store_only", "discontinued", "unknown") else o.availability
        o.condition = o.condition if o.condition in ("new", "used", "refurbished", "damaged", "unknown") else norm_condition(o.condition)
        o.rating = norm_rating(o.rating) if o.rating is not None else None
        o.rating_count = norm_count(o.rating_count) if o.rating_count is not None else None
        o.sku, o.gtin = clean_text(o.sku, 64), clean_text(o.gtin, 20)
        return o

    def _offers_for(self, url):
        for a in self.adapters:
            if a.handles(url):
                return a.fetch(url)
        return self.html.fetch(url)

    def _gather(self, urls, record):
        if isinstance(urls, str) or not isinstance(urls, (list, tuple)):
            raise ValueError("urls must be a list of strings")
        if len(urls) > self.cfg.max_urls_per_call:
            raise ValueError("at most %d urls per call" % self.cfg.max_urls_per_call)
        offers, errors, seen, recorded = [], [], set(), 0
        for u in urls:
            try:
                canon = validate_url(u, self.cfg)
                if canon in seen:
                    continue
                seen.add(canon)
                got = [self._clean(o) for o in self._offers_for(canon)]
            except ShoppingError as e:
                errors.append(_err(u, e))
                continue
            except Exception as e:                       # custom adapter bug: never leak its message
                errors.append(_err(u, e))
                continue
            offers += got
            if record and self.cfg.history_enabled:
                if self.history.record(canon, PriceHistory.pick(got)):
                    recorded += 1
        return offers, errors, recorded

    def _sources(self, urls):
        return ", ".join(sorted({host_of(u) for u in urls if isinstance(u, str) and host_of(u)})) or "configured sources"

    # --- tools ------------------------------------------------------------------------------------------------
    def info(self):
        self._require()
        c = self.cfg
        return {"read_only": True, "purchasing": "not supported", "enabled": True,
                "allowed_domains": sorted(c.allowed_domains), "adapters": ["html_jsonld"] + [a.name for a in self.adapters],
                "robots_txt": "always honored", "user_agent": c.user_agent, "min_interval_seconds": c.min_interval,
                "max_response_bytes": c.max_response_bytes, "history_enabled": c.history_enabled,
                "history_storage": "local file" if c.history_path != ":memory:" else "memory only",
                "cookies": "never stored", "accounts": "none"}

    def fetch_product(self, url, record=True):
        self._require()
        canon = validate_url(url, self.cfg)
        offers = [self._clean(o) for o in self._offers_for(canon)]
        stored = False
        if record is True and self.cfg.history_enabled:
            stored = self.history.record(canon, PriceHistory.pick(offers))
        return wrap(host_of(canon), url=canon, offers=[o.to_dict() for o in offers], recorded_to_local_history=stored)

    def compare(self, urls, record=True):
        self._require()
        offers, errors, recorded = self._gather(urls, record is True)
        cmp = compare_offers(offers)
        groups = [{"currency": g["currency"], "count": g["count"], "min": g["min"], "max": g["max"], "median": g["median"],
                   "spread_pct": g["spread_pct"], "best": g["best"].to_dict() if g["best"] else None,
                   "ranking": [dict(r["offer"].to_dict(), flags=r["flags"], vs_best_pct=r["vs_best_pct"]) for r in g["rows"]]}
                  for g in cmp["groups"]]
        return wrap(self._sources(urls), comparison=groups, skipped_no_currency=cmp["no_currency"], errors=errors,
                    recorded_observations=recorded,
                    caveats=["listed prices only (no shipping/tax/fees)", "same-currency comparison only"])

    def research(self, query, urls=(), use_api_sources=True, record=True):
        self._require()
        q = clean_text(query, 200)
        if not q:
            raise ValueError("query is required")
        offers, errors, recorded = self._gather(list(urls or ()), record is True)
        if use_api_sources:
            for a in self.adapters:
                try:
                    got = a.search(q, 10)
                except Unsupported:
                    continue
                except Exception as e:
                    errors.append(_err(None, e))
                    continue
                for o in list(got)[:self.cfg.max_offers_per_page]:
                    if isinstance(o, Offer):
                        o.source = o.source or a.name
                        offers.append(self._clean(o))
        checks = {}
        if self.cfg.history_enabled and urls:
            for u in list(urls)[:self.cfg.max_urls_per_call]:
                try:
                    checks[validate_url(u, self.cfg)] = self.history.check_drop(validate_url(u, self.cfg))
                except (ShoppingError, InvalidUrl):
                    continue
        s = build_summary(q, offers, errors, checks, now=self.clock())
        s["recorded_observations"] = recorded
        return wrap(self._sources(urls), summary=s)

    def price_history(self, url, limit=100):
        self._require()
        canon = validate_url(url, self.cfg)
        h = self._need_history()
        return {"url": canon, "stats": h.stats(canon), "observations": h.observations(canon, limit)}

    def check_price_drop(self, url, min_drop_percent=5.0, min_drop_amount=None, target_price=None, window_days=30,
                         refresh=True):
        self._require()
        canon = validate_url(url, self.cfg)
        h = self._need_history()
        for name, v in (("min_drop_percent", min_drop_percent), ("min_drop_amount", min_drop_amount),
                        ("target_price", target_price)):
            if v is not None:
                try:
                    if isinstance(v, bool) or Decimal(str(v)) < 0:
                        raise ValueError
                except (InvalidOperation, ValueError):
                    raise ValueError("%s must be a non-negative number" % name) from None
        refresh_error = None
        if refresh is True:
            try:
                self.fetch_product(canon, record=True)
            except ShoppingError as e:
                refresh_error = _err(canon, e)
        res = h.check_drop(canon, min_drop_percent, min_drop_amount, target_price, window_days)
        res["url"] = canon
        res["refresh_error"] = refresh_error
        res["note"] = "based only on this machine's own observations; the page's 'was' price is not used"
        return res

    def forget_history(self, url=None, all=False, confirm=False):
        self._require()
        h = self._need_history()
        if url is not None:
            return {"deleted": h.forget(validate_url(url, self.cfg))}
        if all is not True:
            raise ValueError("pass url, or all=true")
        if confirm is not True:
            raise ConfirmationRequired("deleting ALL local price history needs confirm=true")
        return {"deleted": h.forget(None)}
