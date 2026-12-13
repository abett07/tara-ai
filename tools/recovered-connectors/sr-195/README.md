# tara_checkout - T.A.R.A. SR-195 (ASSUMED scope): approval-gated checkout

!! ASSUMPTION !! The exact text of SR-195 is not known (the repo is unreadable and no mailbox message defined it). Muse's wording
is only "195 checkout"; our ranking said "money, irreversible; keep approval-gated, last". Scope assumed here: a checkout/purchase
GATE that sits after the read-only shopping research package (tara_shopping, SR-189). Muse: please map this to the real SR-195
text and tell me what to change. No other requirement ID is claimed.

Python 3.9+, stdlib only, no network code at all, no telemetry. Off by default. 96 mocked unittest tests (also under python3 -W error):
python3 -m unittest discover -s tests -t .

## What it does
1. Draft: create_draft() builds a LOCAL order: merchant, line items (title, URL, qty, unit price, seller, sku), tax, shipping,
   total (computed; a caller total must match), currency, return policy, source URL, idempotency key, payment_ref. Nothing is bought.
   The order hash (sha256) covers all of it, including the total.
2. Re-verify prices right before apply: a PriceVerifier re-reads every item (ShoppingPriceVerifier uses tara_shopping,
   GET only). Price must equal the draft (tolerance default 0, max 2%), same currency, in stock, same seller. Any doubt = refuse.
   No verifier = no purchase. Tax/shipping cannot be re-verified from a product page; this is reported as a caveat.
3. Approval: the approver must return the literal True. The reference ApprovalGate token is bound to order id + order hash +
   total + action, expires after 600 s (hard cap), is single use, and a mismatching attempt does not consume it. The model can
   only pass a token back; only a human-facing UI calls grant().
4. Atomic reserve: in one SQLite IMMEDIATE transaction the limits are re-checked (per order, daily, monthly; per currency;
   UTC windows) and the order moves draft -> charging. Races cannot double spend; two applies cannot both charge.
5. One payment attempt through the injected PaymentProvider. Outcomes: succeeded (needs a provider reference), declined/not
   charged -> "failed" (final), anything uncertain (timeout, exception, malformed result, "unknown", success without a
   reference, crash mid-payment) -> "unknown": NEVER retried automatically, spend stays reserved, and only reconcile()
   (needs an approval for action "reconcile", after a human checked the merchant/bank) can resolve it.
6. Receipt + local order log (SQLite, chmod 600): states, redacted event trail, receipts. Apply on a succeeded order returns the
   stored receipt and does not charge again. The same idempotency key with the same content returns the same order; with
   different content raises DuplicateOrder. Default keys are random, so only a caller-supplied key makes a repeat safe.

## Safety model
- enabled AND writes_enabled must be literal True; merchant allow-list required (d allows d and *.d); every item URL and the
  source URL must be https on the merchant's domain; a currency with no limits cannot be spent.
- Kill switch: engage() / the checkout_kill_switch tool, or simply create the kill file (kill_switch_path). Checked before
  verification and again right before the charge; fail-closed if the file cannot be examined. No tool can release it.
- Card data: the package has no field for it. payment_ref is an opaque label the provider resolves itself. Luhn-valid card
  numbers, CVV/CVC values and expiry strings are rejected in every input and masked ([CARD]) in logs, errors and stored notes.
  Tests scan the SQLite dump, every log line, results and the source for card-like patterns. Heuristic: a random 13-19 digit
  id can be Luhn-valid by chance (~10%) and would be rejected (ESTIMATE; fail-safe direction).
- Untrusted data: titles, URLs and policies are cleaned (control/bidi chars stripped, capped), tool results are wrapped
  {"untrusted": true, "notice": ...}. Errors are redacted (secrets, e-mail, URL queries, card data). No telemetry.
- Logger "tara_checkout" has a NullHandler; install_log_redaction() adds a redacting filter. Item text is never logged.

## PaymentProvider (inject your own; none ships)
charge(PaymentRequest) -> PaymentResult(status, provider_ref). Raise NotCharged / ProviderDeclined / ProviderRateLimited(retry_after)
ONLY when certain no money moved; every other exception is treated as UNKNOWN. Honour request.idempotency_key. MockPaymentProvider
(scripted outcomes, dedupes by key) is for tests. Options worth evaluating, ALL UNVERIFIED by me (no live check was made): a
tokenized card processor with idempotency keys (e.g. Stripe PaymentIntents with a saved PaymentMethod); single-use or
merchant-locked virtual cards (e.g. Stripe Issuing, Privacy.com) so the agent never holds a real card; wallet tokens (Apple/Google
Pay) need a human present. Big open question: there is no generic API to place an order at an arbitrary retailer; a PaymentProvider
only charges money, and fulfilment at a merchant needs that merchant's own order API/checkout flow (not built).

## Wire into T.A.R.A.
cfg = CheckoutConfig(enabled=True, writes_enabled=True, merchants=["shop.example"], limits={"USD": {"per_order": "100", "daily": "200", "monthly": "500"}}, db_path="/path/orders.db", kill_switch_path="/path/checkout.kill")
svc = CheckoutService(cfg, provider=MyProvider(), verifier=ShoppingPriceVerifier(shopping_tools), approver=gate)
reg = build_tool_registry(CheckoutTools(svc)); result = call_tool(reg, "checkout_create_order_draft", {...})
Tools: checkout_info, create_order_draft, preview_order, apply_order, discard_draft, list_orders, order_log, get_receipt,
reconcile_order, kill_switch. Show the user the exact preview (items, total, merchant, return policy) in your UI, then grant().

## Open issues (unverified / not built)
- No real provider, no merchant order API, never run against a real shop or processor; tara_shopping result shape assumed.
- Approval tokens are in memory (lost on restart: a new approval is needed). Not wired to SR-189 caches, G2 routines or G1.
- Order DB is unencrypted (chmod 600 only). Daily/monthly windows are UTC. Totals are as drafted; tax/shipping not re-verified.
- No refunds/cancellations/returns flow, no multi-currency conversion, no shipping address or user identity handling.
- A crash between the provider call and the DB update leaves "unknown" (by design, needs manual reconcile).
