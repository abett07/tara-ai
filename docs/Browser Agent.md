# Browser Agent — default deny, reviewed sessions, structured observations

Status: local implementation, synthetic acceptance only. Live external navigation,
enforcing AppArmor/Chromium confinement and real credential custody remain
owner-gated blockers. This is not a claim of browser-agent release acceptance.

## Existing seams reused

- `browser_reviewed_actions.rs`, `browser_action_receipt.rs`, `browser_takeover_review.rs`
  keep their fixture-only review/claim/evidence fences unchanged.
- `desktop_live.rs` owns the explicit foreground synthetic session transport.
- `tools/browser/sessions.mjs` owns one isolated browser context per agent.
- `tools/browser/native-transport.mjs` authenticates the native request and
  consumes request IDs before dispatch.
- `browser_agent.rs` adds the pure policy/session/review core for the next
  transport slice.

## Egress policy

`browser_agent::EgressPolicy` is deny-all when empty. A nonempty policy can hold
at most sixteen exact HTTPS origins. Authorization rejects:

- plain HTTP, explicit non-443 ports, queries, fragments and credentials;
- IP literals, alternate numeric IP spellings, `localhost`, single-label hosts,
  `.local` names and private/internal destinations;
- any origin not present in the exact allowlist.

The module does not resolve DNS or open a connection. A real network boundary
must still pin the resolved address per connection, reject non-global IPv4/IPv6,
revalidate every redirect hop and subresource, and deny bypass paths. The
existing Python boundary prototypes remain synthetic evidence, not an installed
enforcement claim.

## Session and review fences

- A session binds owner, agent, numeric session ID, generation, creation and
  expiry. The default lifetime is bounded to 30–3600 seconds.
- A session starts as `Connecting`; activation requires a verified structured
  observation.
- Agent action requires `Active` control. Human takeover, pause, close and expiry
  prevent agent review/claim.
- A review binds the exact session/generation and the observation digest at
  proposal time. A page change, takeover, pause, expiry or restart invalidates
  the review.
- Approval is a separate state from claim. A claim is one-use and consumed
  before dispatch; an unknown outcome is never retried.
- Post-action evidence must be fresh, after the claim, digest-verified and bound
  to the same claim. A matching request or a screenshot is not proof.

## Synthetic navigation and observation

The native viewer now exposes `observe`, `navigate` and bounded structured
results. Navigation only selects an in-memory synthetic page
(`synthetic:start` or `synthetic:article`); it cannot accept an arbitrary URL.
The observation contains URL, title, bounded text, up to fifty HTTPS links,
revision, observation time and a SHA-256 digest. The page remains `about:blank`.

The browser context is created with JavaScript disabled, network offline,
service workers blocked, downloads disabled, fresh storage state and all routes
aborted. No model context receives cookies, tokens or provider credentials.

## Deliberate limitations

- No real public navigation, DNS, TLS, packet-level or Chromium sandbox
  acceptance is claimed.
- No installed AppArmor profile was loaded or relaxed.
- `browser_agent::EgressPolicy` is not yet wired to an enforcing egress
  mediator; it is a reviewed policy core plus synthetic UI path.
- Human takeover uses the existing fixture-only session controls. The separate
  semantic takeover/resume contract remains blocked by its existing manifest,
  claim-ledger and enforcement prerequisites.
- Existing synthetic review modules still lock the fixture URL to `about:blank`
  and scripts off. Do not weaken those invariants to make a demo pass.

## Verification

- Rust: `browser_agent` unit tests cover default-deny egress, internal/alias
  denial, observation digest/bounds, review expiry/staleness, one-use claims,
  controller transitions and fresh-result binding.
- Node: `sessions.test.mjs` covers structured observation, synthetic navigation,
  controller gates and bounded links; `native-transport.test.mjs` covers
  authenticated observe/navigate dispatch and receipt binding.
- Native: `scripts/qa-frontend.py --quick` includes the Computer scene with the
  new observation controls. Physical and live acceptance remain pending.
