//! I1 trust-root pin format, rotation policy, and nonce receipts.
//!
//! Everything here is local mechanics that needs no external authority:
//! the *format* a trust-root pin document must take, the rotation policy
//! it must satisfy (monotonic epoch, bounded overlap window, revocation
//! that cannot roll back), and a challenge-response nonce receipt whose
//! consumption is durable so a replay is rejected. What remains external
//! is exactly the authority itself: who the publisher is, the real
//! publisher key, the reviewed anchor digest / epoch floor supplied by
//! the owner, and a live Strata runtime answering a challenge. No key is
//! invented or self-signed into trust here: a document only verifies
//! against a caller-supplied [`TrustRootAnchor`], and an empty or
//! mismatched anchor fails closed. Locally generated throwaway keys (see
//! `examples/i1_nonce_receipt.rs`) prove the mechanics with zero
//! provenance credit.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

pub const MAX_TRUST_ROOT_BYTES: usize = 64 * 1024;
pub const MAX_ROTATION_OVERLAP_SECS: i64 = 7 * 24 * 3600;
pub const MAX_CHALLENGE_TTL_SECS: i64 = 300;
const MAX_PINS: usize = 32;
const MAX_REVOKED: usize = 64;
const MAX_LIFETIME_SECS: i64 = 366 * 24 * 3600;
const MAX_RECEIPT_BYTES: usize = 16 * 1024;

/// Caller-reviewed anchor a pin document must match. The owner supplies
/// `root_id`, the minimum acceptable `epoch` (rollback floor), and
/// optionally the exact document digest out of band; this module never
/// derives trust from the document alone.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrustRootAnchor {
    pub root_id: String,
    pub min_epoch: u64,
    pub document_sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinEntry {
    pub key_id: String,
    pub publisher_id: String,
    /// Raw Ed25519 public key, 64 lowercase hex chars.
    pub public_key_hex: String,
    pub not_before: i64,
    pub not_after: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrustRootDocument {
    pub doc_version: u32,
    pub root_id: String,
    pub epoch: u64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub pins: Vec<PinEntry>,
    /// Revoked key ids, including tombstones for removed pins.
    pub revoked_key_ids: Vec<String>,
}

/// A pin document that passed format, anchor, and rotation-policy
/// checks. Private fields plus an integrity seal: it cannot be forged
/// outside this module, and the seal catches substituted values.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedTrustRoot {
    root_id: String,
    epoch: u64,
    issued_at: i64,
    expires_at: i64,
    document_sha256: String,
    pins: Vec<PinEntry>,
    revoked_key_ids: Vec<String>,
    seal: String,
}

