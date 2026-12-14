//! Offline publisher-signed manifest verification (I1 minimal slice).
//!
//! Mechanics only: the trust root is supplied by the caller (owner /
//! coordinator key pin + rotation policy) and is never invented or
//! self-signed here. An empty trust root fails closed, so a fixture
//! signature proves verifier behaviour with zero provenance credit.
//! `VerifiedManifest` has private fields and an integrity seal, so an
//! `Accept` cannot be forged outside this module; duplicate key pins
//! fail closed and validity arithmetic is checked. Receipt audit binds
//! the exact package/version, model digest, validity window, the
//! caller-expected run/input/output digests, and the reviewed per-run
//! limits (not only manifest caps). Quarantine release authorization
//! is per attempt against an immutable expected identity and current
//! validity; a past release is history, never current authority.
//! No paid/provider call, download, install, or inference is performed;
//! a downloaded artifact stays quarantined until verification accepts.

use serde::{Deserialize, Serialize};

pub const MAX_MANIFEST_BYTES: usize = 16 * 1024;
const MAX_ARTIFACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const MAX_INPUT_CEILING: u64 = 16 * 1024 * 1024;
const MAX_OUTPUT_CEILING: u64 = 1_000_000;
const MAX_RUNTIME_CEILING_MS: u64 = 3_600_000;
const MAX_LIFETIME_SECS: i64 = 366 * 24 * 3600;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublisherManifest {
    pub manifest_version: u32,
    pub publisher_id: String,
    pub package_id: String,
    pub package_version: String,
    pub artifact_sha256: String,
    pub artifact_size_bytes: u64,
    pub model_id: String,
    pub model_sha256: String,
    pub max_input_bytes: u64,
    pub max_output_tokens: u64,
    pub max_runtime_ms: u64,
    pub issued_at: i64,
    pub expires_at: i64,
    pub key_id: String,
}

/// One externally supplied trust-root pin. Rotation/revocation arrives
/// through the same reviewed channel that supplies the pin.
#[derive(Clone, Debug)]
pub struct KeyPin {
    pub key_id: String,
    pub publisher_id: String,
    pub public_key: [u8; 32],
    pub revoked: bool,
}

#[derive(Clone, Debug, Default)]
pub struct TrustRoot {
    pub pins: Vec<KeyPin>,
}

pub struct VerifyRequest<'a> {
    pub manifest_json: &'a [u8],
    pub signature: &'a [u8],
    pub artifact_sha256: &'a str,
    pub artifact_size_bytes: u64,
    pub model_sha256: &'a str,
    pub now_unix: i64,
    pub input_bytes: u64,
    pub output_tokens: u64,
    pub runtime_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VerifiedManifest {
    manifest_sha256: String,
    publisher_id: String,
    package_id: String,
    package_version: String,
    artifact_sha256: String,
    artifact_size_bytes: u64,
    model_id: String,
    model_sha256: String,
    key_id: String,
    issued_at: i64,
    expires_at: i64,
    max_input_bytes: u64,
    max_output_tokens: u64,
    max_runtime_ms: u64,
    /// Integrity seal over every field above. Not authentication (no
    /// secret); non-forgeability comes from the private fields, the
    /// seal catches substituted/tampered values at release/audit.
    seal: String,
}

