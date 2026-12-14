//! Durable browser-session custody ledger (M2 minimal slice).
//!
//! Ledger only: no live worker, enforcing isolation, or native verification
//! is claimed. A claim pins owner/agent/session/profile/origin plus a
//! coordinator-pinned worker-manifest digest; dispatch and result ingest
//! both require the exact (owner, agent, session, generation, revision)
//! tuple, so a revoked or superseded grant can never replay cross-agent.
//! State mutation and its event append commit in one immediate
//! transaction with a conditional (CAS) update, so an event-insert
//! failure or a concurrent winner cannot leave state advanced without
//! its chain event. Regrant requires the exact current revision and
//! generation (a stale prior claim is denied) and an untampered chain.
//! Cold restore quarantines every live-looking row to `unknown`
//! (pause-no-resume) even when one chain is tampered; approval is never
//! reconstructed, a fresh reviewed regrant is required. A cold
//! restore that fails before commit leaves a durable startup fence
//! closed (dispatch/claim/regrant denied) until a retry commits;
//! profile binding is owner+agent, and regrant/revoke require the
//! event-chain head to match current state/revision/generation, so
//! truncated history cannot authorize a transition. The chain has
//! no external anchor here, so a writer with raw DB access could forge
//! it; external anchoring and fresh-review authority remain external.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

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

/// Reviewed worker permit: the ONLY token spawn/ingest accept for a
/// reserved dispatch. Fields are private and there is no public
/// constructor: a permit exists only if `reserve_dispatch` minted it
/// inside the ledger transaction that CAS-reserved the exact custody
/// tuple under a pinned manifest + signer epoch. Not Clone: one
/// permit, one worker, one result digest.
pub struct ReviewedWorkerPermit {
    ledger_id: i64,
    generation: i64,
    revision: i64,
    manifest_sha256: String,
    signer_epoch: u64,
    nonce: String,
}

impl ReviewedWorkerPermit {
    pub fn generation(&self) -> i64 {
        self.generation
    }
    pub fn signer_epoch(&self) -> u64 {
        self.signer_epoch
    }
    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }
    pub fn nonce(&self) -> &str {
        &self.nonce
    }
    fn matches(&self, claim: &CustodyClaim) -> bool {
        self.ledger_id == claim.ledger_id
            && self.generation == claim.generation
            && self.revision == claim.revision
    }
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

/// Exact canonical https origin: parsed, no credentials, no path/query/
/// fragment, default port omitted, host lower-case as supplied.
fn valid_origin(origin: &str) -> bool {
    let Ok(url) = reqwest::Url::parse(origin) else {
        return false;
    };
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return false;
    }
    let canonical = match url.port() {
        Some(port) => format!("https://{}:{port}", url.host_str().unwrap()),
        None => format!("https://{}", url.host_str().unwrap()),
    };
    canonical == origin
}

type Row = (String, String, String, String, i64, i64);

fn row_conn(conn: &Connection, ledger_id: i64) -> Result<Row, String> {
    conn.query_row(
        "SELECT owner_id,agent_id,session_id,state,authorization_revision,generation FROM custody_ledger WHERE ledger_id=?1",
        params![ledger_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)),
    )
    .map_err(|_| "denied: unknown ledger".to_string())
}

