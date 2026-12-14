//! Durable browser-session custody ledger (M2 minimal slice).
//!
//! Ledger only: no live worker, enforcing isolation, or native verification
//! is claimed. A claim pins owner/agent/session/profile/origin plus a
//! coordinator-pinned worker-manifest digest; dispatch and result ingest
//! both require the exact (owner, agent, session, generation, revision)
//! tuple, so a revoked or superseded grant can never replay cross-agent.
//! Cold restore fails closed to `unknown` (pause-no-resume): approval is
//! never reconstructed, a fresh reviewed regrant is required.

use rusqlite::{Connection, OptionalExtension, params};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustodyClaim {
    pub ledger_id: i64,
    pub owner: String,
    pub agent: String,
    pub session: String,
    pub generation: i64,
    pub revision: i64,
}

pub struct ClaimRequest<'a> {
    pub owner: &'a str,
    pub agent: &'a str,
    pub session: &'a str,
    pub profile: &'a str,
    pub origin: &'a str,
    pub manifest_sha256: &'a str,
    pub expected_manifest_sha256: &'a str,
}

pub struct CustodyLedger {
    conn: Connection,
}

fn sha256_hex(text: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, text.as_bytes())
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn valid_manifest(m: &str) -> bool {
    m.len() == 64
        && m.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

impl CustodyLedger {
    pub fn open_in_memory() -> Result<Self, String> {
        Self::init(Connection::open_in_memory().map_err(|e| e.to_string())?)
    }

    pub fn open(path: &std::path::Path) -> Result<Self, String> {
        Self::init(Connection::open(path).map_err(|e| e.to_string())?)
    }

    fn init(conn: Connection) -> Result<Self, String> {
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS custody_ledger(
               ledger_id INTEGER PRIMARY KEY, owner_id TEXT NOT NULL,
               agent_id TEXT NOT NULL, session_id TEXT NOT NULL,
               profile_id TEXT NOT NULL, origin TEXT NOT NULL,
               state TEXT NOT NULL, authorization_revision INTEGER NOT NULL,
               generation INTEGER NOT NULL, worker_manifest_sha256 TEXT NOT NULL);
             CREATE UNIQUE INDEX IF NOT EXISTS custody_session_live
               ON custody_ledger(session_id)
               WHERE state IN ('claimed','active','unknown');
             CREATE TABLE IF NOT EXISTS custody_events(
               event_id INTEGER PRIMARY KEY, ledger_id INTEGER NOT NULL,
               seq INTEGER NOT NULL, kind TEXT NOT NULL,
               authorization_revision INTEGER NOT NULL,
               generation INTEGER NOT NULL, digest TEXT NOT NULL,
               UNIQUE(ledger_id, seq));",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    fn event(
        &self,
        ledger_id: i64,
        kind: &str,
        revision: i64,
        generation: i64,
    ) -> Result<(), String> {
        let (seq, prev): (i64, String) = self
            .conn
            .query_row(
                "SELECT COALESCE(MAX(seq),0)+1, COALESCE((SELECT digest FROM custody_events WHERE ledger_id=?1 ORDER BY seq DESC LIMIT 1),'genesis') FROM custody_events WHERE ledger_id=?1",
                params![ledger_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|e| e.to_string())?;
        let digest = sha256_hex(&format!("{prev}|{seq}|{kind}|{revision}|{generation}"));
        self.conn
            .execute(
                "INSERT INTO custody_events(ledger_id,seq,kind,authorization_revision,generation,digest) VALUES(?1,?2,?3,?4,?5,?6)",
                params![ledger_id, seq, kind, revision, generation, digest],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn claim(&mut self, req: &ClaimRequest<'_>) -> Result<CustodyClaim, String> {
        if [req.owner, req.agent, req.session, req.profile]
            .iter()
            .any(|s| s.trim().is_empty())
            || !req.origin.starts_with("https://")
        {
            return Err("denied: incomplete claim identity or origin".into());
        }
        if !valid_manifest(req.manifest_sha256)
            || req.manifest_sha256 != req.expected_manifest_sha256
        {
            return Err("denied: worker manifest missing or mismatch".into());
        }
        let profile_owner: Option<String> = self
            .conn
            .query_row(
                "SELECT agent_id FROM custody_ledger WHERE profile_id=?1 LIMIT 1",
                params![req.profile],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some(other) = profile_owner {
            if other != req.agent {
                return Err("denied: profile bound to another agent".into());
            }
        }
        self.conn
            .execute(
                "INSERT INTO custody_ledger(owner_id,agent_id,session_id,profile_id,origin,state,authorization_revision,generation,worker_manifest_sha256) VALUES(?1,?2,?3,?4,?5,'active',1,1,?6)",
                params![req.owner, req.agent, req.session, req.profile, req.origin, req.manifest_sha256],
            )
            .map_err(|_| "denied: session already claimed".to_string())?;
        let ledger_id = self.conn.last_insert_rowid();
        self.event(ledger_id, "claim", 1, 1)?;
        Ok(CustodyClaim {
            ledger_id,
            owner: req.owner.into(),
            agent: req.agent.into(),
            session: req.session.into(),
            generation: 1,
            revision: 1,
        })
    }

    fn row(&self, ledger_id: i64) -> Result<(String, String, String, String, i64, i64), String> {
        self.conn
            .query_row(
                "SELECT owner_id,agent_id,session_id,state,authorization_revision,generation FROM custody_ledger WHERE ledger_id=?1",
                params![ledger_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
            )
            .map_err(|_| "denied: unknown ledger".to_string())
    }

    fn authorize(&self, claim: &CustodyClaim) -> Result<(), String> {
        let (owner, agent, session, state, revision, generation) = self.row(claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        Ok(())
    }

    pub fn authorize_dispatch(&self, claim: &CustodyClaim) -> Result<(), String> {
        self.authorize(claim)
    }

    pub fn ingest_result(&self, claim: &CustodyClaim) -> Result<(), String> {
        self.authorize(claim)
    }

    pub fn revoke(&mut self, claim: &CustodyClaim) -> Result<CustodyClaim, String> {
        self.authorize(claim)?;
        let revision = claim.revision + 1;
        self.conn
            .execute(
                "UPDATE custody_ledger SET state='revoked', authorization_revision=?2 WHERE ledger_id=?1",
                params![claim.ledger_id, revision],
            )
            .map_err(|e| e.to_string())?;
        self.event(claim.ledger_id, "revoke", revision, claim.generation)?;
        Ok(CustodyClaim {
            revision,
            ..claim.clone()
        })
    }

    pub fn regrant(
        &mut self,
        claim: &CustodyClaim,
        manifest_sha256: &str,
        expected_manifest_sha256: &str,
    ) -> Result<CustodyClaim, String> {
        if !valid_manifest(manifest_sha256) || manifest_sha256 != expected_manifest_sha256 {
            return Err("denied: worker manifest missing or mismatch".into());
        }
        let (owner, agent, session, state, revision, generation) = self.row(claim.ledger_id)?;
        if !matches!(state.as_str(), "revoked" | "unknown")
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
        {
            return Err("denied: regrant requires revoked/unknown same-agent custody".into());
        }
        let next = CustodyClaim {
            generation: generation + 1,
            revision: revision + 1,
            ..claim.clone()
        };
        self.conn
            .execute(
                "UPDATE custody_ledger SET state='active', authorization_revision=?2, generation=?3, worker_manifest_sha256=?4 WHERE ledger_id=?1",
                params![claim.ledger_id, next.revision, next.generation, manifest_sha256],
            )
            .map_err(|e| e.to_string())?;
        self.event(claim.ledger_id, "regrant", next.revision, next.generation)?;
        Ok(next)
    }

    pub fn verify_chain(&self, ledger_id: i64) -> Result<(), String> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq,kind,authorization_revision,generation,digest FROM custody_events WHERE ledger_id=?1 ORDER BY seq")
            .map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![ledger_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })
            .map_err(|e| e.to_string())?;
        let mut prev = "genesis".to_string();
        let mut expect_seq = 1;
        for row in rows {
            let (seq, kind, revision, generation, digest) = row.map_err(|e| e.to_string())?;
            if seq != expect_seq
                || digest != sha256_hex(&format!("{prev}|{seq}|{kind}|{revision}|{generation}"))
            {
                return Err("denied: custody event chain tampered".into());
            }
            prev = digest;
            expect_seq += 1;
        }
        Ok(())
    }

    /// Cold restore: live-looking custody without a verified live worker
    /// becomes `unknown` (pause-no-resume); tampered chains fail closed too.
    pub fn cold_restore(&mut self) -> Result<usize, String> {
        let ids: Vec<i64> = {
            let mut stmt = self
                .conn
                .prepare("SELECT ledger_id FROM custody_ledger WHERE state IN ('claimed','active')")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, i64>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        let mut moved = 0;
        for id in ids {
            let tampered = self.verify_chain(id).is_err();
            let (_, _, _, _, revision, generation) = self.row(id)?;
            let revision = revision + 1;
            self.conn
                .execute(
                    "UPDATE custody_ledger SET state='unknown', authorization_revision=?2 WHERE ledger_id=?1",
                    params![id, revision],
                )
                .map_err(|e| e.to_string())?;
            if !tampered {
                self.event(id, "unknown", revision, generation)?;
            }
            moved += 1;
            if tampered {
                return Err(
                    "denied: custody event chain tampered; failed closed to unknown".into(),
                );
            }
        }
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MANIFEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn req<'a>(agent: &'a str, session: &'a str, profile: &'a str) -> ClaimRequest<'a> {
        ClaimRequest {
            owner: "owner",
            agent,
            session,
            profile,
            origin: "https://example.invalid",
            manifest_sha256: MANIFEST,
            expected_manifest_sha256: MANIFEST,
        }
    }

    #[test]
    fn second_agent_claim_same_session_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        l.claim(&req("a", "s1", "p1")).unwrap();
        assert!(l.claim(&req("b", "s1", "p2")).is_err());
    }

    #[test]
    fn revoke_then_regrant_denies_old_generation_dispatch_and_ingest() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        let revoked = l.revoke(&c).unwrap();
        assert!(l.authorize_dispatch(&c).is_err());
        let next = l.regrant(&revoked, MANIFEST, MANIFEST).unwrap();
        assert_eq!((next.generation, next.revision), (2, 3));
        assert!(l.authorize_dispatch(&c).is_err());
        assert!(l.ingest_result(&c).is_err());
        assert!(l.authorize_dispatch(&next).is_ok());
        assert!(l.ingest_result(&next).is_ok());
    }

    #[test]
    fn cold_restore_unknown_pause_no_resume_then_regrant() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        assert_eq!(l.cold_restore().unwrap(), 1);
        assert!(l.authorize_dispatch(&c).is_err());
        let next = l.regrant(&c, MANIFEST, MANIFEST).unwrap();
        assert!(l.authorize_dispatch(&next).is_ok());
    }

    #[test]
    fn cross_agent_replay_and_tuple_mismatch_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        for forged in [
            CustodyClaim {
                agent: "b".into(),
                ..c.clone()
            },
            CustodyClaim {
                owner: "x".into(),
                ..c.clone()
            },
            CustodyClaim {
                session: "s2".into(),
                ..c.clone()
            },
            CustodyClaim {
                revision: 99,
                ..c.clone()
            },
        ] {
            assert!(l.authorize_dispatch(&forged).is_err());
            assert!(l.ingest_result(&forged).is_err());
        }
    }

    #[test]
    fn manifest_mismatch_or_missing_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let mut r = req("a", "s1", "p1");
        r.manifest_sha256 = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        assert!(l.claim(&r).is_err());
        r.manifest_sha256 = "";
        assert!(l.claim(&r).is_err());
    }

    #[test]
    fn profile_reuse_across_agents_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        l.revoke(&c).unwrap();
        assert!(l.claim(&req("b", "s2", "p1")).is_err());
    }

    #[test]
    fn tampered_event_chain_fails_closed_to_unknown() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        l.conn
            .execute(
                "UPDATE custody_events SET kind='regrant' WHERE ledger_id=?1",
                params![c.ledger_id],
            )
            .unwrap();
        assert!(l.verify_chain(c.ledger_id).is_err());
        assert!(l.cold_restore().is_err());
        assert!(l.authorize_dispatch(&c).is_err());
    }

    #[test]
    fn file_backed_ledger_survives_reopen_and_restores_unknown() {
        let path = std::env::temp_dir().join(format!("custody-ledger-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let c = {
            let mut l = CustodyLedger::open(&path).unwrap();
            l.claim(&req("a", "s1", "p1")).unwrap()
        };
        let mut l = CustodyLedger::open(&path).unwrap();
        assert_eq!(l.cold_restore().unwrap(), 1);
        assert!(l.authorize_dispatch(&c).is_err());
        drop(l);
        let _ = std::fs::remove_file(&path);
    }
}
