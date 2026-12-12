# Batch 07 cumulative backend integration

Base ac6f6a2, branch feat/codex-batch07-integration, isolated SSD checkout
/run/media/gypsy/frr/tara-build/codex-batch07-integration. Lead and contributor
worktrees are untouched. No push, merge, service installation or permission change.
This is a development checkpoint; release HOLD remains in effect.

## Port and conflict resolution

Ported 34f1428, f22fe5b, 78ab8e0, 991f33f, ad43187 and b2cf7df in order.
Do not apply their older standalone worker/benchmark branches again.

- docs/Progress.md: retained both the lead's newer milestones and backend history.
- runs.rs: retained latest local MCP policy guards at proposal/approval/dispatch;
  kept both regression groups once each. Added transactionally reserved leases,
  unknown-aware serialization, fenced completion and expiry reconciliation.
- storage.rs: preserved the lead's exact 66-component core schema catalog and all
  document/structured/formula/geometry/calendar APIs. Separate backend readiness
  checks do not replace that catalog. Additive tables migrate after their parents.
- lib.rs: registered existing connector capability/scope/policy modules once;
  retained all lead modules, scenes and existing CLI behavior.
- app.rs: kept lead state and artifact/calendar logic, adding backend state,
  stream heartbeat/cancel/recovery hooks and foreground reuse of existing engines.
- UI edits add Rune Kit cards/buttons to existing Approvals, Goals/procedures
  and Connectors; existing public GitHub adapter is unchanged.

## Secure Computer

Dedicated credential at the already authorized private SSD path is reused through
TARA_NATIVE_AUTH_FILE. Private-file validation passed without emitting its value.
Native requests bind action/owner/request IDs to exact fixture-only receipts.
Contexts, owner handles, takeover, 640x360 bounded frames, stale-frame rejection,
uncertainty quarantine and cleanup use the existing isolated session manager.
Only a fixed inert fixture click is exposed; arbitrary real-site input is absent.

17 Node auth/transport/session tests passed. Actual Chromium acceptance remains
blocked by Docker access: current groups lack the socket's docker group and the
existing no-new-privileges restriction blocks sudo. No bypass was attempted.
Real sites, uploads and submission remain disabled until genuine sandbox, egress,
redirect and subresource tests pass from a normally authorized host session.

## Durable runtime and recurrence

Claims, exact approvals, context/owner/policy/pause fences and worker reservation
share the existing run transaction. Heartbeats preserve ownership and pause checks
while avoiding SQLite writes on every native frame (renewal at ten-second cadence,
30-second lease, original five-minute hard deadline). Expiry/cancel reconciliation
runs even while dispatch is paused. Unknown work retains capacity and agent/tool
serialization until an exact owner stop acknowledgement with evidence reconciles
capacity. Native controls preserve the unknown run and never requeue it.

Pinned cached Jiff 0.2.24 uses only installed /usr/share/zoneinfo TZif data (observed
2026f). No tzdata/network download. The preview records each exact UTC instant,
civil label and TZif fingerprint; save rechecks the complete preview. Explicit
Reject/Skip/ShiftForward gap policy and Reject/Earlier/Later fold policy are
required. Finite daily/weekly-style intervals (every_days 1–366), count 1–50,
and a 366-day future horizon bound generation. No monthly/cron/infinite recurrence
is claimed. Existing fixed-offset calendar workflows remain intact.

Runtime timezone and local briefing producers use independent IMMEDIATE transactions,
without incrementing the native snapshot revision. Two-connection tests verify
exclusive occurrence creation and preservation of unrelated native edits.

Durable recurrence/occurrence tables retain next_due and original preview. Missed
instants coalesce; one proposal is generated per tick. Every task occurrence is
an ordinary awaiting-approval run. A prior non-completed outcome blocks progression;
unknown is never replayed. Schedule completion describes proposal generation,
not successful task execution. Pause/resume/cancel require exact saved snapshots.

Foreground supervisor (no installed service):

```
STILLROOM_DB_PATH=/absolute/existing/workspace.sqlite \
  cargo run --locked --offline -- --foreground-worker --seconds 60
```

Default is proposal-only. --execute-approved explicitly enables the existing
approved run engine, including official provider authorization and registered
tool executors. --once permits one bounded pass. Budget is 1–3600 seconds; invalid
input fails closed. At budget exhaustion, in-flight work stops cooperatively and
uncertainty is retained. Existing local briefings use the selected agent's current
calendar behavior; no external delivery or unattended daemon is installed.

## SkillLens native workflow

Goals/procedures offers Create controlled case pairs for an exact skill revision.
Owner enters exact case JSON/source and rubric, previews them, then creates separate
ordinary baseline/skill proposals. Each arm has its own explicit approval button.
Exact input/source IDs, provider/context parity, immutable skill body/revision,
actual run references and output hashes are retained. Changed rubric invalidates
its preview. Case parsing rejects unknown fields.

Scoring requires owner-entered basis points, independent reviewer identity and
supplied review evidence. A separate preview/save binds the actual output/rubric
hash. Local owner attests reviewer identity; no external reviewer authentication
or model-generated scores are claimed. Missing, failed, unknown and unreviewed
outcomes never become zero scores. Synthetic scores in tests are fixtures only.

