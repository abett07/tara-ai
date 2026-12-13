"""Cross-source comparison. Only same-currency prices are compared (no FX conversion). Prices are LISTED prices:
they exclude shipping, tax, fees and membership discounts."""
from decimal import Decimal

from .models import AVAILABLE_STATES

OUTLIER_RATIO = Decimal("0.5")   # heuristic (an estimate, not a fact): below half the group's median looks suspicious


def _median(vals):
    s = sorted(vals)
    n = len(s)
    return s[n // 2] if n % 2 else (s[n // 2 - 1] + s[n // 2]) / 2


def _money(d):
    return format(d.quantize(Decimal("0.01")), "f")


def compare_offers(offers):
    """Group offers by currency and rank them. Returns {"groups": [...], "unpriced": n, "no_currency": n}.

    Ranking: available offers first (cheapest first), then the rest. "best" is the cheapest available offer whose
    condition is new/unknown when one exists, else the cheapest available offer, else None."""
    groups, no_cur = {}, 0
    for o in offers:
        if o.price is None:
            continue
        if not o.currency:
            no_cur += 1
            continue
        groups.setdefault(o.currency, []).append(o)
    out = []
    for cur in sorted(groups):
        items = groups[cur]
        prices = [Decimal(o.price) for o in items]
        med = _median(prices)
        ranked = sorted(items, key=lambda o: (o.availability not in AVAILABLE_STATES, Decimal(o.price)))
        avail = [o for o in ranked if o.availability in AVAILABLE_STATES]
        new_ok = [o for o in avail if o.condition in ("new", "unknown")]
        best = (new_ok or avail or [None])[0]
        lo, hi = min(prices), max(prices)
        rows = []
        for o in ranked:
            d = Decimal(o.price)
            flags = []
            if len(items) >= 3 and d < med * OUTLIER_RATIO:
                flags.append("suspiciously_low_vs_median (heuristic estimate)")
            if o.condition not in ("new", "unknown"):
                flags.append("condition_" + o.condition)
            if o.price_is_from:
                flags.append("price_is_low_end_of_range")
            if o.availability not in AVAILABLE_STATES:
                flags.append("not_available_now:" + o.availability)
            rows.append({"offer": o, "flags": flags,
                         "vs_best_pct": None if best is None else round(float((d - Decimal(best.price)) / Decimal(best.price) * 100), 1)})
        out.append({"currency": cur, "count": len(items), "min": _money(lo), "max": _money(hi), "median": _money(med),
                    "spread_pct": round(float((hi - lo) / lo * 100), 1) if lo else None,
                    "best": best, "rows": rows})
    return {"groups": out, "unpriced": sum(1 for o in offers if o.price is None), "no_currency": no_cur}