fn event_conn(
    conn: &Connection,
    ledger_id: i64,
    kind: &str,
    revision: i64,
    generation: i64,
) -> Result<(), String> {
    let (seq, prev): (i64, String) = conn
        .query_row(
            "SELECT COALESCE(MAX(seq),0)+1, COALESCE((SELECT digest FROM custody_events WHERE ledger_id=?1 ORDER BY seq DESC LIMIT 1),'genesis') FROM custody_events WHERE ledger_id=?1",
            params![ledger_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;
    let digest = sha256_hex(&format!("{prev}|{seq}|{kind}|{revision}|{generation}"));
    conn.execute(
        "INSERT INTO custody_events(ledger_id,seq,kind,authorization_revision,generation,digest) VALUES(?1,?2,?3,?4,?5,?6)",
        params![ledger_id, seq, kind, revision, generation, digest],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn verify_chain_conn(conn: &Connection, ledger_id: i64) -> Result<(), String> {
    let mut stmt = conn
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
    if expect_seq == 1 {
        return Err("denied: custody event chain empty".into());
    }
    Ok(())
}

/// Chain head must match authoritative row state/revision/generation;
/// internal digest continuity alone would accept truncated history.
fn verify_head_conn(
    conn: &Connection,
    ledger_id: i64,
    state: &str,
    revision: i64,
    generation: i64,
) -> Result<(), String> {
    let (kind, ev_revision, ev_generation): (String, i64, i64) = conn
        .query_row(
            "SELECT kind,authorization_revision,generation FROM custody_events WHERE ledger_id=?1 ORDER BY seq DESC LIMIT 1",
            params![ledger_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| "denied: custody event chain empty".to_string())?;
    let kind_ok = match state {
        "active" => matches!(kind.as_str(), "claim" | "regrant"),
        "claimed" => kind == "claim",
        "revoked" => kind == "revoke",
        "consumed" => kind == "ingest",
        "unknown" => kind == "unknown",
        _ => false,
    };
    if !kind_ok || ev_revision != revision || ev_generation != generation {
        return Err("denied: custody chain head does not match current state".into());
    }
    Ok(())
}

fn fence_closed_conn(conn: &Connection) -> bool {
    conn.query_row(
        "SELECT v FROM custody_meta WHERE k='startup_fence'",
        [],
        |r| r.get::<_, String>(0),
    )
    .map(|v| v != "open")
    .unwrap_or(true)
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
            "PRAGMA foreign_keys=ON; PRAGMA busy_timeout=5000;
             CREATE TABLE IF NOT EXISTS custody_ledger(
               ledger_id INTEGER PRIMARY KEY, owner_id TEXT NOT NULL,
               agent_id TEXT NOT NULL, session_id TEXT NOT NULL,
               profile_id TEXT NOT NULL, origin TEXT NOT NULL,
               state TEXT NOT NULL, authorization_revision INTEGER NOT NULL,
               generation INTEGER NOT NULL, worker_manifest_sha256 TEXT NOT NULL);
             CREATE UNIQUE INDEX IF NOT EXISTS custody_session_live
               ON custody_ledger(session_id)
               WHERE state IN ('claimed','active','unknown');
             CREATE TABLE IF NOT EXISTS custody_events(
               event_id INTEGER PRIMARY KEY,
               ledger_id INTEGER NOT NULL REFERENCES custody_ledger(ledger_id),
               seq INTEGER NOT NULL, kind TEXT NOT NULL,
               authorization_revision INTEGER NOT NULL,
               generation INTEGER NOT NULL, digest TEXT NOT NULL,
               UNIQUE(ledger_id, seq));
             CREATE TABLE IF NOT EXISTS custody_meta(
               k TEXT PRIMARY KEY, v TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS custody_reservations(
               ledger_id INTEGER NOT NULL, generation INTEGER NOT NULL,
               revision INTEGER NOT NULL, nonce TEXT NOT NULL,
               manifest_sha256 TEXT NOT NULL, signer_epoch INTEGER NOT NULL,
               state TEXT NOT NULL, result_digest TEXT,
               PRIMARY KEY(ledger_id, generation, revision));
             INSERT OR IGNORE INTO custody_meta(k,v) VALUES('startup_fence','open');",
        )
        .map_err(|e| e.to_string())?;
        Ok(Self { conn })
    }

    fn tx(&mut self) -> Result<Transaction<'_>, String> {
        self.conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())
    }

    pub fn claim(&mut self, req: &ClaimRequest<'_>) -> Result<CustodyClaim, String> {
        if [req.owner, req.agent, req.session, req.profile]
            .iter()
            .any(|s| s.trim().is_empty())
            || !valid_origin(req.origin)
        {
            return Err("denied: incomplete claim identity or origin".into());
        }
        if !valid_manifest(req.manifest_sha256)
            || req.manifest_sha256 != req.expected_manifest_sha256
        {
            return Err("denied: worker manifest missing or mismatch".into());
        }
        let tx = self.tx()?;
        if fence_closed_conn(&tx) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let profile_owner: Option<(String, String)> = tx
            .query_row(
                "SELECT owner_id,agent_id FROM custody_ledger WHERE profile_id=?1 LIMIT 1",
                params![req.profile],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if let Some((other_owner, other_agent)) = profile_owner {
            if other_owner != req.owner || other_agent != req.agent {
                return Err("denied: profile bound to another owner/agent".into());
            }
        }
        tx.execute(
            "INSERT INTO custody_ledger(owner_id,agent_id,session_id,profile_id,origin,state,authorization_revision,generation,worker_manifest_sha256) VALUES(?1,?2,?3,?4,?5,'active',1,1,?6)",
            params![req.owner, req.agent, req.session, req.profile, req.origin, req.manifest_sha256],
        )
        .map_err(|_| "denied: session already claimed".to_string())?;
        let ledger_id = tx.last_insert_rowid();
        event_conn(&tx, ledger_id, "claim", 1, 1)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(CustodyClaim {
            ledger_id,
            owner: req.owner.into(),
            agent: req.agent.into(),
            session: req.session.into(),
            generation: 1,
            revision: 1,
        })
    }

    fn authorize(&self, claim: &CustodyClaim) -> Result<(), String> {
        if fence_closed_conn(&self.conn) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let (owner, agent, session, state, revision, generation) =
            row_conn(&self.conn, claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        verify_chain_conn(&self.conn, claim.ledger_id)?;
        verify_head_conn(&self.conn, claim.ledger_id, &state, revision, generation)?;
        Ok(())
    }

    pub fn authorize_dispatch(&self, claim: &CustodyClaim) -> Result<(), String> {
        self.authorize(claim)
    }

    /// One-use result ingest: atomically consumes the exact active
    /// (owner, agent, session, generation, revision) tuple in one
    /// immediate transaction (CAS update + chain event). Replay,
    /// double-ingest, and a concurrent second ingester all lose:
    /// the tuple moves to `consumed` at revision+1 exactly once.
    pub fn ingest_result(&mut self, claim: &CustodyClaim) -> Result<CustodyClaim, String> {
        let tx = self.tx()?;
        if fence_closed_conn(&tx) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let (owner, agent, session, state, revision, generation) = row_conn(&tx, claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        verify_chain_conn(&tx, claim.ledger_id)?;
        verify_head_conn(&tx, claim.ledger_id, &state, revision, generation)?;
        let next_revision = revision.checked_add(1).ok_or("denied: revision overflow")?;
        let changed = tx
            .execute(
                "UPDATE custody_ledger SET state='consumed', authorization_revision=?2 WHERE ledger_id=?1 AND state='active' AND authorization_revision=?3 AND generation=?4 AND owner_id=?5 AND agent_id=?6 AND session_id=?7",
                params![claim.ledger_id, next_revision, revision, generation, owner, agent, session],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("denied: concurrent custody change".into());
        }
        event_conn(&tx, claim.ledger_id, "ingest", next_revision, generation)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(CustodyClaim {
            revision: next_revision,
            ..claim.clone()
        })
    }

    /// Atomic dispatch reservation (broker Step1): in one immediate
    /// transaction, verify the exact active tuple + chain, then
    /// INSERT the reservation row keyed by (ledger, generation,
    /// revision). A second reservation for the same tuple violates
    /// the primary key and loses; only the winner receives a
    /// ReviewedWorkerPermit bound to manifest + signer epoch + nonce.
    pub fn reserve_dispatch(
        &mut self,
        claim: &CustodyClaim,
        manifest_sha256: &str,
        signer_epoch: u64,
    ) -> Result<ReviewedWorkerPermit, String> {
        if signer_epoch == 0 {
            return Err("denied: signer epoch 0 invalid (fail closed)".into());
        }
        if !valid_manifest(manifest_sha256) {
            return Err("denied: worker manifest missing or mismatch".into());
        }
        let tx = self.tx()?;
        if fence_closed_conn(&tx) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let (owner, agent, session, state, revision, generation) = row_conn(&tx, claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        let pinned: String = tx
            .query_row(
                "SELECT worker_manifest_sha256 FROM custody_ledger WHERE ledger_id=?1",
                params![claim.ledger_id],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if pinned != manifest_sha256 {
            return Err("denied: reservation manifest does not match pinned manifest".into());
        }
        verify_chain_conn(&tx, claim.ledger_id)?;
        verify_head_conn(&tx, claim.ledger_id, &state, revision, generation)?;
        let nonce = {
            use ring::rand::SecureRandom;
            let mut buf = [0u8; 16];
            ring::rand::SystemRandom::new()
                .fill(&mut buf)
                .map_err(|_| "denied: reservation nonce generation failed".to_string())?;
            buf.iter().map(|b| format!("{b:02x}")).collect::<String>()
        };
        tx.execute(
            "INSERT INTO custody_reservations(ledger_id,generation,revision,nonce,manifest_sha256,signer_epoch,state,result_digest) VALUES(?1,?2,?3,?4,?5,?6,'reserved',NULL)",
            params![claim.ledger_id, generation, revision, nonce, manifest_sha256, signer_epoch as i64],
        )
        .map_err(|_| "denied: dispatch already reserved for this custody tuple".to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(ReviewedWorkerPermit {
            ledger_id: claim.ledger_id,
            generation,
            revision,
            manifest_sha256: manifest_sha256.to_string(),
            signer_epoch,
            nonce,
        })
    }

    /// Result-digest-bound one-use ingest: the permit's reservation
    /// moves reserved->consumed with the exact result digest in the
    /// same immediate transaction that consumes the custody tuple.
    /// Replay, a different digest, a foreign permit, or a second
    /// ingester all lose the CAS.
    pub fn ingest_result_digest(
        &mut self,
        claim: &CustodyClaim,
        permit: &ReviewedWorkerPermit,
        result_digest: &str,
    ) -> Result<CustodyClaim, String> {
        if !valid_manifest(result_digest) {
            return Err("denied: result digest malformed".into());
        }
        if !permit.matches(claim) {
            return Err("denied: permit does not match custody tuple".into());
        }
        let tx = self.tx()?;
        if fence_closed_conn(&tx) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let (owner, agent, session, state, revision, generation) = row_conn(&tx, claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        verify_chain_conn(&tx, claim.ledger_id)?;
        verify_head_conn(&tx, claim.ledger_id, &state, revision, generation)?;
        let reserved = tx
            .execute(
                "UPDATE custody_reservations SET state='consumed', result_digest=?2 WHERE ledger_id=?1 AND generation=?3 AND revision=?4 AND nonce=?5 AND manifest_sha256=?6 AND signer_epoch=?7 AND state='reserved' AND result_digest IS NULL",
                params![claim.ledger_id, result_digest, generation, revision, permit.nonce, permit.manifest_sha256, permit.signer_epoch as i64],
            )
            .map_err(|e| e.to_string())?;
        if reserved != 1 {
            return Err("denied: reservation already consumed or permit mismatch".into());
        }
        let next_revision = revision.checked_add(1).ok_or("denied: revision overflow")?;
        let changed = tx
            .execute(
                "UPDATE custody_ledger SET state='consumed', authorization_revision=?2 WHERE ledger_id=?1 AND state='active' AND authorization_revision=?3 AND generation=?4 AND owner_id=?5 AND agent_id=?6 AND session_id=?7",
                params![claim.ledger_id, next_revision, revision, generation, owner, agent, session],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("denied: concurrent custody change".into());
        }
        event_conn(&tx, claim.ledger_id, "ingest", next_revision, generation)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(CustodyClaim {
            revision: next_revision,
            ..claim.clone()
        })
    }

    pub fn reservation_result_digest(
        &self,
        claim: &CustodyClaim,
    ) -> Result<Option<String>, String> {
        self.conn
            .query_row(
                "SELECT result_digest FROM custody_reservations WHERE ledger_id=?1 AND generation=?2 AND revision=?3",
                params![claim.ledger_id, claim.generation, claim.revision],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .map(|v| v.flatten())
            .map_err(|e| e.to_string())
    }

    pub fn revoke(&mut self, claim: &CustodyClaim) -> Result<CustodyClaim, String> {
        let tx = self.tx()?;
        let (owner, agent, session, state, revision, generation) = row_conn(&tx, claim.ledger_id)?;
        if state != "active"
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err("denied: custody tuple, state, revision, or generation mismatch".into());
        }
        verify_chain_conn(&tx, claim.ledger_id)?;
        verify_head_conn(&tx, claim.ledger_id, &state, revision, generation)?;
        let next_revision = revision.checked_add(1).ok_or("denied: revision overflow")?;
        let changed = tx
            .execute(
                "UPDATE custody_ledger SET state='revoked', authorization_revision=?2 WHERE ledger_id=?1 AND state='active' AND authorization_revision=?3 AND generation=?4 AND owner_id=?5 AND agent_id=?6 AND session_id=?7",
                params![claim.ledger_id, next_revision, revision, generation, owner, agent, session],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("denied: concurrent custody change".into());
        }
        event_conn(&tx, claim.ledger_id, "revoke", next_revision, generation)?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(CustodyClaim {
            revision: next_revision,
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
        let tx = self.tx()?;
        if fence_closed_conn(&tx) {
            return Err("denied: startup fence closed pending cold restore".into());
        }
        let (owner, agent, session, state, revision, generation) = row_conn(&tx, claim.ledger_id)?;
        if !matches!(state.as_str(), "revoked" | "unknown")
            || owner != claim.owner
            || agent != claim.agent
            || session != claim.session
            || revision != claim.revision
            || generation != claim.generation
        {
            return Err(
                "denied: regrant requires exact current revoked/unknown same-agent custody".into(),
            );
        }
        verify_chain_conn(&tx, claim.ledger_id)?;
        verify_head_conn(&tx, claim.ledger_id, &state, revision, generation)?;
        let next = CustodyClaim {
            generation: generation
                .checked_add(1)
                .ok_or("denied: generation overflow")?,
            revision: revision.checked_add(1).ok_or("denied: revision overflow")?,
            ..claim.clone()
        };
        let changed = tx
            .execute(
                "UPDATE custody_ledger SET state='active', authorization_revision=?2, generation=?3, worker_manifest_sha256=?4 WHERE ledger_id=?1 AND state IN ('revoked','unknown') AND authorization_revision=?5 AND generation=?6 AND owner_id=?7 AND agent_id=?8 AND session_id=?9",
                params![claim.ledger_id, next.revision, next.generation, manifest_sha256, revision, generation, owner, agent, session],
            )
            .map_err(|e| e.to_string())?;
        if changed != 1 {
            return Err("denied: concurrent custody change".into());
        }
        event_conn(
            &tx,
            claim.ledger_id,
            "regrant",
            next.revision,
            next.generation,
        )?;
        tx.commit().map_err(|e| e.to_string())?;
        Ok(next)
    }

    pub fn verify_chain(&self, ledger_id: i64) -> Result<(), String> {
        verify_chain_conn(&self.conn, ledger_id)
    }

    /// Cold restore: every live-looking custody row without a verified
    /// live worker becomes `unknown` (pause-no-resume) in one
    /// transaction, including rows after a tampered chain; tampering is
    /// reported only after all rows are quarantined.
    pub fn cold_restore(&mut self) -> Result<usize, String> {
        // Durable fence first (separate autocommit): a failure or crash
        // before the quarantine commit leaves dispatch closed.
        self.conn
            .execute(
                "INSERT INTO custody_meta(k,v) VALUES('startup_fence','closed') ON CONFLICT(k) DO UPDATE SET v='closed'",
                [],
            )
            .map_err(|e| e.to_string())?;
        let tx = self.tx()?;
        let ids: Vec<i64> = {
            let mut stmt = tx
                .prepare("SELECT ledger_id FROM custody_ledger WHERE state IN ('claimed','active') ORDER BY ledger_id")
                .map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map([], |r| r.get::<_, i64>(0))
                .map_err(|e| e.to_string())?;
            rows.collect::<Result<_, _>>().map_err(|e| e.to_string())?
        };
        let mut any_tampered = false;
        for id in &ids {
            let (_, _, _, state, revision, generation) = row_conn(&tx, *id)?;
            let tampered = verify_chain_conn(&tx, *id).is_err()
                || verify_head_conn(&tx, *id, &state, revision, generation).is_err();
            any_tampered |= tampered;
            let next_revision = revision.checked_add(1).ok_or("denied: revision overflow")?;
            let changed = tx
                .execute(
                    "UPDATE custody_ledger SET state='unknown', authorization_revision=?2 WHERE ledger_id=?1 AND state IN ('claimed','active') AND authorization_revision=?3 AND generation=?4",
                    params![id, next_revision, revision, generation],
                )
                .map_err(|e| e.to_string())?;
            if changed != 1 {
                return Err("denied: concurrent custody change".into());
            }
            if !tampered {
                event_conn(&tx, *id, "unknown", next_revision, generation)?;
            }
        }
        let moved = ids.len();
        tx.commit().map_err(|e| e.to_string())?;
        // Quarantine committed (even if tampering is reported below):
        // old tuples are unknown, so the fence may reopen for regrant.
        self.conn
            .execute(
                "UPDATE custody_meta SET v='open' WHERE k='startup_fence'",
                [],
            )
            .map_err(|e| e.to_string())?;
        if any_tampered {
            return Err("denied: custody event chain tampered; failed closed to unknown".into());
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
        let unknown = CustodyClaim {
            revision: 2,
            ..c.clone()
        };
        assert!(
            l.regrant(&c, MANIFEST, MANIFEST).is_err(),
            "stale pre-restore tuple"
        );
        let next = l.regrant(&unknown, MANIFEST, MANIFEST).unwrap();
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

    #[test]
    fn stale_regrant_after_revoke_regrant_revoke_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        let revoked = l.revoke(&c).unwrap();
        let next = l.regrant(&revoked, MANIFEST, MANIFEST).unwrap();
        let revoked2 = l.revoke(&next).unwrap();
        assert!(l.regrant(&c, MANIFEST, MANIFEST).is_err(), "original claim");
        assert!(
            l.regrant(&revoked, MANIFEST, MANIFEST).is_err(),
            "stale revoked"
        );
        assert!(
            l.regrant(&next, MANIFEST, MANIFEST).is_err(),
            "stale active tuple"
        );
        let next2 = l.regrant(&revoked2, MANIFEST, MANIFEST).unwrap();
        assert_eq!((next2.generation, next2.revision), (3, 5));
        assert!(l.authorize_dispatch(&next2).is_ok());
    }

    #[test]
    fn cold_restore_tampered_first_row_still_quarantines_all_rows() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c1 = l.claim(&req("a", "s1", "p1")).unwrap();
        let c2 = l.claim(&req("a", "s2", "p2")).unwrap();
        l.conn
            .execute(
                "UPDATE custody_events SET kind='regrant' WHERE ledger_id=?1",
                params![c1.ledger_id],
            )
            .unwrap();
        assert!(l.cold_restore().is_err());
        assert!(l.authorize_dispatch(&c1).is_err());
        assert!(
            l.authorize_dispatch(&c2).is_err(),
            "later row must not stay active"
        );
        // Tampered chain must not be regrantable; clean unknown row is, with exact tuple.
        assert!(
            l.regrant(
                &CustodyClaim {
                    revision: 2,
                    ..c1.clone()
                },
                MANIFEST,
                MANIFEST
            )
            .is_err()
        );
        let next = l
            .regrant(
                &CustodyClaim {
                    revision: 2,
                    ..c2.clone()
                },
                MANIFEST,
                MANIFEST,
            )
            .unwrap();
        assert!(l.authorize_dispatch(&next).is_ok());
    }

    #[test]
    fn event_insert_failure_rolls_back_claim_and_revoke() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        l.conn.execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON custody_events BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
        assert!(l.claim(&req("a", "s1", "p1")).is_err());
        l.conn.execute_batch("DROP TRIGGER fail_event;").unwrap();
        let c = l
            .claim(&req("a", "s1", "p1"))
            .expect("claim row must have rolled back");
        l.conn.execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON custody_events BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
        assert!(l.revoke(&c).is_err());
        l.conn.execute_batch("DROP TRIGGER fail_event;").unwrap();
        assert!(
            l.authorize_dispatch(&c).is_ok(),
            "revoke must have rolled back"
        );
        assert!(l.verify_chain(c.ledger_id).is_ok());
        assert!(l.revoke(&c).is_ok());
    }

    #[test]
    fn origin_must_be_exact_canonical_https_origin() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        for (i, origin) in [
            "https://example.invalid@evil.invalid",
            "https://example.invalid/path",
            "https://example.invalid?x=1",
            "https://example.invalid#frag",
            "https://EXAMPLE.invalid",
            "https://example.invalid:443",
            "https://user:pass@example.invalid",
            "https://",
        ]
        .iter()
        .enumerate()
        {
            let session = format!("s{i}");
            let profile = format!("p{i}");
            let mut r = req("a", &session, &profile);
            r.origin = origin;
            assert!(l.claim(&r).is_err(), "origin {origin} must deny");
        }
        let mut r = req("a", "s-ok", "p-ok");
        r.origin = "https://example.invalid:8443";
        assert!(l.claim(&r).is_ok());
    }

    #[test]
    fn concurrent_regrant_two_connections_exactly_one_winner() {
        let path = std::env::temp_dir().join(format!("custody-race-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let revoked = {
            let mut l = CustodyLedger::open(&path).unwrap();
            let c = l.claim(&req("a", "s1", "p1")).unwrap();
            l.revoke(&c).unwrap()
        };
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut handles = Vec::new();
        for _ in 0..2 {
            let path = path.clone();
            let revoked = revoked.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                let mut l = CustodyLedger::open(&path).unwrap();
                barrier.wait();
                l.regrant(&revoked, MANIFEST, MANIFEST)
                    .map(|c| (c.generation, c.revision))
            }));
        }
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        assert_eq!(
            results.iter().filter(|r| r.is_ok()).count(),
            1,
            "{results:?}"
        );
        let l = CustodyLedger::open(&path).unwrap();
        assert!(l.verify_chain(revoked.ledger_id).is_ok());
        drop(l);
        let _ = std::fs::remove_file(&path);
    }
    #[test]
    fn profile_bound_to_owner_and_agent_not_agent_label_alone() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        l.revoke(&c).unwrap();
        let mut other_owner = req("a", "s2", "p1");
        other_owner.owner = "owner-b";
        assert!(
            l.claim(&other_owner).is_err(),
            "same agent label, different owner must not reuse profile"
        );
    }

    #[test]
    fn truncated_history_head_mismatch_denies_regrant() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("a", "s1", "p1")).unwrap();
        let revoked = l.revoke(&c).unwrap();
        l.conn
            .execute(
                "DELETE FROM custody_events WHERE ledger_id=?1 AND seq=2",
                params![c.ledger_id],
            )
            .unwrap();
        assert!(
            l.verify_chain(c.ledger_id).is_ok(),
            "internal continuity alone passes truncation"
        );
        assert!(
            l.regrant(&revoked, MANIFEST, MANIFEST).is_err(),
            "head claim/rev1 must not authorize regrant from revoked/rev2"
        );
    }

    #[test]
    fn failed_cold_restore_keeps_startup_fence_closed_until_retry_succeeds() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c1 = l.claim(&req("a", "s1", "p1")).unwrap();
        let _c2 = l.claim(&req("a", "s2", "p2")).unwrap();
        l.conn.execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON custody_events BEGIN SELECT RAISE(ABORT,'injected'); END;").unwrap();
        assert!(l.cold_restore().is_err());
        l.conn.execute_batch("DROP TRIGGER fail_event;").unwrap();
        assert!(
            l.authorize_dispatch(&c1).is_err(),
            "rolled-back cold restore must not leave dispatch open"
        );
        assert!(
            l.claim(&req("a", "s3", "p3")).is_err(),
            "new claim while fence closed"
        );
        assert_eq!(l.cold_restore().unwrap(), 2);
        assert!(
            l.authorize_dispatch(&c1).is_err(),
            "unknown pause-no-resume"
        );
        let next = l
            .regrant(
                &CustodyClaim {
                    revision: 2,
                    ..c1.clone()
                },
                MANIFEST,
                MANIFEST,
            )
            .unwrap();
        assert!(l.authorize_dispatch(&next).is_ok());
    }

    #[test]
    fn browser_custody_ingest_consumes_exactly_once_cas() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("agent-a", "s-ingest", "p-ingest")).unwrap();
        let consumed = l.ingest_result(&c).unwrap();
        assert_eq!(consumed.generation, c.generation);
        assert_eq!(consumed.revision, c.revision + 1);
        assert!(l.ingest_result(&c).is_err(), "replay of old tuple denied");
        assert!(l.ingest_result(&consumed).is_err(), "double ingest denied");
        assert!(
            l.authorize_dispatch(&c).is_err(),
            "consumed cannot dispatch"
        );
        l.verify_chain(c.ledger_id).unwrap();
    }
}

#[cfg(test)]
mod broker_tests {
    use super::*;
    const M: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    fn req<'a>(session: &'a str, profile: &'a str) -> ClaimRequest<'a> {
        ClaimRequest {
            owner: "owner",
            agent: "a",
            session,
            profile,
            origin: "https://example.invalid",
            manifest_sha256: M,
            expected_manifest_sha256: M,
        }
    }
    #[test]
    fn browser_broker_reservation_permit_and_result_digest_cas() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c = l.claim(&req("s-broker", "p-broker")).unwrap();
        // Epoch 0 / wrong manifest denied.
        assert!(l.reserve_dispatch(&c, M, 0).is_err());
        assert!(l.reserve_dispatch(&c, &"b".repeat(64), 1).is_err());
        let permit = l.reserve_dispatch(&c, M, 3).unwrap();
        assert_eq!(permit.signer_epoch(), 3);
        assert_eq!(permit.generation(), c.generation);
        assert!(!permit.nonce().is_empty());
        // Second reservation for same tuple loses (atomic CAS).
        assert!(l.reserve_dispatch(&c, M, 3).is_err());
        let digest = "c".repeat(64);
        // Malformed digest denied, reservation stays live.
        assert!(l.ingest_result_digest(&c, &permit, "xyz").is_err());
        let consumed = l.ingest_result_digest(&c, &permit, &digest).unwrap();
        assert_eq!(consumed.revision, c.revision + 1);
        assert_eq!(
            l.reservation_result_digest(&c).unwrap().as_deref(),
            Some(digest.as_str())
        );
        // Replay with same or different digest denied.
        assert!(l.ingest_result_digest(&c, &permit, &digest).is_err());
        assert!(
            l.ingest_result_digest(&c, &permit, &"d".repeat(64))
                .is_err()
        );
        l.verify_chain(c.ledger_id).unwrap();
    }
    #[test]
    fn browser_broker_permit_from_other_claim_denied() {
        let mut l = CustodyLedger::open_in_memory().unwrap();
        let c1 = l.claim(&req("s-b1", "p-b1")).unwrap();
        let c2 = l.claim(&req("s-b2", "p-b2")).unwrap();
        let permit = l.reserve_dispatch(&c1, M, 1).unwrap();
        assert!(
            l.ingest_result_digest(&c2, &permit, &"e".repeat(64))
                .is_err()
        );
    }
}
