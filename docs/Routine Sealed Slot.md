# Routine Sealed Slot (G2)

`src/routine_sealed_slot.rs` provides deterministic sealed-slot bytes and
manual unknown-outcome resolution for routines. It needs no external
authority to generate or verify; independent review and sign-off remain
external steps and are not claimed here.

## Sealed bytes

Canonical format (each line `\n`-terminated, exact field order):

```text
TARA-G2-SEALED-SLOT-v1
owner_agent=<i64 >= 0>
routine_id=<i64 > 0>
deployment_revision=<i64 > 0>
sequence=<i64 >= 0>
occurrence_at=<i64 >= 0>
outcome=known_failure|known_success|outcome_unknown
definition_sha256=<64 lowercase hex>
evidence_sha256=<64 lowercase hex>
sha256=<SHA-256 of all preceding bytes>
```

- `seal_slot_bytes` generates the bytes; identical input is byte-identical,
  so a reviewer pins the seal by the file SHA-256.
- `parse_sealed_slot` strictly parses: header, field order, canonical
  integers, lowercase-hex digests, and the checksum. Tampering, truncation,
  extra lines, reordering, or a version change are rejected.
- `verify_sealed_slot` additionally binds the bytes to the exact expected
  slot identity, outcome, and digests.
- The checksum is integrity evidence only. It proves the bytes were not
  altered after sealing, not who sealed them; it is not a signature.

## Unknown outcome

- `auto_retry_permitted` is false for every attempt state. An unknown
  outcome is never auto-retried, and the dispatch fence
  (`routine_dispatch_attempt_fence`) already rejects `OutcomeUnknown`.
- The only exit is `resolve_unknown_outcome`: manual resolution
  (`ConfirmedCompleted`, `ConfirmedNotRun`, or `Abandoned`) carrying a
  positive evidence id, not predating the recorded unknown.
- A resolved slot reports `retry_permitted: false` and maps back to the
  fence as `Consumed`, so it can never dispatch or be resolved again.

## Still external

- Appointment of an independent second reviewer and their verdict on the
  same sealed bytes (pinned by hash).
- Unknown-outcome sign-off by the responsible authority.
- Wiring a live dispatcher to consume these seams; no live routine,
  permission, or deployment is changed by this module.
