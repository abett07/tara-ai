# OmniRoute Free Auto — Free-Tier Guard and Zero-Cost Receipt (I2)

Status: offline, fail-closed. No Groq/OmniRoute account, API key, catalog
fetch, network call, or live inference exists behind this slice, and the
generic provider endpoint still rejects OmniRoute Free Auto
(`auto:free` / port 20128) outright. Nothing here enables a provider.

## What is implemented (`src/i2_free_receipt.rs`)

- **Free catalog allowlist.** A caller-supplied, reviewed catalog of
  provider/model entries. Entries must be internally consistent (a `free`
  entry must price at exactly 0; a paid entry must price above 0),
  duplicate-free, and are bound by an order-independent SHA-256 catalog
  digest. The empty catalog is the justified default until a live free
  catalog is verified, and it denies everything.
- **Free-tier guard.** `FreeTierGuard::admit` requires key custody metadata
  (the key itself never enters the module), an exact allowlisted free
  model, a sane token estimate, and remaining request/token quota in the
  current window. Denials are terminal: `Fallback` has only a `None`
  variant, so there is no paid fallback path to take. Quota denials do not
  consume budget; clock regression is denied; windows roll over.
- **Zero-cost receipt verifier.** A receipt carries provider, model,
  request ID, prompt/completion/total tokens, `cost_microunits`, currency,
  billing plan, catalog digest, issue time, and a SHA-256 seal over
  length-prefixed canonical fields. Verification rejects, with distinct
  errors: unsupported schema, malformed fields, seal mismatch (any tamper),
  catalog-digest mismatch, unknown model, paid model, non-`free` plan,
  nonzero cost (even correctly resealed), token-total mismatch, and
  stale/future issue times. Receipt JSON parsing is strict: exact key set,
  integer-only numerics (`"0"` and `0.0` costs are malformed).
- **Mock is not live proof.** Fixtures are labeled
  `mock_fixture_not_live`; structural verification flags them
  `live_proof == false`, and `verify_live_zero_cost_receipt` rejects them.
  Only a `live_provider` receipt passing the live verifier may be cited as
  zero-cost evidence.

## Remaining external authority (exact)

1. Owner creates/uses a Groq Free-plan account and API key (custody outside
   source control) — not done here, by instruction.
2. Verify the live free-model catalog and rate/quota limits against that
   account; pin the reviewed catalog entries and digest.
3. Wire the guard into the OmniRoute/Groq dispatch path (replacing the
   current unconditional endpoint rejection only for the exact reviewed
   route) and seal receipts from provider-issued usage/billing fields.
4. One live free inference whose receipt passes
   `verify_live_zero_cost_receipt` with `cost_microunits == 0`, plus
   independent QA on the exact pin.

Until then I2 remains uncredited: P0 0/10, release HOLD.

## Receipt harness (I2-RECEIPT-0825, ready-to-run, credit 0)

`scripts/i2-groq-receipt-harness.py` (+ `scripts/test_i2_groq_receipt_harness.py`,
mock-transport tests only) is the ready-to-run proof path for when the owner
provisions a Groq Free-plan key. It creates no account/key and makes no
payment. Key custody: `GROQ_API_KEY` env or `--key-file` with mode 600
(group/other-readable refused); the key is never logged or written to evidence.

- **Routing assertion first** (before key read/network, mirrored in Rust
  `RoutingConfig::assert_no_paid_fallback`): provider exactly `groq`, base URL
  exactly `https://api.groq.com/openai/v1`, model an exact free catalog entry,
  any fallback provider/URL denied, `auto:free`/port 20128 rejected. Failure
  fails closed; there is no paid fallback path.
- **One exact completion** with `--live`: single POST, `max_tokens=16`,
  temperature 0, no stream, redirects refused. Evidence records request id,
  requested/returned model id, content, and usage prompt/completion/total
  tokens (arithmetic checked), plus `x-ratelimit-*` headers.
- **Zero-charge fields**: the Groq API returns no cost, plan, or payment-method
  field, so evidence marks them `NOT_RETURNED_BY_API` and requires a dashboard
  screenshot (plan shows Free, no payment method on file, usage/billing $0.00
  for the request date). A sealed `live_provider` I2 receipt
  (`cost_microunits=0`, `billing_plan=free`, catalog-digest bound, same seal
  encoding as this module, shared digest test vector) is emitted only with
  `--attest-dashboard`; without it the run records the completion as pending
  attestation at credit 0.
- **429 handling**: mocked 429 in tests proves exactly one call, terminal,
  no auto-retry, no fallback (exit 3, `Retry-After` captured). The live-safe
  probe design (`--probe-429-design`) deliberately does not burn quota to
  force a 429; a real 429 is terminal and any re-run is a new explicit
  operator invocation after `Retry-After`. Rust `classify_provider_status`
  encodes the same terminal/no-retry/no-fallback contract.

Exact run command once a key + reviewed catalog exist (dry-run first):

```bash
cd /run/media/gypsy/frr/tara-build/i2-receipt-0825
python3 scripts/i2-groq-receipt-harness.py --model <exact-free-model> \
  --catalog <reviewed-catalog.json> --key-file <mode600-key-file> \
  --out-dir /run/media/gypsy/frr/tara-build/evidence/i2-receipt-0825/live
# then, after dashboard screenshot verifies Free / no payment method / $0.00:
python3 scripts/i2-groq-receipt-harness.py --model <exact-free-model> \
  --catalog <reviewed-catalog.json> --key-file <mode600-key-file> \
  --live --attest-dashboard \
  --out-dir /run/media/gypsy/frr/tara-build/evidence/i2-receipt-0825/live
```

Until a live receipt passes `verify_live_zero_cost_receipt` plus independent
QA, I2 remains uncredited: P0 0/10, release HOLD, production untouched.