impl VerifiedTrustRoot {
    fn compute_seal(&self) -> String {
        sha256_hex(
            format!(
                "trust-root-v1|{}|{}|{}|{}|{}",
                self.root_id, self.epoch, self.issued_at, self.expires_at, self.document_sha256
            )
            .as_bytes(),
        )
    }
    fn seal_valid(&self) -> bool {
        !self.seal.is_empty() && self.seal == self.compute_seal()
    }
    pub fn root_id(&self) -> &str {
        &self.root_id
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn document_sha256(&self) -> &str {
        &self.document_sha256
    }
    pub fn revoked_key_ids(&self) -> &[String] {
        &self.revoked_key_ids
    }
    pub fn pin_fingerprint(&self, key_id: &str) -> Option<String> {
        self.pins
            .iter()
            .find(|p| p.key_id == key_id)
            .and_then(|p| decode_hex_32(&p.public_key_hex))
            .map(|pk| public_key_fingerprint(&pk))
    }
}

/// Fingerprint an owner can compare out of band before anchoring a pin.
pub fn public_key_fingerprint(public_key: &[u8; 32]) -> String {
    sha256_hex(public_key)
}

#[derive(Clone, Debug, PartialEq, Eq)]
/// Type gate: private fields, minted only by authorize_key after seal,
/// revocation, publisher and window checks. Cannot be forged outside
/// this module; seal binds it to the exact verified document digest.
pub struct AuthorizedKey {
    key_id: String,
    publisher_id: String,
    public_key: [u8; 32],
    epoch: u64,
    not_after: i64,
    document_sha256: String,
    seal: String,
}

impl AuthorizedKey {
    fn compute_seal(&self) -> String {
        sha256_hex(
            format!(
                "tara-i1-authorized-v1|{}|{}|{}|{}|{}",
                self.key_id,
                self.publisher_id,
                hex(&self.public_key),
                self.epoch,
                self.document_sha256
            )
            .as_bytes(),
        )
    }
    pub fn seal_valid(&self) -> bool {
        !self.seal.is_empty() && self.seal == self.compute_seal()
    }
    pub fn key_id(&self) -> &str {
        &self.key_id
    }
    pub fn publisher_id(&self) -> &str {
        &self.publisher_id
    }
    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn not_after(&self) -> i64 {
        self.not_after
    }
    pub fn document_sha256(&self) -> &str {
        &self.document_sha256
    }
    /// Bridge into the existing manifest verifier's pin type. Only an
    /// authorized (non-revoked, in-window) key can become a pin.
    pub fn to_key_pin(&self) -> crate::publisher_manifest_verify::KeyPin {
        crate::publisher_manifest_verify::KeyPin {
            key_id: self.key_id.clone(),
            publisher_id: self.publisher_id.clone(),
            public_key: self.public_key,
            revoked: false,
        }
    }
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

pub(crate) fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn decode_hex_32(s: &str) -> Option<[u8; 32]> {
    if !valid_digest(s) {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, pair) in s.as_bytes().chunks_exact(2).enumerate() {
        let hi = (pair[0] as char).to_digit(16)? as u8;
        let lo = (pair[1] as char).to_digit(16)? as u8;
        out[i] = (hi << 4) | lo;
    }
    Some(out)
}

fn decode_hex_64(s: &str) -> Option<Vec<u8>> {
    if s.len() != 128
        || !s
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return None;
    }
    let mut out = Vec::with_capacity(64);
    for pair in s.as_bytes().chunks_exact(2) {
        let hi = (pair[0] as char).to_digit(16)? as u8;
        let lo = (pair[1] as char).to_digit(16)? as u8;
        out.push((hi << 4) | lo);
    }
    Some(out)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Parse and policy-check a canonical pin document against the anchor.
/// Deny reasons are stable strings; every failure fails closed.
pub fn parse_trust_root(
    bytes: &[u8],
    anchor: &TrustRootAnchor,
    now_unix: i64,
) -> Result<VerifiedTrustRoot, &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_TRUST_ROOT_BYTES {
        return Err("document-size");
    }
    let doc: TrustRootDocument = serde_json::from_slice(bytes).map_err(|_| "document-schema")?;
    match serde_json::to_vec(&doc) {
        Ok(canonical) if canonical == bytes => {}
        _ => return Err("document-non-canonical"),
    }
    if doc.doc_version != 1 {
        return Err("document-version");
    }
    if !valid_id(&doc.root_id) || doc.epoch == 0 {
        return Err("document-fields");
    }
    if doc.root_id != anchor.root_id {
        return Err("root-mismatch");
    }
    if doc.epoch < anchor.min_epoch {
        return Err("stale-epoch");
    }
    let document_sha256 = sha256_hex(bytes);
    if let Some(expected) = &anchor.document_sha256 {
        if !valid_digest(expected) || *expected != document_sha256 {
            return Err("anchor-digest-mismatch");
        }
    }
    let lifetime = doc.expires_at.checked_sub(doc.issued_at);
    if doc.expires_at <= doc.issued_at
        || lifetime.is_none_or(|l| l > MAX_LIFETIME_SECS)
        || now_unix < doc.issued_at
        || now_unix >= doc.expires_at
    {
        return Err("document-validity-window");
    }
    if doc.pins.is_empty() || doc.pins.len() > MAX_PINS {
        return Err("pin-count");
    }
    if doc.revoked_key_ids.len() > MAX_REVOKED || doc.revoked_key_ids.iter().any(|id| !valid_id(id))
    {
        return Err("revoked-fields");
    }
    let mut revoked_seen = HashSet::new();
    if doc
        .revoked_key_ids
        .iter()
        .any(|id| !revoked_seen.insert(id.as_str()))
    {
        return Err("revoked-fields");
    }
    for pin in &doc.pins {
        let key_ok =
            decode_hex_32(&pin.public_key_hex).is_some_and(|pk| pk.iter().any(|b| *b != 0));
        let pin_lifetime = pin.not_after.checked_sub(pin.not_before);
        if !valid_id(&pin.key_id)
            || !valid_id(&pin.publisher_id)
            || !key_ok
            || pin.not_after <= pin.not_before
            || pin_lifetime.is_none_or(|l| l > MAX_LIFETIME_SECS)
            || pin.not_after > doc.expires_at
        {
            return Err("pin-fields");
        }
    }
    let mut ids = HashSet::new();
    if doc.pins.iter().any(|p| !ids.insert(p.key_id.as_str())) {
        return Err("duplicate-key-id");
    }
    let mut keys = HashSet::new();
    if doc
        .pins
        .iter()
        .any(|p| !keys.insert(p.public_key_hex.as_str()))
    {
        return Err("duplicate-public-key");
    }
    check_rotation_windows(&doc)?;
    let mut root = VerifiedTrustRoot {
        root_id: doc.root_id,
        epoch: doc.epoch,
        issued_at: doc.issued_at,
        expires_at: doc.expires_at,
        document_sha256,
        pins: doc.pins,
        revoked_key_ids: doc.revoked_key_ids,
        seal: String::new(),
    };
    root.seal = root.compute_seal();
    Ok(root)
}

/// Rotation window policy per publisher, over non-revoked pins: at most
/// two keys active at once, successor overlap bounded, and no coverage
/// gap between consecutive keys (a revoked predecessor is excluded, so
/// emergency revocation may leave a gap rather than keep a bad key).
fn check_rotation_windows(doc: &TrustRootDocument) -> Result<(), &'static str> {
    let revoked: HashSet<&str> = doc.revoked_key_ids.iter().map(String::as_str).collect();
    let mut by_publisher: BTreeMap<&str, Vec<&PinEntry>> = BTreeMap::new();
    for pin in doc
        .pins
        .iter()
        .filter(|p| !revoked.contains(p.key_id.as_str()))
    {
        by_publisher
            .entry(pin.publisher_id.as_str())
            .or_default()
            .push(pin);
    }
    for pins in by_publisher.values_mut() {
        pins.sort_by(|a, b| {
            a.not_before
                .cmp(&b.not_before)
                .then_with(|| a.key_id.cmp(&b.key_id))
        });
        for pin in pins.iter() {
            let active = pins
                .iter()
                .filter(|p| p.not_before <= pin.not_before && pin.not_before < p.not_after)
                .count();
            if active > 2 {
                return Err("rotation-overlap-too-many");
            }
        }
        for pair in pins.windows(2) {
            let (prev, curr) = (pair[0], pair[1]);
            if curr.not_before < prev.not_after {
                if prev.not_after - curr.not_before > MAX_ROTATION_OVERLAP_SECS {
                    return Err("rotation-overlap-too-long");
                }
            } else if curr.not_before > prev.not_after {
                return Err("rotation-gap");
            }
        }
    }
    Ok(())
}

/// Verify a successor document against the currently trusted root:
/// epoch must advance by exactly one (no replay, skip, or rollback),
/// revocations are monotonic, a key id never changes material or
/// publisher, and dropping a still-valid pin requires revoking it.
pub fn verify_rotation(
    prev: &VerifiedTrustRoot,
    next_bytes: &[u8],
    now_unix: i64,
) -> Result<VerifiedTrustRoot, &'static str> {
    if !prev.seal_valid() {
        return Err("trust-root-seal");
    }
    let anchor = TrustRootAnchor {
        root_id: prev.root_id.clone(),
        min_epoch: 1,
        document_sha256: None,
    };
    let next = parse_trust_root(next_bytes, &anchor, now_unix)?;
    if next.epoch != prev.epoch.checked_add(1).unwrap_or(0) {
        return Err("epoch-not-next");
    }
    if next.issued_at < prev.issued_at {
        return Err("issued-before-previous");
    }
    if prev
        .revoked_key_ids
        .iter()
        .any(|id| !next.revoked_key_ids.contains(id))
    {
        return Err("revocation-rollback");
    }
    for old in &prev.pins {
        match next.pins.iter().find(|p| p.key_id == old.key_id) {
            Some(new) => {
                if new.public_key_hex != old.public_key_hex || new.publisher_id != old.publisher_id
                {
                    return Err("key-id-reuse");
                }
            }
            None => {
                if !next.revoked_key_ids.contains(&old.key_id) && old.not_after > now_unix {
                    return Err("pin-removal-unrevoked");
                }
            }
        }
    }
    Ok(next)
}

fn authorize_by_key_id(
    root: &VerifiedTrustRoot,
    key_id: &str,
    now_unix: i64,
) -> Result<AuthorizedKey, &'static str> {
    if !root.seal_valid() {
        return Err("trust-root-seal");
    }
    // Revocation wins over every other check, including a tombstone
    // whose pin was removed: a revoked key is never authorized again.
    if root.revoked_key_ids.iter().any(|id| id == key_id) {
        return Err("revoked-key");
    }
    let pin = root
        .pins
        .iter()
        .find(|p| p.key_id == key_id)
        .ok_or("unknown-key")?;
    if now_unix < pin.not_before || now_unix >= pin.not_after {
        return Err("key-not-active");
    }
    let public_key = decode_hex_32(&pin.public_key_hex).ok_or("pin-fields")?;
    let mut auth = AuthorizedKey {
        key_id: pin.key_id.clone(),
        publisher_id: pin.publisher_id.clone(),
        public_key,
        epoch: root.epoch,
        not_after: pin.not_after,
        document_sha256: root.document_sha256.clone(),
        seal: String::new(),
    };
    auth.seal = auth.compute_seal();
    Ok(auth)
}

