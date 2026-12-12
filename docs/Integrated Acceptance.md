# Integrated core acceptance — 2026-12-11

**Release status: HOLD pending independent acceptance and remaining lifecycle checks.** Scoped reliability/integration and owner-authorized live model discovery, inference and process-restart recovery have passed. See the superseding live evidence below. This is not a production or complete requirements-parity claim.

## Source checkpoints

- Reliability: `5d218fe` on `fix/core-reliability`.
- Merge of Soul and scoped memory: `1a2f257`.
- Merge of personal goals, preferences, permissions and ordered durable plans: `4a19c54`.
- Final tested source, including mobile focus restoration and the updated exact-payload execution harness: `4829c11b01c486dbac707fb29dd7b342c785d225` on `integration/core-intelligence`.
- Final native executable SHA-256: `2d00d6e3de7f67d856f79dcb219aa399e59ae4c76ef59772e213f5b624f9501f` (`target/core-qa/tara-core-final`). This executable is a local ignored artifact, not committed.
- `main` and `origin/main` remain `e0ae41b26b815c8beda608abb01a1d9babd55bea`; no push. Avatar work remains excluded. No Codex or credential reuse. Existing private workspace and vault have not been used for tests.

## Repairs and integration evidence

| Independent finding / area | Implemented behavior | Local verification |
|---|---|---|
| IR-01/03 completion | SSE and JSON need affirmative successful completion; provider failed/incomplete events are known unsuccessful outcomes, connection uncertainty stays unknown. | Missing-terminal native replay: no stored successful assistant response for either incomplete format; two requests, no replay. Explicit 503 remains failed, Stop after dispatch unknown. |
| IR-04/05 SQLite | Current v10 schema opens without unnecessary migration writes; real startup failure displays a recovery screen and retries instead of substituting an editable workspace. Upgrade steps serialized in one immediate transaction. | Current-schema native writer-lock replay; blocked-upgrade regression and recovery; no private data replacement. |
| IR-06 orphan approvals | Deleting conversation cancels pending awaiting/approved runs in the same transaction and preserves terminal audit event. Running work requires stop/reconciliation. Plans reconcile invalidated steps. | Native deletion/reopen replay; no stranded pending review. |
| IR-02 first registration | Durable nonsecret client/host pending marker before exchange, recoverable pending-only account in Settings; no usable credentials before verified write. New host identifiers use urn:uuid. Existing host binding preserved. | Signed fixtures, first-grant marker restart/fail-closed/clear regression, simulated protected storage failures; actual first remote exchange not tested. |
| Accessibility | Mobile history removes underlying chat and rail from accessibility tree, focuses drawer search, restores the actual invoking control on dismissal. Stronger light Library text. | Native Tab cycle and both opener/Escape focus restoration; short-window scrolling; sampled Library text contrast light 9.35:1 / 8.71:1, dark 7.21:1 / 6.38:1 (4.5:1 benchmark). Not a comprehensive accessibility or screen-reader certification. |
| Combined context | One context assembler and approval digest cover versioned Soul, scoped memory, preferences, goals and revision-specific grants. Revocation cancels stale reasoning approval; transient context not written into conversation history. Demo memory cannot unlock live provider. | Native Soul/memory extraction review and forget, goal/share/plan/restart/agent isolation, exact approved payload, durable result and expired claim recovery; synthetic loopback only. |

Final source: **116/116** Nextest library tests passed; locked offline all-target check and strict Clippy, formatting and Rune pin checks passed. Logs and reproduction fixtures are under `target/core-qa/`. Initial native integration binary `5a146723c670bd5ee0b90c9d8d69fe72043378d2439a82ee0f0aa88566e28e93` passed adapted native reliability reproductions, contrast, execution (after updating the harness for versioned Soul), intelligence, personal and release-hold journeys. Final binary additionally passed both-opener native focus restoration. First incomplete-reply replay overlapped an executable copy and failed with ETXTBSY; rerun with stable binary passed. Original Dot evidence is untouched; the adapted replays are developer retests, not an independent verdict. No new coverage or mutation percentage is claimed.

## Owner-attended live acceptance

Run `scripts/launch-live-acceptance.sh` (or pass the exact verified executable). The launcher opens a separate persistent local workspace under `target/live-account-acceptance`, with a separate owner-only credential vault and API-key variables unset. This is not demo mode. Reuse this directory for restart checks. It does not start OAuth or request credentials without the owner's explicit action.

