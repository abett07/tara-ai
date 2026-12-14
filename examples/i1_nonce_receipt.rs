//! Local-real I1 nonce-receipt evidence generator.
//!
//! Generates a throwaway Ed25519 key (written 0600 into the output
//! directory, never a real publisher key), builds an epoch-1 trust-root
//! pin document anchored by its digest, issues a nonce challenge, signs
//! a receipt, verifies + consumes it through the durable ledger, proves
//! replay is rejected, then rotates to epoch 2 revoking the key and
//! proves authorization is denied. Writes trust-root.json,
//! receipt.json and report.json beside the key. Refuses to overwrite
//! an existing throwaway key, so each run needs a fresh directory.
//!
//! Usage: cargo run --offline --example i1_nonce_receipt -- <out-dir>

use muse_inspired::i1_trust_root::{
    FileNonceLedger, PinEntry, ReviewedRunLimits, TrustRootAnchor, TrustRootDocument,
    authorize_key, issue_challenge, parse_trust_root, public_key_fingerprint, receipt_to_json,
    sign_nonce_receipt, verify_rotation,
};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::time::{SystemTime, UNIX_EPOCH};

fn sha256_hex(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn main() {
    let out = std::env::args()
        .nth(1)
        .expect("usage: i1_nonce_receipt <out-dir>");
    let out = std::path::PathBuf::from(out);
    std::fs::create_dir_all(&out).expect("create out dir");
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("clock")
        .as_secs() as i64;

    // Throwaway key: local mechanics only, zero provenance credit.
    let rng = ring::rand::SystemRandom::new();
    let pkcs8 =
        ring::signature::Ed25519KeyPair::generate_pkcs8(&rng).expect("generate throwaway key");
    let pair = ring::signature::Ed25519KeyPair::from_pkcs8(pkcs8.as_ref()).expect("keypair");
    use ring::signature::KeyPair;
    let mut public = [0u8; 32];
    public.copy_from_slice(pair.public_key().as_ref());
    let key_path = out.join("throwaway-key.pkcs8");
    let mut key_file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&key_path)
        .expect("throwaway key must not already exist; use a fresh out dir");
    key_file.write_all(pkcs8.as_ref()).expect("write key");
    key_file.sync_all().expect("sync key");
    let key_mode = std::fs::metadata(&key_path)
        .expect("key metadata")
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(key_mode, 0o600);

    let pin = PinEntry {
        key_id: "throwaway-key-1".into(),
        publisher_id: "throwaway-publisher".into(),
        public_key_hex: hex(&public),
        not_before: now - 60,
        not_after: now + 3600,
    };
    let doc = TrustRootDocument {
        doc_version: 1,
        root_id: "tara-i1-throwaway-root".into(),
        epoch: 1,
        issued_at: now - 60,
        expires_at: now + 7200,
        pins: vec![pin],
        revoked_key_ids: vec![],
    };
    let doc_bytes = serde_json::to_vec(&doc).expect("serialize trust root");
    std::fs::write(out.join("trust-root.json"), &doc_bytes).expect("write trust root");
    let anchor = TrustRootAnchor {
        root_id: "tara-i1-throwaway-root".into(),
        min_epoch: 1,
        document_sha256: Some(sha256_hex(&doc_bytes)),
    };
    let root = parse_trust_root(&doc_bytes, &anchor, now).expect("anchored pin document verifies");
    authorize_key(&root, "throwaway-key-1", "throwaway-publisher", now)
        .expect("throwaway key authorized at epoch 1");

    let manifest_sha256 = sha256_hex(b"throwaway-manifest");
    let model_sha256 = sha256_hex(b"throwaway-model");
    let challenge = issue_challenge(&manifest_sha256, &model_sha256, "local-run-1", now, 300)
        .expect("issue challenge");
    let receipt = sign_nonce_receipt(
        &challenge,
        "throwaway-key-1",
        pkcs8.as_ref(),
        &sha256_hex(b"local input"),
        &sha256_hex(b"local output"),
        512,
        64,
        500,
        now,
        now,
    )
    .expect("sign receipt");
    std::fs::write(out.join("receipt.json"), receipt_to_json(&receipt)).expect("write receipt");
    std::fs::write(
        out.join("challenge.json"),
        serde_json::to_vec(&challenge).expect("serialize challenge"),
    )
    .expect("write challenge");

    let limits = ReviewedRunLimits {
        max_input_bytes: 1024,
        max_output_tokens: 128,
        max_runtime_ms: 1000,
    };
    let ledger_path = out.join("nonce-ledger.log");
    let mut ledger = FileNonceLedger::open(&ledger_path).expect("open ledger");
    ledger
        .verify_and_consume(&root, &challenge, &receipt, &limits, now)
        .expect("first receipt verifies and consumes");
    let replay = ledger
        .verify_and_consume(&root, &challenge, &receipt, &limits, now)
        .err();
    assert_eq!(replay, Some("nonce-replay"));
    let mut reopened = FileNonceLedger::open(&ledger_path).expect("reopen ledger");
    let replay_after_reopen = reopened
        .verify_and_consume(&root, &challenge, &receipt, &limits, now)
        .err();
    assert_eq!(replay_after_reopen, Some("nonce-replay"));
    let ledger_mode = std::fs::metadata(&ledger_path)
        .expect("ledger metadata")
        .permissions()
        .mode()
        & 0o777;

    // Rotation to epoch 2 revoking the throwaway key.
    let mut doc2 = doc.clone();
    doc2.epoch = 2;
    doc2.issued_at = now;
    doc2.revoked_key_ids = vec!["throwaway-key-1".into()];
    let doc2_bytes = serde_json::to_vec(&doc2).expect("serialize epoch 2");
    std::fs::write(out.join("trust-root-epoch2.json"), &doc2_bytes).expect("write epoch 2");
    let rotated = verify_rotation(&root, &doc2_bytes, now).expect("epoch 2 rotation verifies");
    let revoked = authorize_key(&rotated, "throwaway-key-1", "throwaway-publisher", now).err();
    assert_eq!(revoked, Some("revoked-key"));

    let report = serde_json::json!({
        "kind": "i1-local-throwaway-evidence",
        "provenance_credit": 0,
        "generated_at_unix": now,
        "root_id": root.root_id(),
        "epoch": root.epoch(),
        "trust_root_sha256": root.document_sha256(),
        "key_id": "throwaway-key-1",
        "key_fingerprint_sha256": public_key_fingerprint(&public),
        "throwaway_key_file": "throwaway-key.pkcs8",
        "throwaway_key_mode_octal": format!("{key_mode:o}"),
        "challenge_id": challenge.challenge_id,
        "nonce_hex": challenge.nonce_hex,
        "receipt_first_verify": "accept-consumed",
        "receipt_replay": replay,
        "receipt_replay_after_ledger_reopen": replay_after_reopen,
        "ledger_file": "nonce-ledger.log",
        "ledger_mode_octal": format!("{ledger_mode:o}"),
        "ledger_consumed_count": reopened.consumed_count(),
        "rotation_epoch2": rotated.epoch(),
        "authorize_after_revocation": revoked,
        "external_remaining": [
            "real publisher identity and key supplied through reviewed channel",
            "owner-reviewed anchor digest and epoch floor for the real root",
            "live Strata runtime answering a challenge over its real endpoint",
            "independent acceptance of the exact candidate pin"
        ]
    });
    std::fs::write(
        out.join("report.json"),
        serde_json::to_vec_pretty(&report).expect("serialize report"),
    )
    .expect("write report");
    println!(
        "i1-local-evidence ok epoch={} challenge={} replay={:?} revoked={:?} out={}",
        root.epoch(),
        challenge.challenge_id,
        replay,
        revoked,
        out.display()
    );
}
