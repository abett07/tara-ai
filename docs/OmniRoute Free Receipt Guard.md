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
