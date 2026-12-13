"""Test helpers: fake transport (no network), fake clock and HTML/JSON-LD fixtures. No real sites are involved."""
import json

from tara_shopping import ShoppingConfig, ShoppingTools

A = "alpha-shop.example"
B = "beta-store.example"


class Clock:
    def __init__(self, t=1000000.0):
        self.t = t

    def __call__(self):
        return self.t

    def sleep(self, s):
        self.t += s


class FakeTransport:
    """routes: url -> (status, headers, body) | list of those (consumed in order, last repeats) | Exception |
    callable(call). robots.txt answers 404 unless routed."""

    def __init__(self, routes=None, clock=None):
        self.routes, self.calls, self.clock = dict(routes or {}), [], clock

    def __call__(self, method, url, headers, timeout, max_bytes):
        self.calls.append({"method": method, "url": url, "headers": dict(headers), "max_bytes": max_bytes,
                           "t": self.clock() if self.clock else None})
        item = self.routes.get(url)
        if item is None and url.endswith("/robots.txt"):
            item = (404, {}, b"")
        if item is None:
            raise AssertionError("unexpected request " + url)
        if isinstance(item, list):
            cur = item.pop(0) if len(item) > 1 else item[0]
        else:
            cur = item
        if isinstance(cur, Exception):
            raise cur
        if callable(cur):
            cur = cur(self.calls[-1])
        status, hdrs, body = cur
        if isinstance(body, str):
            body = body.encode("utf-8")
        return status, hdrs, body

    def product_calls(self):
        return [c for c in self.calls if not c["url"].endswith("/robots.txt")]


def page(body, status=200, ctype="text/html; charset=utf-8", headers=None):
    h = {"Content-Type": ctype}
    h.update(headers or {})
    return (status, h, body)


def ld(obj):
    return ("<html><head><title>x</title><script type=\"application/ld+json\">%s<" + "/script></head><body>hi</body></html>") % json.dumps(obj)


def product(name="Acme Widget", price="19.99", cur="USD", avail="https://schema.org/InStock", seller="Alpha Shop", **extra):
    p = {"@context": "https://schema.org", "@type": "Product", "name": name,
         "offers": {"@type": "Offer", "price": price, "priceCurrency": cur, "availability": avail,
                    "seller": {"@type": "Organization", "name": seller}}}
    p.update(extra)
    return p


def make(routes=None, **cfg):
    """Return (tools, transport, clock). Domains alpha-shop.example and beta-store.example are allowed."""
    clock = Clock()
    kw = dict(enabled=True, allowed_domains=[A, B], min_interval=2.0)
    kw.update(cfg)
    config = ShoppingConfig(**kw)
    tr = FakeTransport(routes, clock)
    tools = ShoppingTools(config, transport=tr, clock=clock, sleep=clock.sleep)
    return tools, tr, clock


def u(host, path="/p/1"):
    return "https://%s%s" % (host, path)
