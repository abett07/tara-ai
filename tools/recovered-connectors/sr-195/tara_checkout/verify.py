"""Price re-verification right before apply. A PriceVerifier is any callable(item, order) -> Observation (read-only).
ShoppingPriceVerifier adapts tara_shopping.ShoppingTools (duck-typed: fetch_product(url, record=False))."""
from decimal import Decimal

from .config import to_money
from .errors import PriceMismatch


class Observation:
    def __init__(self, unit_price, currency, available, seller=None):
        self.unit_price, self.currency, self.available, self.seller = unit_price, currency, bool(available), seller


class ShoppingPriceVerifier:
    """Re-reads the item page with tara_shopping (GET only, allow-list and robots.txt apply) and picks the offer.
    Ambiguous pages (several different prices for the matching seller) fail closed. Result shape is UNVERIFIED
    against real retailer pages."""

    def __init__(self, shopping_tools):
        self.tools = shopping_tools

    def __call__(self, item, order):
        res = self.tools.fetch_product(item.url, record=False)
        offers = [o for o in (res.get("offers") or []) if o.get("price") and o.get("currency")]
        offers = [o for o in offers if o.get("condition") in (None, "new", "unknown")]
        if item.seller:
            offers = [o for o in offers if (o.get("seller") or "").lower() == item.seller.lower()]
        if not offers:
            raise PriceMismatch("no matching offer found on the page")
        prices = {(o["price"], o["currency"]) for o in offers if o.get("availability") in ("in_stock", "limited")} or \
                 {(o["price"], o["currency"]) for o in offers}
        if len(prices) != 1:
            raise PriceMismatch("page shows several different prices; cannot verify")
        price, cur = next(iter(prices))
        avail = any(o.get("availability") in ("in_stock", "limited") for o in offers)
        return Observation(Decimal(price), cur, avail, offers[0].get("seller"))


def verify_order(order, verifier, tolerance=Decimal(0)):
    """Raise PriceMismatch (message lists WHICH items, never page text) unless every line still matches.
    Tax and shipping cannot be re-verified from a product page: they stay as drafted (reported as a caveat)."""
    problems = []
    for n, item in enumerate(order.items, 1):
        try:
            obs = verifier(item, order)
        except PriceMismatch as e:
            problems.append("item %d: %s" % (n, e))
            continue
        except Exception as e:
            problems.append("item %d: could not be re-verified (%s)" % (n, type(e).__name__))
            continue
        if not isinstance(obs, Observation):
            problems.append("item %d: verifier returned an invalid result" % n)
        elif obs.currency != order.currency:
            problems.append("item %d: currency is now %s" % (n, obs.currency))
        elif not obs.available:
            problems.append("item %d: no longer available" % n)
        elif abs(obs.unit_price - item.unit_price) > item.unit_price * tolerance:
            problems.append("item %d: price is now %s (drafted %s)" % (n, obs.unit_price, item.unit_price))
        elif item.seller and obs.seller and obs.seller.lower() != item.seller.lower():
            problems.append("item %d: seller changed" % n)
    if problems:
        raise PriceMismatch("price re-verification failed: " + "; ".join(problems) + ". Create a new draft.")
    return {"verified_items": len(order.items), "caveat": "tax and shipping are not re-verified"}