Activation is separately previewed/applied. At least three complete independently
scored pairs, nonnegative mean improvement and zero losses are displayed as policy.
Actual supplied scores are converted deterministically into the existing evaluation
format; a provenance table binds the existing selection event to its benchmark.
Existing preferred revision restore/deactivate controls provide reviewed rollback.
No skill auto-promotes, executes, or gains tools; preference remains explicit reuse.

## Authenticated connectors

Connectors now has native public client registration, owner consent, device-code
presentation, normal system-browser handoff, bounded polling/cancellation, separate
identity read preview/approval/execution and exact local revocation. Changing the
reviewed client invalidates consent. Grant metadata is not a connected status;
only an actual verified official API projection populates identity. Expiry and
revocation clear transient identity. No live account was accessed during testing.

The inherited immediate grant-to-bots foreign key conflicted with the application's
snapshot replacement of bot rows. A row-preserving transactional migration rebuilds
the grant/review relationship with stable owner IDs; foreign_keys stays enabled.
Ownership is checked at authorization boundaries. Tests cover inherited history,
foreign-key integrity and a real native snapshot save after grant creation.

GitHub requires an owner-registered OAuth App with device flow enabled. No-scope
OAuth permits only the fixed reviewed public identity operation; broader scopes
are refused. Tokens remain private transient zeroizing types, separate from ChatGPT
and browser credentials. Local revocation is durable; remote revocation uses the
owner's normal GitHub application settings. No automatic token refresh is enabled.

No GitHub/Google/Slack registered configuration was present in the environment.
Google Gmail metadata, owned/primary Calendar events read-only, Drive metadata read-only and
Slack OIDC identity contracts specify official endpoints and minimal scopes,
expiry/revocation validation and a separate secret-vault interface. Google requires
native PKCE/loopback registration; Slack requires an approved confidential token
broker and OIDC verification. These contracts are not an enabled Google/Slack
connection or a concrete provider vault implementation. Configuration, consent,
secure provider-specific token exchange/storage and live acceptance remain gated.
No placeholder access token or fake connection status is created.

Verified official contract references:
- https://developers.google.com/identity/protocols/oauth2/native-app
- https://developers.google.com/workspace/gmail/api/auth/scopes
- https://developers.google.com/workspace/calendar/api/auth
- https://developers.google.com/workspace/drive/api/guides/api-specific-auth
- https://docs.slack.dev/authentication/sign-in-with-slack/

## Synthetic ATS

Approvals exposes existing job drafts for synthetic field review. Displayed values
come from exact candidate facts; the Experience value must already be the exact
fixture option 'three', never inferred years. Owner confirms displayed fields and
selected original resume, previews the manifest, separately proposes/approves it,
and consumes it once in local validation. Hashes bind original PDF/DOCX bytes,
detection run, source observation, owner, draft/candidate/resume revisions and
exact destination. Receipts are explicitly local validation with external_submission
false. No original bytes are uploaded or sent to a model by this path.
Actual field detection requires the separately approved bundled browser fixture;
its real browser acceptance remains behind the Docker blocker. Broader ATS,
Wellfound automation, upload and real submission are not enabled.

## Verification and evidence

Secondary SSD evidence: /run/media/gypsy/frr/tara-build/evidence/batch07-20261212.
All Cargo artifacts use the existing target-integration directory; TMPDIR is on SSD.

- Full locked offline tests: 387 passed, 3 ignored. Two ignores pre-existed; the
  third is the explicit baseline-database test, which was separately run and passed.
- That test uses a synthetic SQLite database created through the actual ac6f6a2
  application APIs, with documents, structured content, formulas, dashboard geometry,
  calendar records and MCP policy populated. Every pre-existing row is compared
  before/after migration; restart equality, schema version and foreign keys pass.
  No personal workspace database was read/copied. Fixture producer patch/log retained.
- Locked offline all-target check and fmt/diff checks passed.
- Node auth/transport/session tests 17 passed; actual private credential validation
  emitted only success status, no key material.
- Native Runtime pointer tests exercise case creation, one-arm approval, explicit
  scoring and consent controls against real Store state. Controlled activation,
  rollback, paused recovery and foreground supervisor tests use synthetic data.
- Foreground CLI proposal-only --once succeeded; invalid duration returned exit 2.
- Native GPU headless inspector hello/tree and revision-fenced consent click passed
  over the project-specific SSD socket. No OAuth request was initiated. Snapshot
  new backend labels were visually inspected; light-theme contrast/labels corrected.
  Initial capture-path/overwrite refusals were respected, using fresh in-workspace
  output paths. An initial unsupported 'press' action was replaced by documented
  'click'; a stale revision was refreshed before retry. No settings were weakened.

Native screenshot: target/captures/batch07-connectors-reviewed.png (ignored, SSD).
Trees/action receipts are in evidence. These are synthetic native controls, not
browser sandbox verification, live OAuth acceptance, full ATS submission evidence,
office-suite visual QA or independent release certification.