impl VerifiedManifest {
    fn compute_seal(&self) -> String {
        sha256_hex(
            format!(
                "verified-v1|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
                self.manifest_sha256,
                self.publisher_id,
                self.package_id,
                self.package_version,
                self.artifact_sha256,
                self.artifact_size_bytes,
                self.model_id,
                self.model_sha256,
                self.key_id,
                self.issued_at,
                self.expires_at,
                self.max_input_bytes,
                self.max_output_tokens,
                self.max_runtime_ms
            )
            .as_bytes(),
        )
    }
    fn seal_valid(&self) -> bool {
        !self.seal.is_empty() && self.seal == self.compute_seal()
    }
    pub fn manifest_sha256(&self) -> &str {
        &self.manifest_sha256
    }
    pub fn publisher_id(&self) -> &str {
        &self.publisher_id
    }
    pub fn package_id(&self) -> &str {
        &self.package_id
    }
    pub fn package_version(&self) -> &str {
        &self.package_version
    }
    pub fn artifact_sha256(&self) -> &str {
        &self.artifact_sha256
    }
    pub fn model_id(&self) -> &str {
        &self.model_id
    }
    pub fn model_sha256(&self) -> &str {
        &self.model_sha256
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Accept(VerifiedManifest),
    Deny(&'static str),
}

impl Decision {
    pub fn is_accept(&self) -> bool {
        matches!(self, Decision::Accept(_))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProvenanceReceipt {
    pub manifest_sha256: String,
    pub package_id: String,
    pub package_version: String,
    pub artifact_sha256: String,
    pub model_id: String,
    pub model_sha256: String,
    pub bounded_run_id: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub input_bytes: u64,
    pub output_tokens: u64,
    pub runtime_ms: u64,
    pub started_at: i64,
    pub finished_at: i64,
}

/// Caller-reviewed expectation a receipt must match exactly; a receipt
/// for a different run or substituted input/output is denied even if
/// it is internally consistent with the verified manifest.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedReceipt {
    pub bounded_run_id: String,
    pub input_sha256: String,
    pub output_sha256: String,
    /// Reviewed per-run limits for this exact run; receipt counters
    /// above these deny even when within manifest caps. One-use nonce
    /// consumption in a durable ledger remains external.
    pub reviewed_max_input_bytes: u64,
    pub reviewed_max_output_tokens: u64,
    pub reviewed_max_runtime_ms: u64,
}

/// Immutable reviewed identity a quarantined artifact must match
/// exactly; same artifact digest under another manifest/model/version
/// does not release it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExpectedIdentity {
    pub manifest_sha256: String,
    pub package_id: String,
    pub package_version: String,
    pub artifact_sha256: String,
    pub model_id: String,
    pub model_sha256: String,
}

/// Downloaded artifact: quarantined until a matching Accept releases it.
/// A denied verification leaves it quarantined; there is no partial
/// install path in this module.
pub struct QuarantinedArtifact {
    expected: ExpectedIdentity,
    released: bool,
}

impl QuarantinedArtifact {
    pub fn new(expected: ExpectedIdentity) -> Self {
        Self {
            expected,
            released: false,
        }
    }

    pub fn artifact_sha256(&self) -> &str {
        &self.expected.artifact_sha256
    }

    /// Historical: some past attempt released. Never current authority.
    pub fn is_released(&self) -> bool {
        self.released
    }

    /// Per-attempt authorization: exact expected identity, valid seal,
    /// and `now_unix` inside the verified validity window. A later
    /// Deny/expired/mismatched attempt returns false even after a
    /// prior successful release.
    pub fn attempt_release(&mut self, decision: &Decision, now_unix: i64) -> bool {
        let Decision::Accept(verified) = decision else {
            return false;
        };
        let ok = verified.seal_valid()
            && verified.manifest_sha256 == self.expected.manifest_sha256
            && verified.package_id == self.expected.package_id
            && verified.package_version == self.expected.package_version
            && verified.artifact_sha256 == self.expected.artifact_sha256
            && verified.model_id == self.expected.model_id
            && verified.model_sha256 == self.expected.model_sha256
            && now_unix >= verified.issued_at
            && now_unix < verified.expires_at;
        if ok {
            self.released = true;
        }
        ok
    }
}

fn valid_digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 128
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn verify_manifest(root: &TrustRoot, req: &VerifyRequest<'_>) -> Decision {
    if req.manifest_json.is_empty() || req.manifest_json.len() > MAX_MANIFEST_BYTES {
        return Decision::Deny("manifest-size");
    }
    let manifest: PublisherManifest = match serde_json::from_slice(req.manifest_json) {
        Ok(m) => m,
        Err(_) => return Decision::Deny("manifest-schema"),
    };
    // Signed bytes are the canonical form; anything else is denied even
    // if a signature over the non-canonical bytes would verify.
    match serde_json::to_vec(&manifest) {
        Ok(canonical) if canonical == req.manifest_json => {}
        _ => return Decision::Deny("manifest-non-canonical"),
    }
    if manifest.manifest_version != 1 {
        return Decision::Deny("manifest-version");
    }
    if !valid_id(&manifest.publisher_id)
        || !valid_id(&manifest.package_id)
        || !valid_id(&manifest.package_version)
        || !valid_id(&manifest.model_id)
        || !valid_id(&manifest.key_id)
        || !valid_digest(&manifest.artifact_sha256)
        || !valid_digest(&manifest.model_sha256)
    {
        return Decision::Deny("manifest-fields");
    }
    if manifest.artifact_size_bytes == 0
        || manifest.artifact_size_bytes > MAX_ARTIFACT_BYTES
        || manifest.max_input_bytes == 0
        || manifest.max_input_bytes > MAX_INPUT_CEILING
        || manifest.max_output_tokens == 0
        || manifest.max_output_tokens > MAX_OUTPUT_CEILING
        || manifest.max_runtime_ms == 0
        || manifest.max_runtime_ms > MAX_RUNTIME_CEILING_MS
    {
        return Decision::Deny("manifest-bounds");
    }
    let lifetime = manifest.expires_at.checked_sub(manifest.issued_at);
    if manifest.expires_at <= manifest.issued_at
        || lifetime.is_none_or(|l| l > MAX_LIFETIME_SECS)
        || req.now_unix < manifest.issued_at
        || req.now_unix >= manifest.expires_at
    {
        return Decision::Deny("manifest-validity-window");
    }
    // Fail closed: no supplied pin for this key, no acceptance. This is
    // the exact external trust-root blocker, not a code path to bypass.
    let mut matching = root.pins.iter().filter(|p| p.key_id == manifest.key_id);
    let pin = match (matching.next(), matching.next()) {
        (Some(p), None) => p,
        (None, _) => return Decision::Deny("unknown-key"),
        (Some(_), Some(_)) => return Decision::Deny("ambiguous-key"),
    };
    if pin.revoked {
        return Decision::Deny("revoked-key");
    }
    if pin.publisher_id != manifest.publisher_id {
        return Decision::Deny("publisher-mismatch");
    }
    if req.signature.len() != 64
        || ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &pin.public_key[..])
            .verify(req.manifest_json, req.signature)
            .is_err()
    {
        return Decision::Deny("signature");
    }
    if req.artifact_sha256 != manifest.artifact_sha256
        || req.artifact_size_bytes != manifest.artifact_size_bytes
    {
        return Decision::Deny("artifact-mismatch");
    }
    if req.model_sha256 != manifest.model_sha256 {
        return Decision::Deny("model-mismatch");
    }
    if req.input_bytes == 0
        || req.input_bytes > manifest.max_input_bytes
        || req.output_tokens == 0
        || req.output_tokens > manifest.max_output_tokens
        || req.runtime_ms == 0
        || req.runtime_ms > manifest.max_runtime_ms
    {
        return Decision::Deny("bounds-exceeded");
    }
    let mut verified = VerifiedManifest {
        manifest_sha256: sha256_hex(req.manifest_json),
        publisher_id: manifest.publisher_id,
        package_id: manifest.package_id,
        package_version: manifest.package_version,
        artifact_sha256: manifest.artifact_sha256,
        artifact_size_bytes: manifest.artifact_size_bytes,
        model_id: manifest.model_id,
        model_sha256: manifest.model_sha256,
        key_id: manifest.key_id,
        issued_at: manifest.issued_at,
        expires_at: manifest.expires_at,
        max_input_bytes: manifest.max_input_bytes,
        max_output_tokens: manifest.max_output_tokens,
        max_runtime_ms: manifest.max_runtime_ms,
        seal: String::new(),
    };
    verified.seal = verified.compute_seal();
    Decision::Accept(verified)
}

pub fn audit_receipt(
    verified: &VerifiedManifest,
    receipt: &ProvenanceReceipt,
    expected: &ExpectedReceipt,
) -> Result<(), &'static str> {
    if !verified.seal_valid() {
        return Err("verified-manifest-seal");
    }
    if receipt.manifest_sha256 != verified.manifest_sha256
        || receipt.package_id != verified.package_id
        || receipt.package_version != verified.package_version
        || receipt.artifact_sha256 != verified.artifact_sha256
        || receipt.model_id != verified.model_id
        || receipt.model_sha256 != verified.model_sha256
        || receipt.bounded_run_id != expected.bounded_run_id
        || receipt.input_sha256 != expected.input_sha256
        || receipt.output_sha256 != expected.output_sha256
    {
        return Err("receipt-binding-mismatch");
    }
    if !valid_id(&receipt.bounded_run_id)
        || !valid_digest(&receipt.input_sha256)
        || !valid_digest(&receipt.output_sha256)
        || receipt.finished_at < receipt.started_at
        || receipt.started_at < verified.issued_at
        || receipt.finished_at >= verified.expires_at
        || receipt.input_bytes == 0
        || receipt.input_bytes > verified.max_input_bytes
        || receipt.output_tokens == 0
        || receipt.output_tokens > verified.max_output_tokens
        || receipt.runtime_ms == 0
        || receipt.runtime_ms > verified.max_runtime_ms
    {
        return Err("receipt-fields");
    }
    if expected.reviewed_max_input_bytes == 0
        || expected.reviewed_max_input_bytes > verified.max_input_bytes
        || expected.reviewed_max_output_tokens == 0
        || expected.reviewed_max_output_tokens > verified.max_output_tokens
        || expected.reviewed_max_runtime_ms == 0
        || expected.reviewed_max_runtime_ms > verified.max_runtime_ms
        || receipt.input_bytes > expected.reviewed_max_input_bytes
        || receipt.output_tokens > expected.reviewed_max_output_tokens
        || receipt.runtime_ms > expected.reviewed_max_runtime_ms
    {
        return Err("receipt-reviewed-bounds");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    struct Fixture {
        root: TrustRoot,
        manifest: PublisherManifest,
        json: Vec<u8>,
        signature: Vec<u8>,
        artifact_sha256: String,
        model_sha256: String,
    }

    fn fixture() -> Fixture {
        let rng = ring::rand::SystemRandom::new();
        let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng).unwrap();
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).unwrap();
        let mut public_key = [0u8; 32];
        public_key.copy_from_slice(pair.public_key().as_ref());
        let artifact_sha256 = sha256_hex(b"fixture-artifact");
        let model_sha256 = sha256_hex(b"fixture-model");
        let manifest = PublisherManifest {
            manifest_version: 1,
            publisher_id: "fixture-publisher".into(),
            package_id: "fixture-package".into(),
            package_version: "1.0.0".into(),
            artifact_sha256: artifact_sha256.clone(),
            artifact_size_bytes: 4096,
            model_id: "fixture-model".into(),
            model_sha256: model_sha256.clone(),
            max_input_bytes: 8192,
            max_output_tokens: 512,
            max_runtime_ms: 30_000,
            issued_at: 1_000,
            expires_at: 2_000,
            key_id: "fixture-key-1".into(),
        };
        let json = serde_json::to_vec(&manifest).unwrap();
        let signature = pair.sign(&json).as_ref().to_vec();
        Fixture {
            root: TrustRoot {
                pins: vec![KeyPin {
                    key_id: "fixture-key-1".into(),
                    publisher_id: "fixture-publisher".into(),
                    public_key,
                    revoked: false,
                }],
            },
            manifest,
            json,
            signature,
            artifact_sha256,
            model_sha256,
        }
    }

    fn expected_identity(f: &Fixture) -> ExpectedIdentity {
        ExpectedIdentity {
            manifest_sha256: sha256_hex(&f.json),
            package_id: f.manifest.package_id.clone(),
            package_version: f.manifest.package_version.clone(),
            artifact_sha256: f.artifact_sha256.clone(),
            model_id: f.manifest.model_id.clone(),
            model_sha256: f.model_sha256.clone(),
        }
    }

    fn expected_receipt() -> ExpectedReceipt {
        ExpectedReceipt {
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            reviewed_max_input_bytes: 1024,
            reviewed_max_output_tokens: 128,
            reviewed_max_runtime_ms: 1_000,
        }
    }

    fn request<'a>(f: &'a Fixture) -> VerifyRequest<'a> {
        VerifyRequest {
            manifest_json: &f.json,
            signature: &f.signature,
            artifact_sha256: &f.artifact_sha256,
            artifact_size_bytes: 4096,
            model_sha256: &f.model_sha256,
            now_unix: 1_500,
            input_bytes: 1024,
            output_tokens: 128,
            runtime_ms: 1_000,
        }
    }

    #[test]
    fn valid_fixture_accepts_and_releases_quarantine() {
        let f = fixture();
        let decision = verify_manifest(&f.root, &request(&f));
        assert!(decision.is_accept(), "{decision:?}");
        let mut q = QuarantinedArtifact::new(expected_identity(&f));
        assert!(!q.is_released());
        assert!(q.attempt_release(&decision, 1_500));
        assert!(q.is_released());
    }

    #[test]
    fn empty_trust_root_fails_closed_and_quarantine_holds() {
        let f = fixture();
        let decision = verify_manifest(&TrustRoot::default(), &request(&f));
        assert_eq!(decision, Decision::Deny("unknown-key"));
        let mut q = QuarantinedArtifact::new(expected_identity(&f));
        assert!(!q.attempt_release(&decision, 1_500));
        assert!(!q.is_released());
    }

    #[test]
    fn artifact_and_model_mismatch_denied() {
        let f = fixture();
        let other = sha256_hex(b"other");
        let mut req = request(&f);
        req.artifact_sha256 = &other;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("artifact-mismatch")
        );
        let mut req = request(&f);
        req.artifact_size_bytes = 4097;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("artifact-mismatch")
        );
        let mut req = request(&f);
        req.model_sha256 = &other;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("model-mismatch")
        );
    }

    #[test]
    fn publisher_unknown_and_revoked_key_denied() {
        let mut f = fixture();
        f.root.pins[0].publisher_id = "someone-else".into();
        assert_eq!(
            verify_manifest(&f.root, &request(&f)),
            Decision::Deny("publisher-mismatch")
        );
        let mut f = fixture();
        f.root.pins[0].key_id = "different-key".into();
        assert_eq!(
            verify_manifest(&f.root, &request(&f)),
            Decision::Deny("unknown-key")
        );
        let mut f = fixture();
        f.root.pins[0].revoked = true;
        assert_eq!(
            verify_manifest(&f.root, &request(&f)),
            Decision::Deny("revoked-key")
        );
    }

    #[test]
    fn expired_and_not_yet_valid_denied() {
        let f = fixture();
        for now in [999, 2_000, 5_000] {
            let mut req = request(&f);
            req.now_unix = now;
            assert_eq!(
                verify_manifest(&f.root, &req),
                Decision::Deny("manifest-validity-window"),
                "now={now}"
            );
        }
    }

    #[test]
    fn bounds_exceeded_denied_before_load() {
        let f = fixture();
        let mut req = request(&f);
        req.input_bytes = 8193;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("bounds-exceeded")
        );
        let mut req = request(&f);
        req.output_tokens = 513;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("bounds-exceeded")
        );
        let mut req = request(&f);
        req.runtime_ms = 30_001;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("bounds-exceeded")
        );
    }

    #[test]
    fn non_canonical_duplicate_unknown_and_oversized_denied() {
        let f = fixture();
        let pretty = serde_json::to_vec_pretty(&f.manifest).unwrap();
        let mut req = request(&f);
        req.manifest_json = &pretty;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("manifest-non-canonical")
        );
        let dup = String::from_utf8(f.json.clone())
            .unwrap()
            .replacen("\"key_id\"", "\"key_id\":\"fixture-key-1\",\"key_id\"", 1)
            .into_bytes();
        let mut req = request(&f);
        req.manifest_json = &dup;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("manifest-schema")
        );
        let unknown = String::from_utf8(f.json.clone())
            .unwrap()
            .replacen('{', "{\"extra\":1,", 1)
            .into_bytes();
        let mut req = request(&f);
        req.manifest_json = &unknown;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("manifest-schema")
        );
        let oversized = vec![b' '; MAX_MANIFEST_BYTES + 1];
        let mut req = request(&f);
        req.manifest_json = &oversized;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("manifest-size")
        );
    }

    #[test]
    fn tampered_manifest_signature_denied() {
        let f = fixture();
        let mut tampered = f.manifest.clone();
        tampered.model_id = "swapped-model".into();
        let json = serde_json::to_vec(&tampered).unwrap();
        let mut req = request(&f);
        req.manifest_json = &json;
        assert_eq!(verify_manifest(&f.root, &req), Decision::Deny("signature"));
    }

    #[test]
    fn receipt_audit_binds_to_verified_manifest() {
        let f = fixture();
        let Decision::Accept(verified) = verify_manifest(&f.root, &request(&f)) else {
            panic!("fixture must accept");
        };
        let receipt = ProvenanceReceipt {
            manifest_sha256: verified.manifest_sha256().into(),
            package_id: verified.package_id().into(),
            package_version: verified.package_version().into(),
            artifact_sha256: verified.artifact_sha256().into(),
            model_id: verified.model_id().into(),
            model_sha256: verified.model_sha256().into(),
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            input_bytes: 1024,
            output_tokens: 128,
            runtime_ms: 1_000,
            started_at: 1_500,
            finished_at: 1_501,
        };
        let expected = expected_receipt();
        assert_eq!(audit_receipt(&verified, &receipt, &expected), Ok(()));
        for swapped in [
            ProvenanceReceipt {
                artifact_sha256: sha256_hex(b"swapped"),
                ..receipt.clone()
            },
            ProvenanceReceipt {
                model_id: "swapped-model".into(),
                ..receipt.clone()
            },
            ProvenanceReceipt {
                manifest_sha256: sha256_hex(b"swapped"),
                ..receipt.clone()
            },
        ] {
            assert_eq!(
                audit_receipt(&verified, &swapped, &expected),
                Err("receipt-binding-mismatch")
            );
        }
    }

    #[test]
    fn extreme_validity_endpoints_deny_without_overflow() {
        let f = fixture();
        let mut m = f.manifest.clone();
        m.issued_at = i64::MIN;
        m.expires_at = i64::MAX;
        let json = serde_json::to_vec(&m).unwrap();
        let mut req = request(&f);
        req.manifest_json = &json;
        req.now_unix = 0;
        assert_eq!(
            verify_manifest(&f.root, &req),
            Decision::Deny("manifest-validity-window")
        );
        let mut m = f.manifest.clone();
        m.issued_at = i64::MAX - 10;
        m.expires_at = i64::MAX;
        let json = serde_json::to_vec(&m).unwrap();
        let mut req = request(&f);
        req.manifest_json = &json;
        req.now_unix = i64::MAX - 5;
        assert_eq!(verify_manifest(&f.root, &req), Decision::Deny("signature"));
    }

    #[test]
    fn duplicate_key_id_pins_fail_closed_even_if_first_matches() {
        let mut f = fixture();
        let mut dup = f.root.pins[0].clone();
        dup.public_key = [7u8; 32];
        f.root.pins.push(dup);
        assert_eq!(
            verify_manifest(&f.root, &request(&f)),
            Decision::Deny("ambiguous-key")
        );
        let mut f = fixture();
        let dup = f.root.pins[0].clone();
        f.root.pins.push(dup);
        assert_eq!(
            verify_manifest(&f.root, &request(&f)),
            Decision::Deny("ambiguous-key")
        );
    }

    #[test]
    fn forged_accept_and_substituted_receipt_denied() {
        let f = fixture();
        // Forged token: correct artifact digest, no valid seal.
        let forged = VerifiedManifest {
            manifest_sha256: sha256_hex(b"forged"),
            publisher_id: "fixture-publisher".into(),
            package_id: "fixture-package".into(),
            package_version: "1.0.0".into(),
            artifact_sha256: f.artifact_sha256.clone(),
            artifact_size_bytes: 4096,
            model_id: "fixture-model".into(),
            model_sha256: f.model_sha256.clone(),
            key_id: "fixture-key-1".into(),
            issued_at: 1_000,
            expires_at: 2_000,
            max_input_bytes: 8192,
            max_output_tokens: 512,
            max_runtime_ms: 30_000,
            seal: String::new(),
        };
        let mut q = QuarantinedArtifact::new(expected_identity(&f));
        assert!(!q.attempt_release(&Decision::Accept(forged.clone()), 1_500));
        assert!(!q.is_released());
        let receipt = ProvenanceReceipt {
            manifest_sha256: forged.manifest_sha256().into(),
            package_id: forged.package_id().into(),
            package_version: forged.package_version().into(),
            artifact_sha256: forged.artifact_sha256().into(),
            model_id: forged.model_id().into(),
            model_sha256: forged.model_sha256().into(),
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            input_bytes: 1,
            output_tokens: 1,
            runtime_ms: 1,
            started_at: 1_500,
            finished_at: 1_501,
        };
        let expected = expected_receipt();
        assert_eq!(
            audit_receipt(&forged, &receipt, &expected),
            Err("verified-manifest-seal")
        );

        // Real verified token, substituted receipt fields must deny.
        let Decision::Accept(verified) = verify_manifest(&f.root, &request(&f)) else {
            panic!("fixture must accept");
        };
        let good = ProvenanceReceipt {
            manifest_sha256: verified.manifest_sha256().into(),
            package_id: verified.package_id().into(),
            package_version: verified.package_version().into(),
            artifact_sha256: verified.artifact_sha256().into(),
            model_id: verified.model_id().into(),
            model_sha256: verified.model_sha256().into(),
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            input_bytes: 1024,
            output_tokens: 128,
            runtime_ms: 1_000,
            started_at: 1_500,
            finished_at: 1_501,
        };
        assert_eq!(audit_receipt(&verified, &good, &expected), Ok(()));
        for swapped in [
            ProvenanceReceipt {
                model_sha256: sha256_hex(b"swapped"),
                ..good.clone()
            },
            ProvenanceReceipt {
                package_version: "9.9.9".into(),
                ..good.clone()
            },
            ProvenanceReceipt {
                package_id: "other-package".into(),
                ..good.clone()
            },
            ProvenanceReceipt {
                bounded_run_id: "run-2".into(),
                ..good.clone()
            },
            ProvenanceReceipt {
                input_sha256: sha256_hex(b"other-in"),
                ..good.clone()
            },
            ProvenanceReceipt {
                output_sha256: sha256_hex(b"other-out"),
                ..good.clone()
            },
        ] {
            assert_eq!(
                audit_receipt(&verified, &swapped, &expected),
                Err("receipt-binding-mismatch")
            );
        }
        for out_of_bounds in [
            ProvenanceReceipt {
                input_bytes: 8193,
                ..good.clone()
            },
            ProvenanceReceipt {
                output_tokens: 513,
                ..good.clone()
            },
            ProvenanceReceipt {
                runtime_ms: 30_001,
                ..good.clone()
            },
            ProvenanceReceipt {
                started_at: 999,
                ..good.clone()
            },
            ProvenanceReceipt {
                finished_at: 2_000,
                ..good.clone()
            },
        ] {
            assert_eq!(
                audit_receipt(&verified, &out_of_bounds, &expected),
                Err("receipt-fields")
            );
        }
    }
    #[test]
    fn release_authorization_is_per_attempt_not_sticky() {
        let f = fixture();
        let decision = verify_manifest(&f.root, &request(&f));
        let mut q = QuarantinedArtifact::new(expected_identity(&f));
        assert!(q.attempt_release(&decision, 1_500));
        assert!(
            !q.attempt_release(&Decision::Deny("revoked-key"), 1_500),
            "later deny must not return sticky release"
        );
        assert!(q.is_released(), "historical release retained");
        assert!(
            !q.attempt_release(&decision, 2_000),
            "expired at attempt time"
        );
        assert!(q.attempt_release(&decision, 1_999));
        // Same artifact digest, different reviewed model/version: no release.
        let mut other = expected_identity(&f);
        other.model_id = "other-model".into();
        other.package_version = "9.9.9".into();
        let mut q2 = QuarantinedArtifact::new(other);
        assert!(!q2.attempt_release(&decision, 1_500));
        assert!(!q2.is_released());
    }

    #[test]
    fn receipt_counters_bound_by_reviewed_run_limits_not_manifest_caps() {
        let f = fixture();
        let Decision::Accept(verified) = verify_manifest(&f.root, &request(&f)) else {
            panic!("fixture must accept");
        };
        // Reviewed run was 1024/128/1000 (request fixture); substituted receipt at manifest caps must deny.
        let receipt = ProvenanceReceipt {
            manifest_sha256: verified.manifest_sha256().into(),
            package_id: verified.package_id().into(),
            package_version: verified.package_version().into(),
            artifact_sha256: verified.artifact_sha256().into(),
            model_id: verified.model_id().into(),
            model_sha256: verified.model_sha256().into(),
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            input_bytes: 8192,
            output_tokens: 512,
            runtime_ms: 30_000,
            started_at: 1_500,
            finished_at: 1_501,
        };
        let expected = expected_receipt();
        assert_eq!(
            audit_receipt(&verified, &receipt, &expected),
            Err("receipt-reviewed-bounds")
        );
    }
}