/// Authorize one pinned key for one publisher at one instant.
pub fn authorize_key(
    root: &VerifiedTrustRoot,
    key_id: &str,
    publisher_id: &str,
    now_unix: i64,
) -> Result<AuthorizedKey, &'static str> {
    let auth = authorize_by_key_id(root, key_id, now_unix)?;
    if auth.publisher_id() != publisher_id {
        return Err("publisher-mismatch");
    }
    Ok(auth)
}

/// Signed rotation: successor must be signed by a currently authorized
/// (non-revoked, in-window) key from the previous root over the exact
/// successor bytes. Unsigned successor is denied in production path.
pub fn verify_rotation_signed(
    prev: &VerifiedTrustRoot,
    next_bytes: &[u8],
    signer_key_id: &str,
    signature_hex: &str,
    now_unix: i64,
) -> Result<VerifiedTrustRoot, &'static str> {
    let auth = authorize_by_key_id(prev, signer_key_id, now_unix)?;
    if !auth.seal_valid() {
        return Err("authorized-seal");
    }
    let signature = decode_hex_64(signature_hex).ok_or("rotation-signature")?;
    let payload = format!(
        "tara-i1-rotation-v1|{}|{}",
        prev.epoch,
        sha256_hex(next_bytes)
    );
    ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &auth.public_key()[..])
        .verify(payload.as_bytes(), &signature)
        .map_err(|_| "rotation-signature")?;
    verify_rotation(prev, next_bytes, now_unix)
}

pub fn rotation_signing_payload(prev_epoch: u64, next_bytes: &[u8]) -> Vec<u8> {
    format!(
        "tara-i1-rotation-v1|{}|{}",
        prev_epoch,
        sha256_hex(next_bytes)
    )
    .into_bytes()
}

/// Production loader: anchor digest is REQUIRED (no optional anchor in
/// production), files must be owner-only, symlinks rejected.
pub fn load_production_trust_root(
    document_path: &Path,
    anchor: &TrustRootAnchor,
    now_unix: i64,
) -> Result<VerifiedTrustRoot, &'static str> {
    let digest = anchor
        .document_sha256
        .as_deref()
        .ok_or("anchor-digest-required")?;
    if !valid_digest(digest) || anchor.min_epoch == 0 || !valid_id(&anchor.root_id) {
        return Err("anchor-fields");
    }
    let meta = std::fs::symlink_metadata(document_path).map_err(|_| "trust-root-io")?;
    if meta.file_type().is_symlink() || !meta.is_file() {
        return Err("trust-root-symlink");
    }
    use std::os::unix::fs::PermissionsExt;
    if meta.permissions().mode() & 0o077 != 0 {
        return Err("trust-root-permissions");
    }
    let bytes = std::fs::read(document_path).map_err(|_| "trust-root-io")?;
    if sha256_hex(&bytes) != digest {
        return Err("anchor-digest-mismatch");
    }
    parse_trust_root(&bytes, anchor, now_unix)
}

/// Production Strata gate: when TARA_I1_TRUST_ROOT + anchor env are set,
/// inference must present an authorized key; malformed config fails
/// closed. Returns Ok(true) when gate enforced and passed, Ok(false)
/// when not configured (caller logs provenance credit 0).
pub fn production_strata_gate(now_unix: i64) -> Result<bool, &'static str> {
    let doc = std::env::var("TARA_I1_TRUST_ROOT")
        .ok()
        .filter(|v| !v.is_empty());
    let root_id = std::env::var("TARA_I1_ROOT_ID")
        .ok()
        .filter(|v| !v.is_empty());
    let digest = std::env::var("TARA_I1_ANCHOR_SHA256")
        .ok()
        .filter(|v| !v.is_empty());
    let key_id = std::env::var("TARA_I1_KEY_ID")
        .ok()
        .filter(|v| !v.is_empty());
    let publisher = std::env::var("TARA_I1_PUBLISHER_ID")
        .ok()
        .filter(|v| !v.is_empty());
    let min_epoch_raw = std::env::var("TARA_I1_MIN_EPOCH")
        .ok()
        .filter(|v| !v.is_empty());
    strata_gate_from_env(
        [doc, root_id, digest, key_id, publisher, min_epoch_raw],
        now_unix,
    )
}

/// Pure core of the production gate: all six TARA_I1_* values are
/// all-or-nothing. Any proper subset (including MIN_EPOCH alone) fails
/// closed as partial config; none set is unconfigured credit0. Split
/// from env reading so the matrix is unit-testable without env races.
fn strata_gate_from_env(env: [Option<String>; 6], now_unix: i64) -> Result<bool, &'static str> {
    let [doc, root_id, digest, key_id, publisher, min_epoch_raw] = env;
    match (doc, root_id, digest, key_id, publisher, min_epoch_raw) {
        (None, None, None, None, None, None) => Ok(false),
        (
            Some(doc),
            Some(root_id),
            Some(digest),
            Some(key_id),
            Some(publisher),
            Some(min_epoch_raw),
        ) => {
            let min_epoch: u64 = min_epoch_raw
                .parse()
                .ok()
                .filter(|v| *v > 0)
                .ok_or("anchor-fields")?;
            let anchor = TrustRootAnchor {
                root_id,
                min_epoch,
                document_sha256: Some(digest),
            };
            let root = load_production_trust_root(Path::new(&doc), &anchor, now_unix)?;
            let auth = authorize_key(&root, &key_id, &publisher, now_unix)?;
            if !auth.seal_valid() {
                return Err("authorized-seal");
            }
            Ok(true)
        }
        _ => Err("i1-gate-partial-config"),
    }
}