1. Check applicable SIWC local/open-source eligibility and terms. See [[ChatGPT Provider]]. In Settings, choose the ChatGPT provider and **Continue with ChatGPT**. Complete official browser identity and plan-sharing consent personally. If approval is denied, ineligible, or unavailable, record the exact nonsecret failure; do not substitute API keys, Codex tokens, or unofficial endpoints.
2. Confirm the application reports a verified account, authorized plan scopes and the actual available model list. Select one eligible model and save provider settings.
3. Send the minimal synthetic prompt `Reply exactly: TARA live test`. Verify actual successful stream completion, persisted reply and absence of a fallback route. Do not attach private files or real memories.
4. Close and reopen with the same launcher. Verify selected account/model recovery and a second minimal test response. Record separately whether refresh was actually exercised (restart alone does not prove refresh). Test cancellation/denial and sign-out/revocation only with explicit owner consent; record remote revocation confirmation accurately. Do not change plans, buy credits or switch billing without approval.
5. Record redacted evidence: model slug, success/known failure, completion and persistence, whether refresh/revocation confirmed. No tokens, authorization codes, raw browser URLs or private account screenshots in Git or Obsidian.

**Historical pre-authorization status (superseded below):** live checks had not yet been executed. Protected credential storage is owner-only plaintext on Linux, not an OS-encrypted keyring. Account-specific eligibility and plan allowance remain external gates.

## Independent handoff

Ask the Dot to retest the final source and native digest, all IR-01–06 reproductions, keyboard drawer/contrast, integrated Soul/memory/personal grants, stale approval revocation, startup under lock and legacy upgrade. Then review the redacted owner-attended live results. Preserve HOLD until independent and live gates close. See [[Independent Verification Request]].


## Owner-authorized live acceptance — superseding evidence (2026-12-11)

The owner completed official browser authorization in the isolated live acceptance workspace. The application reported verified identity and stored the authorized session, but model discovery initially failed. Two separate integration defects were reproduced and repaired:

- The catalog shared the 128 KiB identity-response cap. Catalog transport now has a separate 16 MiB bound, explicit model/format/status diagnostics and no token/JWKS limit increase. A 256 KiB loopback fixture passed. The real account catalog returned nine selectable models after the repair.
- The official Responses endpoint returned HTTP 200 with SSE-framed data but no Content-Type header. The prior gate rejected it before parsing. The client explicitly requests SSE and permits a missing header only after a bounded prefix check recognizes SSE framing; explicit incompatible media types, JSON-only responses, truncated streams and failed/incomplete terminal events remain unsuccessful. The native failed attempt did not persist an assistant message. Safe error diagnostics report only known status/format/code categories, not raw response content.

Final source: `09863e9e866091a6aa211345ae419604d208059e`. Native executable SHA256 `3a93c840025b99cbb9c7d5c05f3d22498fe4d9a2d7690078a2b4fab3ba7a7e52` (`target/core-qa/tara-live-final`). No dependency changes. 118/118 offline Nextest regression tests passed; two explicitly owner-attended tests are ignored in the default suite and passed when separately invoked against the authorized isolated vault. Strict all-target Clippy, fmt, Rune pins and diff checks passed.

Native live process test on a new synthetic database, sharing only the owner-authorized isolated vault:
1. Native Settings listed available account models, selected `gpt-6.2-sol` and saved the subscription configuration with no API-key environment or fallback.
2. Actual official Responses streaming returned exactly `TARA live test`; completed assistant reply persisted.
3. Closed the process and relaunched; selected account/model and first reply restored.
4. Actual second official Responses streaming returned exactly `TARA restart test`; second completed reply persisted. SQLite integrity check passed.

**Live milestone: PASS for account authorization, catalog, subscription inference, terminal completion, persisted reply and full process restart.** No private conversations or files were submitted. Actual token refresh/rotation, reauthorization after expiry, revocation and eligibility across other accounts remain separate unverified lifecycle checks; no forced refresh or sign-out performed. No new independent Dot verdict or refreshed coverage/mutation score. No token, account identifiers, raw authenticated trees or private screenshots are in Git/Obsidian. The original acceptance workspace is preserved. The redacted local evidence is in `target/core-qa/live-catalog.log`, `live-inference-verified.log`, `live-native-final.log`, `live-final-tests.log`, `live-final-clippy.log`, and `live-final-binary.sha256`.

The verified test workspace can be opened again with `scripts/launch-live-acceptance.sh "$PWD/target/core-qa/tara-live-final" native-smoke-v2.sqlite3`. This is separate from the original workspace; both use the same protected isolated vault. Do not operate concurrent account changes across windows. Main remains unchanged; no push.
