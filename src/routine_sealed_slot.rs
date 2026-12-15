//! Sealed routine-slot bytes and manual unknown-outcome resolution (G2).
//!
//! A seal is deterministic canonical bytes binding one occurrence slot to its
//! definition and evidence digests and its recorded outcome, terminated by a
//! SHA-256 checksum line over every preceding byte:
//!
//! ```text
//! TARA-G2-SEALED-SLOT-v1
//! owner_agent=<i64>
//! routine_id=<i64>
//! deployment_revision=<i64>
//! sequence=<i64>
//! occurrence_at=<i64>
//! outcome=known_failure|known_success|outcome_unknown
//! definition_sha256=<64 lowercase hex>
//! evidence_sha256=<64 lowercase hex>
//! sha256=<64 lowercase hex of all preceding bytes, each line \n-terminated>
//! ```
//!
//! The checksum is integrity evidence only: it proves the bytes were not
//! altered after sealing, not who sealed them. Independent review of the
//! same bytes (by hash) remains an external authority step.
//!
//! An unknown outcome is never auto-retried. The only exit is an explicit
//! manual resolution carrying positive evidence id, and a resolved slot maps
//! back to the dispatch fence as `Consumed`, so it can never dispatch again.

use crate::routine_dispatch_attempt_fence::AttemptState;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealedOutcome {
    KnownFailure,
    KnownSuccess,
    OutcomeUnknown,
}

impl SealedOutcome {
    fn key(self) -> &'static str {
        match self {
            Self::KnownFailure => "known_failure",
            Self::KnownSuccess => "known_success",
            Self::OutcomeUnknown => "outcome_unknown",
        }
    }
    fn parse(raw: &str) -> Option<Self> {
        match raw {
            "known_failure" => Some(Self::KnownFailure),
            "known_success" => Some(Self::KnownSuccess),
            "outcome_unknown" => Some(Self::OutcomeUnknown),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotSeal<'a> {
    pub owner_agent: i64,
    pub routine_id: i64,
    pub deployment_revision: i64,
    pub sequence: i64,
    pub occurrence_at: i64,
    pub outcome: SealedOutcome,
    pub definition_sha256: &'a str,
    pub evidence_sha256: &'a str,
}

/// Owned form recovered by parsing sealed bytes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedSlotSeal {
    pub owner_agent: i64,
    pub routine_id: i64,
    pub deployment_revision: i64,
    pub sequence: i64,
    pub occurrence_at: i64,
    pub outcome: SealedOutcome,
    pub definition_sha256: String,
    pub evidence_sha256: String,
}

