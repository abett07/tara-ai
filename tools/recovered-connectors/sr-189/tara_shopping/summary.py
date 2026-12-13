"""Research summary: every figure is tied to a numbered source URL. Text is built from cleaned, capped fields only."""
import time

from .compare import compare_offers
from .sanitize import clean_text

CAVEATS = [
    "Listed page prices only: shipping, tax, fees and membership or coupon prices are NOT included.",
    "Prices and stock were read from product pages (or API stubs) at the fetch time shown and may have changed; "
    "confirm on the seller's site before relying on them.",
    "Seller names, ratings and titles come from the pages themselves (untrusted, self-reported).",
    "Only offers with an explicit currency are compared; there is no currency conversion.",
]


def build_summary(query, offers, errors=(), history_checks=None, now=None):
    """Return a JSON-friendly dict with ranking, stats, citations, caveats and a plain-text rendering."""
    cmp = compare_offers(offers)
    cites, idx = [], {}

    def cite(o):
        key = o.source_url or o.url or "adapter:%s" % (o.source or "unknown")
        if key not in idx:
            cites.append({"n": len(cites) + 1, "url": key, "seller": o.seller, "fetched_at": o.fetched_at,
                          "source": o.source})
            idx[key] = len(cites)
        return idx[key]

    groups, lines = [], []
    head = "Research: %s" % (clean_text(query, 120) or "(no query)")
    lines.append(head)
    for g in cmp["groups"]:
        rows = []
        for r in g["rows"]:
            o = r["offer"]
            rows.append({"cite": cite(o), "title": o.title, "seller": o.seller, "price": o.price, "currency": o.currency,
                         "availability": o.availability, "condition": o.condition, "rating": o.rating,
                         "rating_count": o.rating_count, "vs_best_pct": r["vs_best_pct"], "flags": r["flags"]})
        best = g["best"]
        groups.append({"currency": g["currency"], "count": g["count"], "min": g["min"], "max": g["max"],
                       "median": g["median"], "spread_pct": g["spread_pct"], "best_cite": cite(best) if best else None,
                       "rows": rows})
        if best:
            lines.append("Lowest available listed price (%s): %s %s from %s [%d]" % (
                g["currency"], best.price, best.currency, best.seller or "unknown seller", cite(best)))
        else:
            lines.append("No in-stock offer found in %s." % g["currency"])
        lines.append("  %d offers; min %s, median %s, max %s (spread %s%%)." % (
            g["count"], g["min"], g["median"], g["max"], g["spread_pct"]))
        for r in rows:
            lines.append("  - %s %s | %s | %s%s [%d]" % (r["price"], r["currency"], r["seller"] or "?", r["availability"],
                                                       (" | " + ", ".join(r["flags"])) if r["flags"] else "", r["cite"]))
    if not cmp["groups"]:
        lines.append("No comparable priced offers were found.")
    if cmp["no_currency"]:
        lines.append("%d offer(s) skipped: price had no explicit currency." % cmp["no_currency"])
    errs = [{"url": e.get("url"), "code": e.get("code"), "message": e.get("message")} for e in errors]
    for e in errs:
        lines.append("Could not read %s (%s)." % (e["url"], e["code"]))
    lines.append("Sources:")
    for c in cites:
        lines.append("  [%d] %s" % (c["n"], c["url"]))
    caveats = list(CAVEATS)
    return {"query": clean_text(query, 120), "generated_at": int(time.time() if now is None else now),
            "groups": groups, "skipped_no_currency": cmp["no_currency"], "errors": errs, "citations": cites,
            "history": history_checks or {}, "caveats": caveats, "text": "\n".join(lines + ["Caveats:"] + ["  * " + c for c in caveats])}