// ---------------------------------------------------------------------
// Nonce challenge-response receipt
// ---------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NonceChallenge {
    pub challenge_id: String,
    /// 32 random bytes, lowercase hex. Single-use: see FileNonceLedger.
    pub nonce_hex: String,
    pub manifest_sha256: String,
    pub model_sha256: String,
    pub bounded_run_id: String,
    pub issued_at: i64,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NonceReceipt {
    pub challenge_id: String,
    pub nonce_hex: String,
    pub key_id: String,
    pub manifest_sha256: String,
    pub model_sha256: String,
    pub bounded_run_id: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub input_bytes: u64,
    pub output_tokens: u64,
    pub runtime_ms: u64,
    pub started_at: i64,
    pub finished_at: i64,
    /// Ed25519 signature over the domain-separated receipt payload.
    pub signature_hex: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewedRunLimits {
    pub max_input_bytes: u64,
    pub max_output_tokens: u64,
    pub max_runtime_ms: u64,
}

fn challenge_id_for(nonce_hex: &str, manifest: &str, model: &str, run: &str) -> String {
    sha256_hex(format!("tara-i1-challenge-v1|{nonce_hex}|{manifest}|{model}|{run}").as_bytes())
        [..32]
        .to_string()
}

fn challenge_fields_valid(c: &NonceChallenge) -> bool {
    valid_digest(&c.nonce_hex)
        && valid_digest(&c.manifest_sha256)
        && valid_digest(&c.model_sha256)
        && valid_id(&c.bounded_run_id)
        && c.expires_at
            .checked_sub(c.issued_at)
            .is_some_and(|d| d > 0 && d <= MAX_CHALLENGE_TTL_SECS)
        && c.challenge_id
            == challenge_id_for(
                &c.nonce_hex,
                &c.manifest_sha256,
                &c.model_sha256,
                &c.bounded_run_id,
            )
}

/// Issue a fresh single-use challenge for one bounded run. The nonce is
/// 32 bytes from the OS RNG; the challenge binds the exact manifest and
/// model digests the receipt must answer for.
pub fn issue_challenge(
    manifest_sha256: &str,
    model_sha256: &str,
    bounded_run_id: &str,
    now_unix: i64,
    ttl_secs: i64,
) -> Result<NonceChallenge, &'static str> {
    if !(1..=MAX_CHALLENGE_TTL_SECS).contains(&ttl_secs) {
        return Err("challenge-ttl");
    }
    if !valid_digest(manifest_sha256) || !valid_digest(model_sha256) || !valid_id(bounded_run_id) {
        return Err("challenge-fields");
    }
    let mut nonce = [0u8; 32];
    ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut nonce)
        .map_err(|_| "challenge-rng")?;
    let nonce_hex = hex(&nonce);
    Ok(NonceChallenge {
        challenge_id: challenge_id_for(&nonce_hex, manifest_sha256, model_sha256, bounded_run_id),
        nonce_hex,
        manifest_sha256: manifest_sha256.to_string(),
        model_sha256: model_sha256.to_string(),
        bounded_run_id: bounded_run_id.to_string(),
        issued_at: now_unix,
        expires_at: now_unix.checked_add(ttl_secs).ok_or("challenge-ttl")?,
    })
}

fn receipt_payload(r: &NonceReceipt) -> Vec<u8> {
    format!(
        "tara-i1-nonce-receipt-v1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        r.challenge_id,
        r.nonce_hex,
        r.key_id,
        r.manifest_sha256,
        r.model_sha256,
        r.bounded_run_id,
        r.input_sha256,
        r.output_sha256,
        r.input_bytes,
        r.output_tokens,
        r.runtime_ms,
        r.started_at,
        r.finished_at
    )
    .into_bytes()
}

/// Signer side: answer a challenge with the run's digests and counters.
/// The signing key is supplied by the caller (a locally generated
/// throwaway key proves mechanics; the real publisher/runtime key is
/// external authority and is never created here).
#[allow(clippy::too_many_arguments)]
pub fn sign_nonce_receipt(
    challenge: &NonceChallenge,
    key_id: &str,
    pkcs8: &[u8],
    input_sha256: &str,
    output_sha256: &str,
    input_bytes: u64,
    output_tokens: u64,
    runtime_ms: u64,
    started_at: i64,
    finished_at: i64,
) -> Result<NonceReceipt, &'static str> {
    if !challenge_fields_valid(challenge) {
        return Err("challenge-fields");
    }
    if !valid_id(key_id)
        || !valid_digest(input_sha256)
        || !valid_digest(output_sha256)
        || input_bytes == 0
        || output_tokens == 0
        || runtime_ms == 0
        || started_at < challenge.issued_at
        || finished_at < started_at
        || finished_at > challenge.expires_at
    {
        return Err("receipt-fields");
    }
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| "signer-key")?;
    let mut receipt = NonceReceipt {
        challenge_id: challenge.challenge_id.clone(),
        nonce_hex: challenge.nonce_hex.clone(),
        key_id: key_id.to_string(),
        manifest_sha256: challenge.manifest_sha256.clone(),
        model_sha256: challenge.model_sha256.clone(),
        bounded_run_id: challenge.bounded_run_id.clone(),
        input_sha256: input_sha256.to_string(),
        output_sha256: output_sha256.to_string(),
        input_bytes,
        output_tokens,
        runtime_ms,
        started_at,
        finished_at,
        signature_hex: String::new(),
    };
    receipt.signature_hex = hex(pair.sign(&receipt_payload(&receipt)).as_ref());
    Ok(receipt)
}

pub fn receipt_to_json(receipt: &NonceReceipt) -> Vec<u8> {
    serde_json::to_vec(receipt).unwrap_or_default()
}

pub fn parse_nonce_receipt(bytes: &[u8]) -> Result<NonceReceipt, &'static str> {
    if bytes.is_empty() || bytes.len() > MAX_RECEIPT_BYTES {
        return Err("receipt-size");
    }
    let receipt: NonceReceipt = serde_json::from_slice(bytes).map_err(|_| "receipt-schema")?;
    match serde_json::to_vec(&receipt) {
        Ok(canonical) if canonical == bytes => Ok(receipt),
        _ => Err("receipt-non-canonical"),
    }
}

/// Durable single-use nonce ledger: one consumed-nonce hash per line,
/// owner-only file, append + fsync before a receipt is accepted, and
/// the file is re-read under an exclusive lock on every consumption so
/// a replay through another process or instance is still rejected.
/// A malformed or group/world-readable ledger fails closed.
pub struct FileNonceLedger {
    path: PathBuf,
    consumed: HashSet<String>,
}

fn parse_ledger(contents: &str) -> Result<HashSet<String>, &'static str> {
    let mut consumed = HashSet::new();
    for line in contents.lines() {
        let mut parts = line.split(' ');
        let (Some("v1"), Some(nonce_hash), Some(challenge_id), Some(at), None) = (
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
            parts.next(),
        ) else {
            return Err("ledger-malformed");
        };
        if !valid_digest(nonce_hash)
            || !valid_id(challenge_id)
            || at.parse::<i64>().is_err()
            || !consumed.insert(nonce_hash.to_string())
        {
            return Err("ledger-malformed");
        }
    }
    Ok(consumed)
}