fn valid_digest(raw: &str) -> bool {
    raw.len() == 64
        && raw
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn validate(seal: &SlotSeal<'_>) -> Result<(), &'static str> {
    if seal.owner_agent < 0
        || seal.routine_id <= 0
        || seal.deployment_revision <= 0
        || seal.sequence < 0
        || seal.occurrence_at < 0
        || !valid_digest(seal.definition_sha256)
        || !valid_digest(seal.evidence_sha256)
    {
        return Err("invalid sealed slot identity or digest");
    }
    Ok(())
}

/// Generate the canonical sealed bytes for one slot. Deterministic: the same
/// input always produces byte-identical output, so a reviewer can pin the
/// seal by its SHA-256.
pub fn seal_slot_bytes(seal: &SlotSeal<'_>) -> Result<Vec<u8>, &'static str> {
    validate(seal)?;
    let body = format!(
        "TARA-G2-SEALED-SLOT-v1\nowner_agent={}\nroutine_id={}\ndeployment_revision={}\nsequence={}\noccurrence_at={}\noutcome={}\ndefinition_sha256={}\nevidence_sha256={}\n",
        seal.owner_agent,
        seal.routine_id,
        seal.deployment_revision,
        seal.sequence,
        seal.occurrence_at,
        seal.outcome.key(),
        seal.definition_sha256,
        seal.evidence_sha256,
    );
    let checksum = crate::library::digest(body.as_bytes());
    Ok(format!("{body}sha256={checksum}\n").into_bytes())
}

/// Parse sealed bytes strictly: exact header, field order, and checksum.
/// Any tampering, truncation, extra line, or reordering is rejected.
pub fn parse_sealed_slot(bytes: &[u8]) -> Result<ParsedSlotSeal, &'static str> {
    let text = std::str::from_utf8(bytes).map_err(|_| "sealed slot is not utf-8")?;
    if !text.ends_with('\n') || text.contains('\r') {
        return Err("sealed slot is not newline terminated");
    }
    let lines: Vec<&str> = text[..text.len() - 1].split('\n').collect();
    if lines.len() != 10 || lines[0] != "TARA-G2-SEALED-SLOT-v1" {
        return Err("sealed slot header or line count mismatch");
    }
    let field = |idx: usize, key: &str| -> Result<&str, &'static str> {
        lines[idx]
            .strip_prefix(key)
            .and_then(|rest| rest.strip_prefix('='))
            .filter(|v| !v.is_empty())
            .ok_or("sealed slot field mismatch")
    };
    let int = |idx: usize, key: &str| -> Result<i64, &'static str> {
        let raw = field(idx, key)?;
        // Canonical integers only: no sign-plus, spaces, or leading zeros.
        let value: i64 = raw.parse().map_err(|_| "sealed slot integer mismatch")?;
        if value.to_string() != raw {
            return Err("sealed slot integer is not canonical");
        }
        Ok(value)
    };
    let parsed = ParsedSlotSeal {
        owner_agent: int(1, "owner_agent")?,
        routine_id: int(2, "routine_id")?,
        deployment_revision: int(3, "deployment_revision")?,
        sequence: int(4, "sequence")?,
        occurrence_at: int(5, "occurrence_at")?,
        outcome: SealedOutcome::parse(field(6, "outcome")?)
            .ok_or("sealed slot outcome mismatch")?,
        definition_sha256: field(7, "definition_sha256")?.to_string(),
        evidence_sha256: field(8, "evidence_sha256")?.to_string(),
    };
    validate(&SlotSeal {
        owner_agent: parsed.owner_agent,
        routine_id: parsed.routine_id,
        deployment_revision: parsed.deployment_revision,
        sequence: parsed.sequence,
        occurrence_at: parsed.occurrence_at,
        outcome: parsed.outcome,
        definition_sha256: &parsed.definition_sha256,
        evidence_sha256: &parsed.evidence_sha256,
    })?;
    let checksum = field(9, "sha256")?;
    if !valid_digest(checksum) {
        return Err("sealed slot checksum mismatch");
    }
    let body_len = text.len() - lines[9].len() - 1;
    if crate::library::digest(&bytes[..body_len]) != checksum {
        return Err("sealed slot checksum mismatch");
    }
    Ok(parsed)
}

