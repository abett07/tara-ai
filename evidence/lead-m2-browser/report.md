# P0 M2 — Browser Agent (synthetic acceptance)

Status: **Partial, not live browser acceptance.** Synthetic isolated sessions,
structured observation and reviewed action policy are implemented and tested.
Live external navigation, enforced Chromium/AppArmor confinement, real egress
mediation and native input remain owner-gated blockers.

## Delivered

- `src/browser_agent.rs`: default-deny exact-origin HTTPS egress policy,
  bounded sessions (owner/agent/generation/expiry), verified structured
  observations with SHA-256 digests, one-use reviewed action claims with
  observation-digest staleness fences, takeover/pause/close transitions and
  fresh post-action result binding. Unit tests cover denial of HTTP, non-443
  ports, queries/fragments/credentials, IP literals, numeric aliases,
  localhost, `.local`, single-label and internal hosts, plus redirect-policy
  revalidation by exact origin.
- `src/desktop_live.rs`: authenticated native `observe` and `navigate` actions
  against the existing fixture transport. Navigation only selects the in-memory
  `synthetic:start` / `synthetic:article` pages; results are parsed, shape
  checked and digest verified before display.
- `tools/browser/sessions.mjs`: structured observation (title, bounded text,
  HTTPS links, revision, time, digest) and synthetic page navigation. The
  browser context stays JavaScript-disabled, offline, service-worker blocked,
  storage-isolated and route-aborted to `blockedbyclient`.
- `tools/browser/native-auth.mjs` / `native-transport.mjs`: exact action
  allowlists for `observe`/`navigate`, bounded target enum, request-id
  consumption and redacted receipts. Tests cover replay/refusal and receipt
  binding.
- Computer dialog: Observe page, Open synthetic article, Return to start, and a
  structured observation card plus a default-deny egress explanation.

## Evidence

- `gate-status.txt`: fmt/check/node/full/qa exit codes.
- `full.log`: 1207 passed, 0 failed, 7 ignored.
- `node.log`: 15 passed.
- `qa.log`: 40 headless renders, 0 failures, 0 duplicate key scenes.
- `check.log`, `fmt.log`.

The baseline test `local_event_trigger::tests::mismatched_link_and_tampered_card_deny_without_changes_history_stays_historical`
overflows the default 2 MiB test-thread stack on base `a5cf91a` (reproduced in
`lead-integration` without this lane), so the full-suite gate uses
`RUST_MIN_STACK=8388608`. This is a pre-existing debug-build stack requirement,
not an M2 change.

`scripts/qa-frontend.py` read `x['scope']` from control records that only expose
`key`; the key-mapping bug was fixed and the quick render gate now exits 0. No
assertion was relaxed.

## Blockers / not claimed

- No public navigation, DNS, TLS, packet, redirect or subresource acceptance.
- No installed AppArmor profile or Chromium sandbox enforcement.
- No reviewed native input/type dispatch (`Action::Type` is policy-only).
- No live takeover/resume semantic acceptance; existing fixture takeover remains.
- No credential custody or provider authentication was added.
- No physical/independent visual QA.
