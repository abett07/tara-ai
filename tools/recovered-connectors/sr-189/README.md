# tara_shopping - T.A.R.A. SR-189 shopping research (ASSUMED scope)

**ASSUMPTION.** The exact text of SR-189 was not available (repo unreadable; no mailbox message defined it). I only know the
ranking entry "SR-189 shopping research", grouped as read-only commerce. I assumed: read-only product research - read product
info from allow-listed sources, normalize offers, compare across sources, keep local price history with price-drop checks, and
produce a research summary with cited source URLs. Muse: please map this to the real SR-189 text and tell me what to change.

**NO PURCHASING.** There is no buying, cart, checkout, order, payment, sign-in, account or form-submission code, and no
tool for it (checkout is a separate item in the ranking). Only GET requests are ever made. A test scans the package for this.

Stdlib only (urllib, html.parser, json, sqlite3, urllib.robotparser). Python >= 3.9. No network in tests.

## Quick start

    from tara_shopping import ShoppingConfig, ShoppingTools, build_tool_registry, call_tool
    cfg = ShoppingConfig(enabled=True, allowed_domains=["shop.example.com"], history_path="/home/me/.tara/prices.db")
    tools = ShoppingTools(cfg)
    reg = build_tool_registry(tools)
    call_tool(reg, "shopping_compare", {"urls": ["https://shop.example.com/p/1", "https://www.shop.example.com/p/2"]})

## Tools (all read-only; results wrapped as untrusted)

shopping_info, shopping_fetch_product, shopping_compare, shopping_research (pages + API adapters, cited),
shopping_price_history, shopping_check_price_drop (optional refresh), shopping_forget_history (all needs confirm=true).

## Design

- Off by default (enabled must be literally True). allowed_domains is required: d allows d and *.d, not lookalikes.
- URLs: https only, no userinfo, port 443 only, no IP-literal hosts, tracking parameters and fragments removed.
- Fetcher: robots.txt always honored (cannot be disabled; unreachable/403/5xx means disallow), per-host spacing (min 2 s,
  or Crawl-delay up to 30 s), Retry-After honored (waits at most 30 s, else RateLimited with the value), 5xx retries with
  backoff, size cap (default 1.5 MB), identity encoding, content-type allow-list, redirects re-checked against the allow-list
  and robots on every hop, short in-memory cache. Honest User-Agent. No cookie jar, no Authorization header, no Referer.
- Extraction: JSON-LD (Product, ProductGroup variants, Offer, AggregateOffer, @graph, @id refs, priceSpecification without
  list prices) then OpenGraph product meta. Only short fields are kept (title, seller, brand, price, currency, availability,
  condition, rating, sku/gtin). No descriptions or review text. Text is cleaned of control/bidi characters and capped.
  Currency is never guessed from a symbol; offers without an ISO currency are not compared.
- Compare: grouped per currency (no FX), available first, best = cheapest available new/unknown-condition offer.
  Flags: used/refurbished, range low-end, unavailable, suspiciously low (heuristic ESTIMATE: under half the median, 3+ offers).
- History (SQLite, chmod 600, local only): page hash, URL, title, seller, price, currency, availability, time. Dedupe,
  retention (365 d), row cap. Price-drop uses only our own observations (a page's "was" price is never trusted).
- Summary: numbered citations (source URL + fetch time) for every figure, caveats (listed prices only, no shipping/tax).
- Adapters: SourceAdapter interface; HtmlProductAdapter (generic); OfficialApiAdapter is a STUB (no keys, nothing called).

## Privacy

No accounts, analytics or telemetry. History stays in the local file (or memory). Logs and errors drop URL queries, tokens
and e-mails. forget_history deletes data.

## Limits / open issues (not verified live)

- Real retailer markup was never fetched; only fixtures. Microdata/RDFa and JavaScript-rendered pages are not supported.
- Allow-list is by host name; resolved IPs are not checked (DNS rebinding is not handled).
- Site terms of service cannot be checked by code: the owner chooses the allow-list.
- Throttle and cache are per process. History rows (URLs, titles) are not encrypted at rest.
- Not wired to the G2 routines (a scheduled price watch would call shopping_check_price_drop) or to notifications.

## Tests

    python3 -m unittest discover -s tests -t .