/// Verify sealed bytes parse, checksum, and bind exactly the expected slot.
pub fn verify_sealed_slot(bytes: &[u8], expected: &SlotSeal<'_>) -> Result<(), &'static str> {
    validate(expected)?;
    let parsed = parse_sealed_slot(bytes)?;
    if parsed.owner_agent != expected.owner_agent
        || parsed.routine_id != expected.routine_id
        || parsed.deployment_revision != expected.deployment_revision
        || parsed.sequence != expected.sequence
        || parsed.occurrence_at != expected.occurrence_at
        || parsed.outcome != expected.outcome
        || parsed.definition_sha256 != expected.definition_sha256
        || parsed.evidence_sha256 != expected.evidence_sha256
        || bytes != seal_slot_bytes(expected)?.as_slice()
    {
        return Err("sealed slot does not bind the expected slot");
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ManualResolution {
    ConfirmedCompleted { evidence_id: i64 },
    ConfirmedNotRun { evidence_id: i64 },
    Abandoned { evidence_id: i64 },
}

impl ManualResolution {
    fn evidence_id(self) -> i64 {
        match self {
            Self::ConfirmedCompleted { evidence_id }
            | Self::ConfirmedNotRun { evidence_id }
            | Self::Abandoned { evidence_id } => evidence_id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ResolvedUnknown {
    resolution: ManualResolution,
    resolved_at: i64,
    /// Always false: resolution closes the slot, it never re-arms it.
    /// Private so no caller can construct a retry-permitting resolution.
    retry_permitted: bool,
}

impl ResolvedUnknown {
    pub fn resolution(&self) -> ManualResolution {
        self.resolution
    }
    pub fn resolved_at(&self) -> i64 {
        self.resolved_at
    }
    pub fn retry_permitted(&self) -> bool {
        self.retry_permitted
    }
    /// Fence state for a resolved slot: consumed, never replayable.
    pub fn dispatch_state(&self) -> AttemptState {
        AttemptState::Consumed
    }
}

/// No attempt state permits an automatic retry. Approved is a first dispatch
/// under fresh approval, not a retry; consumed and unknown slots are closed
/// to dispatch until (for unknown) a human resolves them manually.
pub fn auto_retry_permitted(_state: AttemptState) -> bool {
    false
}

/// Manually resolve an unknown outcome. Only `OutcomeUnknown` may enter,
/// the resolution must carry positive evidence, and it cannot predate the
/// recorded unknown. The result never permits retry or redispatch.
pub fn resolve_unknown_outcome(
    state: AttemptState,
    recorded_at: i64,
    resolution: ManualResolution,
    resolved_at: i64,
) -> Result<ResolvedUnknown, &'static str> {
    if state != AttemptState::OutcomeUnknown
        || recorded_at < 0
        || resolved_at < recorded_at
        || resolution.evidence_id() <= 0
    {
        return Err("unknown outcome requires manual resolution with evidence");
    }
    Ok(ResolvedUnknown {
        resolution,
        resolved_at,
        retry_permitted: false,
    })
}

// ---- Live CAS store (G2 dispatcher wiring) ----
// The dispatcher seals each occurrence exactly once: the primary key is the
// slot identity, so a second seal for the same slot loses the INSERT race
// before any dispatch. An unknown outcome is closed only by a conditional
// UPDATE bound to the exact seal hash; replay, stale-hash, and double
// resolution all affect zero rows and fail closed. Resolved and known
// outcomes read back as Consumed, so the dispatch fence never re-arms them.

pub fn init_sealed_slot_store(conn: &rusqlite::Connection) -> Result<(), String> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS routine_sealed_slots (         owner_agent INTEGER NOT NULL, routine_id INTEGER NOT NULL,          deployment_revision INTEGER NOT NULL, sequence INTEGER NOT NULL,          occurrence_at INTEGER NOT NULL, outcome TEXT NOT NULL,          seal BLOB NOT NULL, seal_sha256 TEXT NOT NULL,          recorded_at INTEGER NOT NULL, state TEXT NOT NULL DEFAULT 'sealed',          resolution TEXT, evidence_id INTEGER, resolved_at INTEGER,          PRIMARY KEY (owner_agent, routine_id, deployment_revision, sequence))",
    )
    .map_err(|e| e.to_string())
}

/// Seal one slot via INSERT CAS. Returns the seal SHA-256 a reviewer pins.
/// A duplicate slot identity is an error, never an overwrite.
pub fn seal_slot_cas(
    conn: &rusqlite::Connection,
    seal: &SlotSeal<'_>,
    recorded_at: i64,
) -> Result<String, String> {
    if recorded_at < seal.occurrence_at {
        return Err("sealed slot recorded before occurrence".into());
    }
    let bytes = seal_slot_bytes(seal).map_err(str::to_string)?;
    let sha = crate::library::digest(&bytes);
    conn.execute(
        "INSERT INTO routine_sealed_slots          (owner_agent, routine_id, deployment_revision, sequence, occurrence_at,           outcome, seal, seal_sha256, recorded_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9)",
        rusqlite::params![
            seal.owner_agent, seal.routine_id, seal.deployment_revision, seal.sequence,
            seal.occurrence_at, seal.outcome.key(), bytes, sha, recorded_at
        ],
    )
    .map_err(|_| "sealed slot already exists: CAS lost".to_string())?;
    Ok(sha)
}

/// Current fence state for a sealed slot, or None if never sealed.
pub fn sealed_dispatch_state(
    conn: &rusqlite::Connection,
    owner_agent: i64,
    routine_id: i64,
    deployment_revision: i64,
    sequence: i64,
) -> Result<Option<AttemptState>, String> {
    let row = conn.query_row(
        "SELECT outcome, state FROM routine_sealed_slots          WHERE owner_agent=?1 AND routine_id=?2 AND deployment_revision=?3 AND sequence=?4",
        rusqlite::params![owner_agent, routine_id, deployment_revision, sequence],
        |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
    );
    match row {
        Ok((outcome, state)) => Ok(Some(if outcome == "outcome_unknown" && state == "sealed" {
            AttemptState::OutcomeUnknown
        } else {
            AttemptState::Consumed
        })),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

/// Resolve an unknown outcome via conditional UPDATE bound to the exact
/// seal hash. Exactly one caller wins; every replay affects zero rows.
pub fn resolve_unknown_cas(
    conn: &rusqlite::Connection,
    owner_agent: i64,
    routine_id: i64,
    deployment_revision: i64,
    sequence: i64,
    expected_seal_sha256: &str,
    resolution: ManualResolution,
    resolved_at: i64,
) -> Result<ResolvedUnknown, String> {
    if !valid_digest(expected_seal_sha256) || resolution.evidence_id() <= 0 {
        return Err("unknown outcome requires manual resolution with evidence".into());
    }
    let kind = match resolution {
        ManualResolution::ConfirmedCompleted { .. } => "confirmed_completed",
        ManualResolution::ConfirmedNotRun { .. } => "confirmed_not_run",
        ManualResolution::Abandoned { .. } => "abandoned",
    };
    let rows = conn
        .execute(
            "UPDATE routine_sealed_slots SET state='resolved', resolution=?5,              evidence_id=?6, resolved_at=?7              WHERE owner_agent=?1 AND routine_id=?2 AND deployment_revision=?3              AND sequence=?4 AND outcome='outcome_unknown' AND state='sealed'              AND seal_sha256=?8 AND recorded_at<=?7",
            rusqlite::params![
                owner_agent, routine_id, deployment_revision, sequence, kind,
                resolution.evidence_id(), resolved_at, expected_seal_sha256
            ],
        )
        .map_err(|e| e.to_string())?;
    if rows != 1 {
        return Err("unknown outcome CAS lost or seal mismatch".into());
    }
    Ok(ResolvedUnknown {
        resolution,
        resolved_at,
        retry_permitted: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time_offset::LocalTime;
    use crate::profile_pause_generation_fence::Pause;
    use crate::routine_deployment_review::{Cadence, Definition, Operation};
    use crate::routine_dispatch_attempt_fence::{Deployment, Slot, check_dispatch_attempt};
    use crate::routine_occurrence_identity::{OccurrenceKey, RecurrenceKey};
    use crate::zoned_occurrence_policy::UtcCandidate;

    const DEF: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const EV: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    const SEAL: SlotSeal<'_> = SlotSeal {
        owner_agent: 0,
        routine_id: 1,
        deployment_revision: 2,
        sequence: 3,
        occurrence_at: 3600,
        outcome: SealedOutcome::KnownFailure,
        definition_sha256: DEF,
        evidence_sha256: EV,
    };

    #[test]
    fn seal_is_deterministic_roundtrips_and_verifies() {
        let bytes = seal_slot_bytes(&SEAL).unwrap();
        assert_eq!(bytes, seal_slot_bytes(&SEAL).unwrap());
        assert!(bytes.starts_with(b"TARA-G2-SEALED-SLOT-v1\n"));
        let parsed = parse_sealed_slot(&bytes).unwrap();
        assert_eq!(parsed.owner_agent, 0);
        assert_eq!(parsed.routine_id, 1);
        assert_eq!(parsed.deployment_revision, 2);
        assert_eq!(parsed.sequence, 3);
        assert_eq!(parsed.occurrence_at, 3600);
        assert_eq!(parsed.outcome, SealedOutcome::KnownFailure);
        assert_eq!(parsed.definition_sha256, DEF);
        assert_eq!(parsed.evidence_sha256, EV);
        assert_eq!(verify_sealed_slot(&bytes, &SEAL), Ok(()));
        // Exact pinned bytes: an independent verifier regenerating from the
        // documented format must produce this checksum line.
        assert!(String::from_utf8(bytes.clone()).unwrap().ends_with(
            "sha256=18f4db6db0b1ffa4209b47792b9acc2e1c06b95da8e59aac442f82821a2482a3\n"
        ));
        // A different outcome is a different seal.
        let other = SlotSeal {
            outcome: SealedOutcome::OutcomeUnknown,
            ..SEAL
        };
        assert_ne!(bytes, seal_slot_bytes(&other).unwrap());
        assert!(verify_sealed_slot(&bytes, &other).is_err());
    }

    #[test]
    fn seal_rejects_tamper_truncation_extension_and_reorder() {
        let bytes = seal_slot_bytes(&SEAL).unwrap();
        let text = String::from_utf8(bytes.clone()).unwrap();
        for mutated in [
            text.replace("known_failure", "known_success"),
            text.replace("sequence=3", "sequence=4"),
            text.replace(EV, DEF),
            text[..text.len() - 2].to_string(),
            format!("{text}extra=1\n"),
            text.replace("TARA-G2-SEALED-SLOT-v1", "TARA-G2-SEALED-SLOT-v2"),
            text.replace(
                "owner_agent=0\nroutine_id=1\n",
                "routine_id=1\nowner_agent=0\n",
            ),
        ] {
            assert!(parse_sealed_slot(mutated.as_bytes()).is_err(), "{mutated}");
            assert!(verify_sealed_slot(mutated.as_bytes(), &SEAL).is_err());
        }
        assert!(parse_sealed_slot(&[]).is_err());
        assert!(parse_sealed_slot(&[0xff, 0xfe]).is_err());
    }

    #[test]
    fn seal_rejects_invalid_identity_and_digests() {
        for bad in [
            SlotSeal {
                owner_agent: -1,
                ..SEAL
            },
            SlotSeal {
                routine_id: 0,
                ..SEAL
            },
            SlotSeal {
                deployment_revision: 0,
                ..SEAL
            },
            SlotSeal {
                sequence: -1,
                ..SEAL
            },
            SlotSeal {
                occurrence_at: -1,
                ..SEAL
            },
            SlotSeal {
                definition_sha256: "abc",
                ..SEAL
            },
            SlotSeal {
                evidence_sha256: "BBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBBB",
                ..SEAL
            },
        ] {
            assert!(seal_slot_bytes(&bad).is_err());
        }
    }

    #[test]
    fn unknown_outcome_never_auto_retries_and_fence_rejects_it() {
        assert!(!auto_retry_permitted(AttemptState::OutcomeUnknown));
        assert!(!auto_retry_permitted(AttemptState::Consumed));
        assert!(!auto_retry_permitted(AttemptState::PendingReview));
        assert!(!auto_retry_permitted(AttemptState::Approved {
            approval_id: 7,
            expires_at: 4000,
        }));
        // Even a fresh approval-shaped slot cannot dispatch once unknown or
        // manually resolved: the fence sees OutcomeUnknown / Consumed.
        const K: RecurrenceKey<'_> = RecurrenceKey {
            owner_agent: 0,
            routine_id: 1,
            revision: 2,
            zone: "UTC",
        };
        const O: OccurrenceKey<'_> = OccurrenceKey {
            recurrence: K,
            original_local: LocalTime {
                year: 1970,
                month: 1,
                day: 1,
                hour: 1,
                minute: 0,
                second: 0,
            },
            instant: UtcCandidate {
                epoch_seconds: 3600,
                offset_minutes: 0,
            },
        };
        const D: Deployment<'_> = Deployment {
            id: 9,
            revision: 1,
            pause_revision: 5,
            active: true,
            definition: Definition {
                recurrence: K,
                cadence: Cadence::IntervalSeconds(3600),
                operation: Operation::LocalBriefing,
                definition_sha256: DEF,
            },
        };
        const P: Pause = Pause {
            revision: 5,
            paused: false,
        };
        for state in [AttemptState::OutcomeUnknown, AttemptState::Consumed] {
            let slot = Slot {
                occurrence: O,
                deployment: D,
                state,
            };
            assert!(check_dispatch_attempt(3600, P, D, O, slot).is_err());
        }
    }

    #[test]
    fn manual_resolution_closes_unknown_without_retry() {
        for resolution in [
            ManualResolution::ConfirmedCompleted { evidence_id: 11 },
            ManualResolution::ConfirmedNotRun { evidence_id: 12 },
            ManualResolution::Abandoned { evidence_id: 13 },
        ] {
            let resolved =
                resolve_unknown_outcome(AttemptState::OutcomeUnknown, 3700, resolution, 3800)
                    .unwrap();
            assert_eq!(resolved.resolution(), resolution);
            assert_eq!(resolved.resolved_at(), 3800);
            assert!(!resolved.retry_permitted());
            assert_eq!(resolved.dispatch_state(), AttemptState::Consumed);
            // A resolved slot cannot be resolved again or re-armed.
            assert!(
                resolve_unknown_outcome(resolved.dispatch_state(), 3700, resolution, 3900).is_err()
            );
        }
    }

    #[test]
    fn manual_resolution_rejects_non_unknown_missing_evidence_and_backdating() {
        let ok = ManualResolution::ConfirmedNotRun { evidence_id: 1 };
        for state in [
            AttemptState::PendingReview,
            AttemptState::Consumed,
            AttemptState::Approved {
                approval_id: 7,
                expires_at: 4000,
            },
        ] {
            assert!(resolve_unknown_outcome(state, 3700, ok, 3800).is_err());
        }
        for resolution in [
            ManualResolution::ConfirmedCompleted { evidence_id: 0 },
            ManualResolution::ConfirmedNotRun { evidence_id: -1 },
            ManualResolution::Abandoned { evidence_id: 0 },
        ] {
            assert!(
                resolve_unknown_outcome(AttemptState::OutcomeUnknown, 3700, resolution, 3800)
                    .is_err()
            );
        }
        assert!(resolve_unknown_outcome(AttemptState::OutcomeUnknown, 3700, ok, 3699).is_err());
        assert!(resolve_unknown_outcome(AttemptState::OutcomeUnknown, -1, ok, 3800).is_err());
        // Boundary: resolving at the recorded instant is allowed.
        assert!(resolve_unknown_outcome(AttemptState::OutcomeUnknown, 3700, ok, 3700).is_ok());
    }

    #[test]
    fn seal_rejects_noncanonical_integers_crlf_and_uppercase_checksum() {
        let bytes = seal_slot_bytes(&SEAL).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        // Recompute the checksum after mutating so rejection must come from
        // the canonical-format checks, not the checksum.
        let reseal = |body: &str| {
            let body = &body[..body.rfind("sha256=").unwrap()];
            format!("{body}sha256={}\n", crate::library::digest(body.as_bytes()))
        };
        for mutated in [
            reseal(&text.replace("sequence=3", "sequence=+3")),
            reseal(&text.replace("sequence=3", "sequence=03")),
            reseal(&text.replace("sequence=3", "sequence= 3")),
            reseal(&text.replace("sequence=3", "sequence=")),
            reseal(&text.replace("sequence=3", "sequence=99999999999999999999999")),
            text.replace('\n', "\r\n"),
            text.replace(
                "sha256=18f4db6db0b1ffa4209b47792b9acc2e1c06b95da8e59aac442f82821a2482a3",
                "sha256=18F4DB6DB0B1FFA4209B47792B9ACC2E1C06B95DA8E59AAC442F82821A2482A3",
            ),
        ] {
            assert!(parse_sealed_slot(mutated.as_bytes()).is_err(), "{mutated}");
        }
    }

    #[test]
    fn cas_seal_insert_wins_once_and_resolve_cas_closes_unknown() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        init_sealed_slot_store(&conn).unwrap();
        let unknown = SlotSeal {
            outcome: SealedOutcome::OutcomeUnknown,
            ..SEAL
        };
        let sha = seal_slot_cas(&conn, &unknown, 3700).unwrap();
        assert_eq!(sha.len(), 64);
        // Second seal for same slot identity loses the CAS, even known_success.
        let other = SlotSeal {
            outcome: SealedOutcome::KnownSuccess,
            ..SEAL
        };
        assert!(seal_slot_cas(&conn, &other, 3701).is_err());
        assert_eq!(
            sealed_dispatch_state(&conn, 0, 1, 2, 3).unwrap(),
            Some(AttemptState::OutcomeUnknown)
        );
        // Wrong seal hash cannot resolve.
        assert!(
            resolve_unknown_cas(
                &conn,
                0,
                1,
                2,
                3,
                &"c".repeat(64),
                ManualResolution::ConfirmedCompleted { evidence_id: 9 },
                3800
            )
            .is_err()
        );
        // Backdated resolution rejected, state unchanged.
        assert!(
            resolve_unknown_cas(
                &conn,
                0,
                1,
                2,
                3,
                &sha,
                ManualResolution::ConfirmedCompleted { evidence_id: 9 },
                3699
            )
            .is_err()
        );
        let resolved = resolve_unknown_cas(
            &conn,
            0,
            1,
            2,
            3,
            &sha,
            ManualResolution::ConfirmedCompleted { evidence_id: 9 },
            3800,
        )
        .unwrap();
        assert!(!resolved.retry_permitted());
        assert_eq!(
            sealed_dispatch_state(&conn, 0, 1, 2, 3).unwrap(),
            Some(AttemptState::Consumed)
        );
        // Replay / double-resolve loses.
        assert!(
            resolve_unknown_cas(
                &conn,
                0,
                1,
                2,
                3,
                &sha,
                ManualResolution::Abandoned { evidence_id: 10 },
                3900
            )
            .is_err()
        );
    }

    #[test]
    fn cas_known_outcome_is_consumed_and_not_resolvable() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        init_sealed_slot_store(&conn).unwrap();
        let sha = seal_slot_cas(&conn, &SEAL, 3700).unwrap();
        assert_eq!(
            sealed_dispatch_state(&conn, 0, 1, 2, 3).unwrap(),
            Some(AttemptState::Consumed)
        );
        assert!(
            resolve_unknown_cas(
                &conn,
                0,
                1,
                2,
                3,
                &sha,
                ManualResolution::Abandoned { evidence_id: 1 },
                3800
            )
            .is_err()
        );
        assert_eq!(sealed_dispatch_state(&conn, 0, 1, 2, 99).unwrap(), None);
    }
}