impl FileNonceLedger {
    pub fn open(path: &Path) -> Result<Self, &'static str> {
        use std::os::unix::fs::OpenOptionsExt;
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
        {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("ledger-io"),
        }
        let metadata = std::fs::metadata(path).map_err(|_| "ledger-io")?;
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err("ledger-permissions");
        }
        let contents = std::fs::read_to_string(path).map_err(|_| "ledger-io")?;
        Ok(Self {
            path: path.to_path_buf(),
            consumed: parse_ledger(&contents)?,
        })
    }

    pub fn consumed_count(&self) -> usize {
        self.consumed.len()
    }

    /// Verify a receipt end to end and consume its nonce exactly once.
    /// Every denial leaves the nonce unburned; only a fully valid
    /// receipt is appended (and fsynced) before success is returned.
    pub fn verify_and_consume(
        &mut self,
        root: &VerifiedTrustRoot,
        challenge: &NonceChallenge,
        receipt: &NonceReceipt,
        limits: &ReviewedRunLimits,
        now_unix: i64,
    ) -> Result<(), &'static str> {
        if !challenge_fields_valid(challenge) {
            return Err("challenge-fields");
        }
        if receipt.challenge_id != challenge.challenge_id
            || receipt.nonce_hex != challenge.nonce_hex
            || receipt.manifest_sha256 != challenge.manifest_sha256
            || receipt.model_sha256 != challenge.model_sha256
            || receipt.bounded_run_id != challenge.bounded_run_id
        {
            return Err("receipt-challenge-mismatch");
        }
        if now_unix < challenge.issued_at || now_unix >= challenge.expires_at {
            return Err("challenge-expired");
        }
        if !valid_id(&receipt.key_id)
            || !valid_digest(&receipt.input_sha256)
            || !valid_digest(&receipt.output_sha256)
            || receipt.input_bytes == 0
            || receipt.output_tokens == 0
            || receipt.runtime_ms == 0
            || receipt.started_at < challenge.issued_at
            || receipt.finished_at < receipt.started_at
            || receipt.finished_at > challenge.expires_at
            || receipt.finished_at > now_unix
        {
            return Err("receipt-fields");
        }
        if limits.max_input_bytes == 0
            || limits.max_output_tokens == 0
            || limits.max_runtime_ms == 0
            || receipt.input_bytes > limits.max_input_bytes
            || receipt.output_tokens > limits.max_output_tokens
            || receipt.runtime_ms > limits.max_runtime_ms
        {
            return Err("receipt-reviewed-bounds");
        }
        // Key must be pinned, unrevoked in the current root, and have
        // been in-window when the run finished.
        let auth = authorize_by_key_id(root, &receipt.key_id, receipt.finished_at)?;
        let signature = decode_hex_64(&receipt.signature_hex).ok_or("receipt-signature")?;
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &auth.public_key()[..])
            .verify(&receipt_payload(receipt), &signature)
            .map_err(|_| "receipt-signature")?;
        self.consume(&receipt.nonce_hex, &receipt.challenge_id, now_unix)
    }

    fn consume(
        &mut self,
        nonce_hex: &str,
        challenge_id: &str,
        now_unix: i64,
    ) -> Result<(), &'static str> {
        let nonce_hash = sha256_hex(nonce_hex.as_bytes());
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .append(true)
            .open(&self.path)
            .map_err(|_| "ledger-io")?;
        file.lock().map_err(|_| "ledger-io")?;
        // Re-read under the lock: another instance may have consumed
        // this nonce since this ledger was opened.
        file.seek(SeekFrom::Start(0)).map_err(|_| "ledger-io")?;
        let mut contents = String::new();
        file.read_to_string(&mut contents)
            .map_err(|_| "ledger-io")?;
        let on_disk = parse_ledger(&contents)?;
        if on_disk.contains(&nonce_hash) || self.consumed.contains(&nonce_hash) {
            self.consumed = on_disk;
            return Err("nonce-replay");
        }
        writeln!(file, "v1 {nonce_hash} {challenge_id} {now_unix}").map_err(|_| "ledger-io")?;
        file.sync_all().map_err(|_| "ledger-io")?;
        self.consumed = on_disk;
        self.consumed.insert(nonce_hash);
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicU64, Ordering};

    struct Key {
        pkcs8: Vec<u8>,
        public: [u8; 32],
    }
    fn key() -> Key {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let mut public = [0u8; 32];
        public.copy_from_slice(pair.public_key().as_ref());
        Key {
            pkcs8: pkcs8.as_ref().to_vec(),
            public,
        }
    }
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn pin(id: &str, k: &Key, not_before: i64, not_after: i64) -> PinEntry {
        PinEntry {
            key_id: id.into(),
            publisher_id: "pub-1".into(),
            public_key_hex: hex(&k.public),
            not_before,
            not_after,
        }
    }
    fn doc(epoch: u64, pins: Vec<PinEntry>, revoked: Vec<String>) -> TrustRootDocument {
        TrustRootDocument {
            doc_version: 1,
            root_id: "tara-i1-root".into(),
            epoch,
            issued_at: 9_000,
            expires_at: 60_000,
            pins,
            revoked_key_ids: revoked,
        }
    }
    fn anchor(min_epoch: u64) -> TrustRootAnchor {
        TrustRootAnchor {
            root_id: "tara-i1-root".into(),
            min_epoch,
            document_sha256: None,
        }
    }
    fn bytes(d: &TrustRootDocument) -> Vec<u8> {
        serde_json::to_vec(d).unwrap()
    }
    fn tmp_ledger(name: &str) -> std::path::PathBuf {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::SeqCst);
        std::env::temp_dir().join(format!(
            "tara-i1-ledger-{}-{name}-{n}.log",
            std::process::id()
        ))
    }
    fn manifest_digest() -> String {
        sha256_hex(b"manifest")
    }
    fn model_digest() -> String {
        sha256_hex(b"model")
    }
    fn limits() -> ReviewedRunLimits {
        ReviewedRunLimits {
            max_input_bytes: 1024,
            max_output_tokens: 128,
            max_runtime_ms: 1_000,
        }
    }
    /// Verified root (epoch 1, key-1 active 9_000..20_000), its key,
    /// a challenge issued at 10_000 and a receipt signed for it.
    fn signed_fixture() -> (VerifiedTrustRoot, Key, NonceChallenge, NonceReceipt) {
        let k = key();
        let d = doc(1, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let root = parse_trust_root(&bytes(&d), &anchor(1), 10_000).unwrap();
        let challenge =
            issue_challenge(&manifest_digest(), &model_digest(), "run-1", 10_000, 300).unwrap();
        let receipt = sign_nonce_receipt(
            &challenge,
            "key-1",
            &k.pkcs8,
            &sha256_hex(b"in"),
            &sha256_hex(b"out"),
            512,
            64,
            500,
            10_010,
            10_020,
        )
        .unwrap();
        (root, k, challenge, receipt)
    }

    #[test]
    fn valid_pin_document_parses_with_anchor_digest_and_fingerprint() {
        let k = key();
        let d = doc(3, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let raw = bytes(&d);
        let mut a = anchor(3);
        a.document_sha256 = Some(sha256_hex(&raw));
        let root = parse_trust_root(&raw, &a, 10_000).unwrap();
        assert_eq!(root.root_id(), "tara-i1-root");
        assert_eq!(root.epoch(), 3);
        assert_eq!(root.document_sha256(), sha256_hex(&raw));
        assert_eq!(
            root.pin_fingerprint("key-1"),
            Some(public_key_fingerprint(&k.public))
        );
        assert_eq!(root.pin_fingerprint("nope"), None);
        let auth = authorize_key(&root, "key-1", "pub-1", 10_000).unwrap();
        assert_eq!(auth.public_key(), k.public);
        assert_eq!(auth.epoch(), 3);
        assert!(auth.seal_valid());
    }

    #[test]
    fn anchor_mismatch_stale_epoch_and_wrong_root_denied() {
        let k = key();
        let raw = bytes(&doc(2, vec![pin("key-1", &k, 9_000, 20_000)], vec![]));
        let mut a = anchor(1);
        a.document_sha256 = Some(sha256_hex(b"other-doc"));
        assert_eq!(
            parse_trust_root(&raw, &a, 10_000).err(),
            Some("anchor-digest-mismatch")
        );
        assert_eq!(
            parse_trust_root(&raw, &anchor(3), 10_000).err(),
            Some("stale-epoch")
        );
        let mut a = anchor(1);
        a.root_id = "other-root".into();
        assert_eq!(
            parse_trust_root(&raw, &a, 10_000).err(),
            Some("root-mismatch")
        );
        // Expired / not-yet-issued document.
        assert_eq!(
            parse_trust_root(&raw, &anchor(1), 8_999).err(),
            Some("document-validity-window")
        );
        assert_eq!(
            parse_trust_root(&raw, &anchor(1), 60_000).err(),
            Some("document-validity-window")
        );
    }

    #[test]
    fn non_canonical_unknown_oversized_and_duplicate_pins_denied() {
        let k = key();
        let d = doc(1, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let pretty = serde_json::to_vec_pretty(&d).unwrap();
        assert_eq!(
            parse_trust_root(&pretty, &anchor(1), 10_000).err(),
            Some("document-non-canonical")
        );
        let unknown = String::from_utf8(bytes(&d))
            .unwrap()
            .replacen('{', "{\"extra\":1,", 1)
            .into_bytes();
        assert_eq!(
            parse_trust_root(&unknown, &anchor(1), 10_000).err(),
            Some("document-schema")
        );
        let oversized = vec![b' '; MAX_TRUST_ROOT_BYTES + 1];
        assert_eq!(
            parse_trust_root(&oversized, &anchor(1), 10_000).err(),
            Some("document-size")
        );
        // Duplicate key_id, and same key material under a second id.
        let dup_id = doc(
            1,
            vec![
                pin("key-1", &k, 9_000, 20_000),
                pin("key-1", &key(), 19_000, 30_000),
            ],
            vec![],
        );
        assert_eq!(
            parse_trust_root(&bytes(&dup_id), &anchor(1), 10_000).err(),
            Some("duplicate-key-id")
        );
        let dup_key = doc(
            1,
            vec![
                pin("key-1", &k, 9_000, 20_000),
                pin("key-2", &k, 19_000, 30_000),
            ],
            vec![],
        );
        assert_eq!(
            parse_trust_root(&bytes(&dup_key), &anchor(1), 10_000).err(),
            Some("duplicate-public-key")
        );
        // Zero key and uppercase hex are not valid pin material.
        let mut bad = pin("key-1", &k, 9_000, 20_000);
        bad.public_key_hex = "00".repeat(32);
        assert_eq!(
            parse_trust_root(&bytes(&doc(1, vec![bad], vec![])), &anchor(1), 10_000).err(),
            Some("pin-fields")
        );
        let mut bad = pin("key-1", &k, 9_000, 20_000);
        bad.public_key_hex = bad.public_key_hex.to_uppercase();
        assert_eq!(
            parse_trust_root(&bytes(&doc(1, vec![bad], vec![])), &anchor(1), 10_000).err(),
            Some("pin-fields")
        );
    }

    #[test]
    fn overlap_window_bounded_gap_and_triple_overlap_denied() {
        let (k1, k2, k3) = (key(), key(), key());
        // Overlap longer than the policy maximum.
        let mut long = doc(
            1,
            vec![
                pin(
                    "key-1",
                    &k1,
                    9_000,
                    9_000 + MAX_ROTATION_OVERLAP_SECS + 2_000,
                ),
                pin("key-2", &k2, 10_000, 30_000),
            ],
            vec![],
        );
        long.expires_at = 700_000;
        assert_eq!(
            parse_trust_root(&bytes(&long), &anchor(1), 10_000).err(),
            Some("rotation-overlap-too-long")
        );
        // Successor starts after predecessor ends: unplanned gap.
        let gap = doc(
            1,
            vec![
                pin("key-1", &k1, 9_000, 20_000),
                pin("key-2", &k2, 20_001, 30_000),
            ],
            vec![],
        );
        assert_eq!(
            parse_trust_root(&bytes(&gap), &anchor(1), 10_000).err(),
            Some("rotation-gap")
        );
        // Gap is allowed when the predecessor was revoked (emergency).
        let emergency = doc(
            1,
            vec![
                pin("key-1", &k1, 9_000, 20_000),
                pin("key-2", &k2, 25_000, 35_000),
            ],
            vec!["key-1".into()],
        );
        assert!(parse_trust_root(&bytes(&emergency), &anchor(1), 10_000).is_ok());
        // Three simultaneously active keys for one publisher.
        let triple = doc(
            1,
            vec![
                pin("key-1", &k1, 9_000, 20_000),
                pin("key-2", &k2, 19_000, 30_000),
                pin("key-3", &k3, 19_500, 35_000),
            ],
            vec![],
        );
        assert_eq!(
            parse_trust_root(&bytes(&triple), &anchor(1), 10_000).err(),
            Some("rotation-overlap-too-many")
        );
        // Bounded overlap is the normal rotation shape.
        let ok = doc(
            1,
            vec![
                pin("key-1", &k1, 9_000, 20_000),
                pin("key-2", &k2, 19_000, 30_000),
            ],
            vec![],
        );
        assert!(parse_trust_root(&bytes(&ok), &anchor(1), 10_000).is_ok());
    }

    #[test]
    fn revoked_unknown_wrong_publisher_and_inactive_keys_denied() {
        let k = key();
        let d = doc(
            1,
            vec![pin("key-1", &k, 9_000, 20_000)],
            vec!["key-1".into()],
        );
        let root = parse_trust_root(&bytes(&d), &anchor(1), 10_000).unwrap();
        assert_eq!(
            authorize_key(&root, "key-1", "pub-1", 10_000).err(),
            Some("revoked-key")
        );
        assert_eq!(
            authorize_key(&root, "key-9", "pub-1", 10_000).err(),
            Some("unknown-key")
        );
        let d = doc(1, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let root = parse_trust_root(&bytes(&d), &anchor(1), 10_000).unwrap();
        assert_eq!(
            authorize_key(&root, "key-1", "pub-2", 10_000).err(),
            Some("publisher-mismatch")
        );
        assert_eq!(
            authorize_key(&root, "key-1", "pub-1", 8_999).err(),
            Some("key-not-active")
        );
        assert_eq!(
            authorize_key(&root, "key-1", "pub-1", 20_000).err(),
            Some("key-not-active")
        );
        assert!(authorize_key(&root, "key-1", "pub-1", 19_999).is_ok());
    }

    #[test]
    fn rotation_requires_next_epoch_and_monotonic_revocation() {
        let (k1, k2) = (key(), key());
        let prev_doc = doc(1, vec![pin("key-1", &k1, 9_000, 20_000)], vec![]);
        let prev = parse_trust_root(&bytes(&prev_doc), &anchor(1), 10_000).unwrap();
        // Normal rotation: epoch+1, successor overlaps predecessor.
        let mut next = doc(
            2,
            vec![
                pin("key-1", &k1, 9_000, 20_000),
                pin("key-2", &k2, 19_000, 30_000),
            ],
            vec![],
        );
        next.issued_at = 18_000;
        let rotated = verify_rotation(&prev, &bytes(&next), 18_500).unwrap();
        assert_eq!(rotated.epoch(), 2);
        assert!(authorize_key(&rotated, "key-2", "pub-1", 19_500).is_ok());
        // Same epoch (replay) and skipped epoch denied.
        let mut replay = next.clone();
        replay.epoch = 1;
        assert_eq!(
            verify_rotation(&prev, &bytes(&replay), 18_500).err(),
            Some("epoch-not-next")
        );
        let mut skip = next.clone();
        skip.epoch = 3;
        assert_eq!(
            verify_rotation(&prev, &bytes(&skip), 18_500).err(),
            Some("epoch-not-next")
        );
        // Revocation cannot be rolled back by a later epoch.
        let revoked_doc = doc(
            1,
            vec![pin("key-1", &k1, 9_000, 20_000)],
            vec!["key-1".into()],
        );
        let prev_revoked = parse_trust_root(&bytes(&revoked_doc), &anchor(1), 10_000).unwrap();
        let mut unrevoke = doc(2, vec![pin("key-1", &k1, 9_000, 20_000)], vec![]);
        unrevoke.issued_at = 11_000;
        assert_eq!(
            verify_rotation(&prev_revoked, &bytes(&unrevoke), 11_500).err(),
            Some("revocation-rollback")
        );
        // Key id reused with different material denied.
        let mut reuse = doc(2, vec![pin("key-1", &k2, 9_000, 30_000)], vec![]);
        reuse.issued_at = 11_000;
        assert_eq!(
            verify_rotation(&prev, &bytes(&reuse), 11_500).err(),
            Some("key-id-reuse")
        );
        // Dropping a still-valid pin without revoking it denied.
        let mut dropped = doc(2, vec![pin("key-2", &k2, 10_000, 30_000)], vec![]);
        dropped.issued_at = 11_000;
        assert_eq!(
            verify_rotation(&prev, &bytes(&dropped), 11_500).err(),
            Some("pin-removal-unrevoked")
        );
        // Dropping it with a revocation tombstone is the emergency path.
        let mut tombstone = doc(
            2,
            vec![pin("key-2", &k2, 10_000, 30_000)],
            vec!["key-1".into()],
        );
        tombstone.issued_at = 11_000;
        let rotated = verify_rotation(&prev, &bytes(&tombstone), 11_500).unwrap();
        assert_eq!(
            authorize_key(&rotated, "key-1", "pub-1", 11_500).err(),
            Some("revoked-key")
        );
    }

    #[test]
    fn challenge_issue_bounds_and_nonce_uniqueness() {
        assert_eq!(
            issue_challenge(&manifest_digest(), &model_digest(), "run-1", 10_000, 0).err(),
            Some("challenge-ttl")
        );
        assert_eq!(
            issue_challenge(
                &manifest_digest(),
                &model_digest(),
                "run-1",
                10_000,
                MAX_CHALLENGE_TTL_SECS + 1
            )
            .err(),
            Some("challenge-ttl")
        );
        assert_eq!(
            issue_challenge("zz", &model_digest(), "run-1", 10_000, 60).err(),
            Some("challenge-fields")
        );
        let a = issue_challenge(&manifest_digest(), &model_digest(), "run-1", 10_000, 60).unwrap();
        let b = issue_challenge(&manifest_digest(), &model_digest(), "run-1", 10_000, 60).unwrap();
        assert_ne!(a.nonce_hex, b.nonce_hex);
        assert_ne!(a.challenge_id, b.challenge_id);
        assert_eq!(a.nonce_hex.len(), 64);
        assert_eq!(a.expires_at, 10_060);
    }

    #[test]
    fn nonce_receipt_verifies_consumes_and_replay_rejected() {
        let (root, _k, challenge, receipt) = signed_fixture();
        let path = tmp_ledger("replay");
        let mut ledger = FileNonceLedger::open(&path).unwrap();
        assert_eq!(ledger.consumed_count(), 0);
        ledger
            .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_030)
            .unwrap();
        assert_eq!(ledger.consumed_count(), 1);
        // Exact replay on the same ledger instance.
        assert_eq!(
            ledger
                .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_031)
                .err(),
            Some("nonce-replay")
        );
        // Replay after reopening (durable consumption, not memory only).
        let mut reopened = FileNonceLedger::open(&path).unwrap();
        assert_eq!(reopened.consumed_count(), 1);
        assert_eq!(
            reopened
                .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_032)
                .err(),
            Some("nonce-replay")
        );
        // A second live instance also sees the consumption.
        let mut other = FileNonceLedger::open(&path).unwrap();
        assert_eq!(
            other
                .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_033)
                .err(),
            Some("nonce-replay")
        );
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "ledger must be owner-only");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn tampered_substituted_and_expired_receipts_denied_without_burning_nonce() {
        let (root, _k, challenge, receipt) = signed_fixture();
        let path = tmp_ledger("tamper");
        let mut ledger = FileNonceLedger::open(&path).unwrap();
        // Substituted output digest: signature no longer covers it.
        let mut bad = receipt.clone();
        bad.output_sha256 = sha256_hex(b"swapped");
        assert_eq!(
            ledger
                .verify_and_consume(&root, &challenge, &bad, &limits(), 10_030)
                .err(),
            Some("receipt-signature")
        );
        // Receipt answering a different challenge.
        let other =
            issue_challenge(&manifest_digest(), &model_digest(), "run-2", 10_000, 300).unwrap();
        assert_eq!(
            ledger
                .verify_and_consume(&root, &other, &receipt, &limits(), 10_030)
                .err(),
            Some("receipt-challenge-mismatch")
        );
        // Counters above the reviewed per-run limits.
        let mut over = receipt.clone();
        over.runtime_ms = 1_001;
        assert_eq!(
            ledger
                .verify_and_consume(&root, &challenge, &over, &limits(), 10_030)
                .err(),
            Some("receipt-reviewed-bounds")
        );
        // Verification after challenge expiry.
        assert_eq!(
            ledger
                .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_300)
                .err(),
            Some("challenge-expired")
        );
        // None of the denials burned the nonce: the real receipt still lands.
        assert_eq!(ledger.consumed_count(), 0);
        ledger
            .verify_and_consume(&root, &challenge, &receipt, &limits(), 10_030)
            .unwrap();
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn receipt_from_revoked_or_wrong_key_denied() {
        let (root, k, challenge, receipt) = signed_fixture();
        // Same pin, now revoked in a rotated epoch: pending receipt dies.
        let mut revoked = doc(
            2,
            vec![pin("key-1", &k, 9_000, 20_000)],
            vec!["key-1".into()],
        );
        revoked.issued_at = 10_025;
        let rotated = verify_rotation(&root, &bytes(&revoked), 10_026).unwrap();
        let path = tmp_ledger("revoked");
        let mut ledger = FileNonceLedger::open(&path).unwrap();
        assert_eq!(
            ledger
                .verify_and_consume(&rotated, &challenge, &receipt, &limits(), 10_030)
                .err(),
            Some("revoked-key")
        );
        // Receipt signed by an unpinned key claiming key-1.
        let stranger = key();
        let forged = sign_nonce_receipt(
            &challenge,
            "key-1",
            &stranger.pkcs8,
            &sha256_hex(b"in"),
            &sha256_hex(b"out"),
            512,
            64,
            500,
            10_010,
            10_020,
        )
        .unwrap();
        assert_eq!(
            ledger
                .verify_and_consume(&root, &challenge, &forged, &limits(), 10_030)
                .err(),
            Some("receipt-signature")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ledger_malformed_or_world_readable_fails_closed() {
        let path = tmp_ledger("malformed");
        std::fs::write(&path, "garbage line\n").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(FileNonceLedger::open(&path).err(), Some("ledger-malformed"));
        let _ = std::fs::remove_file(&path);

        let path = tmp_ledger("perms");
        let ledger = FileNonceLedger::open(&path).unwrap();
        drop(ledger);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            FileNonceLedger::open(&path).err(),
            Some("ledger-permissions")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn receipt_json_roundtrip_canonical_only() {
        let (_root, _k, _challenge, receipt) = signed_fixture();
        let raw = receipt_to_json(&receipt);
        assert_eq!(parse_nonce_receipt(&raw).unwrap(), receipt);
        let pretty = serde_json::to_vec_pretty(&receipt).unwrap();
        assert_eq!(
            parse_nonce_receipt(&pretty).err(),
            Some("receipt-non-canonical")
        );
        assert_eq!(parse_nonce_receipt(b"{}").err(), Some("receipt-schema"));
    }

    #[test]
    fn authorized_key_bridges_to_manifest_verification() {
        use crate::publisher_manifest_verify::{
            PublisherManifest, TrustRoot, VerifyRequest, verify_manifest,
        };
        let k = key();
        let d = doc(1, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let root = parse_trust_root(&bytes(&d), &anchor(1), 10_000).unwrap();
        let auth = authorize_key(&root, "key-1", "pub-1", 10_000).unwrap();
        let artifact = sha256_hex(b"artifact");
        let model = model_digest();
        let manifest = PublisherManifest {
            manifest_version: 1,
            publisher_id: "pub-1".into(),
            package_id: "pkg-1".into(),
            package_version: "1.0.0".into(),
            artifact_sha256: artifact.clone(),
            artifact_size_bytes: 4096,
            model_id: "model-1".into(),
            model_sha256: model.clone(),
            max_input_bytes: 8192,
            max_output_tokens: 512,
            max_runtime_ms: 30_000,
            issued_at: 9_500,
            expires_at: 19_000,
            key_id: "key-1".into(),
        };
        let json = serde_json::to_vec(&manifest).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(&k.pkcs8).unwrap();
        let signature = pair.sign(&json).as_ref().to_vec();
        let trust = TrustRoot {
            pins: vec![auth.to_key_pin()],
        };
        let decision = verify_manifest(
            &trust,
            &VerifyRequest {
                manifest_json: &json,
                signature: &signature,
                artifact_sha256: &artifact,
                artifact_size_bytes: 4096,
                model_sha256: &model,
                now_unix: 10_000,
                input_bytes: 512,
                output_tokens: 64,
                runtime_ms: 500,
            },
        );
        assert!(decision.is_accept(), "{decision:?}");
    }

    #[test]
    fn signed_rotation_and_production_loader_fail_closed() {
        let k = key();
        let k2 = key();
        let d1 = doc(1, vec![pin("key-1", &k, 9_000, 20_000)], vec![]);
        let root = parse_trust_root(&bytes(&d1), &anchor(1), 10_000).unwrap();
        let d2 = doc(
            2,
            vec![
                pin("key-1", &k, 9_000, 20_000),
                pin("key-2", &k2, 10_000, 30_000),
            ],
            vec![],
        );
        let raw2 = bytes(&d2);
        // unsigned / wrong signer denied
        assert_eq!(
            verify_rotation_signed(&root, &raw2, "key-1", &hex(&[0u8; 64]), 10_000).err(),
            Some("rotation-signature")
        );
        let pair = Ed25519KeyPair::from_pkcs8(&k.pkcs8).unwrap();
        let sig = hex(pair.sign(&rotation_signing_payload(1, &raw2)).as_ref());
        let next = verify_rotation_signed(&root, &raw2, "key-1", &sig, 10_000).unwrap();
        assert_eq!(next.epoch(), 2);
        // production loader requires digest + owner-only file
        let path = tmp_ledger("rootdoc");
        std::fs::write(&path, &raw2).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(
            load_production_trust_root(&path, &anchor(1), 10_000).err(),
            Some("anchor-digest-required")
        );
        let mut a = anchor(2);
        a.document_sha256 = Some(sha256_hex(&raw2));
        assert_eq!(
            load_production_trust_root(&path, &a, 10_000)
                .unwrap()
                .epoch(),
            2
        );
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            load_production_trust_root(&path, &a, 10_000).err(),
            Some("trust-root-permissions")
        );
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn gate_env_matrix_all_or_nothing() {
        let none: [Option<String>; 6] = Default::default();
        assert_eq!(strata_gate_from_env(none, 10_000), Ok(false));
        // Every single value alone (incl. MIN_EPOCH, index 5) is partial.
        for i in 0..6 {
            let mut env: [Option<String>; 6] = Default::default();
            env[i] = Some("1".into());
            assert_eq!(
                strata_gate_from_env(env, 10_000),
                Err("i1-gate-partial-config"),
                "single env index {i}"
            );
        }
        // Five of six (missing MIN_EPOCH) is still partial, not unconfigured.
        let five = [
            Some("doc".into()),
            Some("root".into()),
            Some("a".repeat(64)),
            Some("key-1".into()),
            Some("pub-1".into()),
            None,
        ];
        assert_eq!(
            strata_gate_from_env(five, 10_000),
            Err("i1-gate-partial-config")
        );
        // All six with a non-numeric epoch fails closed on anchor fields.
        let bad_epoch = [
            Some("doc".into()),
            Some("root".into()),
            Some("a".repeat(64)),
            Some("key-1".into()),
            Some("pub-1".into()),
            Some("zero".into()),
        ];
        assert_eq!(
            strata_gate_from_env(bad_epoch, 10_000),
            Err("anchor-fields")
        );
    }
}
