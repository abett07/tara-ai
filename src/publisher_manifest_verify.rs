//! Offline publisher-signed manifest verification (I1 minimal slice).
//!
//! Mechanics only: the trust root is supplied by the caller (owner /
//! coordinator key pin + rotation policy) and is never invented or
//! self-signed here. An empty trust root fails closed, so a fixture
//! signature proves verifier behaviour with zero provenance credit.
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
    pub manifest_sha256: String,
    pub publisher_id: String,
    pub package_id: String,
    pub artifact_sha256: String,
    pub model_id: String,
    pub model_sha256: String,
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
    pub artifact_sha256: String,
    pub model_id: String,
    pub bounded_run_id: String,
    pub input_sha256: String,
    pub output_sha256: String,
    pub started_at: i64,
    pub finished_at: i64,
}

/// Downloaded artifact: quarantined until a matching Accept releases it.
/// A denied verification leaves it quarantined; there is no partial
/// install path in this module.
pub struct QuarantinedArtifact {
    pub artifact_sha256: String,
    released: bool,
}

impl QuarantinedArtifact {
    pub fn new(artifact_sha256: String) -> Self {
        Self {
            artifact_sha256,
            released: false,
        }
    }

    pub fn is_released(&self) -> bool {
        self.released
    }

    pub fn attempt_release(&mut self, decision: &Decision) -> bool {
        if let Decision::Accept(verified) = decision {
            if verified.artifact_sha256 == self.artifact_sha256 {
                self.released = true;
            }
        }
        self.released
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
    if manifest.expires_at <= manifest.issued_at
        || manifest.expires_at - manifest.issued_at > MAX_LIFETIME_SECS
        || req.now_unix < manifest.issued_at
        || req.now_unix >= manifest.expires_at
    {
        return Decision::Deny("manifest-validity-window");
    }
    // Fail closed: no supplied pin for this key, no acceptance. This is
    // the exact external trust-root blocker, not a code path to bypass.
    let pin = match root.pins.iter().find(|p| p.key_id == manifest.key_id) {
        Some(p) => p,
        None => return Decision::Deny("unknown-key"),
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
    Decision::Accept(VerifiedManifest {
        manifest_sha256: sha256_hex(req.manifest_json),
        publisher_id: manifest.publisher_id,
        package_id: manifest.package_id,
        artifact_sha256: manifest.artifact_sha256,
        model_id: manifest.model_id,
        model_sha256: manifest.model_sha256,
    })
}

pub fn audit_receipt(
    verified: &VerifiedManifest,
    receipt: &ProvenanceReceipt,
) -> Result<(), &'static str> {
    if receipt.manifest_sha256 != verified.manifest_sha256
        || receipt.artifact_sha256 != verified.artifact_sha256
        || receipt.model_id != verified.model_id
    {
        return Err("receipt-binding-mismatch");
    }
    if !valid_id(&receipt.bounded_run_id)
        || !valid_digest(&receipt.input_sha256)
        || !valid_digest(&receipt.output_sha256)
        || receipt.finished_at < receipt.started_at
    {
        return Err("receipt-fields");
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
        let mut q = QuarantinedArtifact::new(f.artifact_sha256.clone());
        assert!(!q.is_released());
        assert!(q.attempt_release(&decision));
        assert!(q.is_released());
    }

    #[test]
    fn empty_trust_root_fails_closed_and_quarantine_holds() {
        let f = fixture();
        let decision = verify_manifest(&TrustRoot::default(), &request(&f));
        assert_eq!(decision, Decision::Deny("unknown-key"));
        let mut q = QuarantinedArtifact::new(f.artifact_sha256.clone());
        assert!(!q.attempt_release(&decision));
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
            manifest_sha256: verified.manifest_sha256.clone(),
            artifact_sha256: verified.artifact_sha256.clone(),
            model_id: verified.model_id.clone(),
            bounded_run_id: "run-1".into(),
            input_sha256: sha256_hex(b"in"),
            output_sha256: sha256_hex(b"out"),
            started_at: 1_500,
            finished_at: 1_501,
        };
        assert_eq!(audit_receipt(&verified, &receipt), Ok(()));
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
                audit_receipt(&verified, &swapped),
                Err("receipt-binding-mismatch")
            );
        }
    }
}
