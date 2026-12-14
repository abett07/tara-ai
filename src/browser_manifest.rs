//! M2 worker manifest signer: ed25519-signed digest + staged exec.
//!
//! The coordinator signs `tara-browser-manifest-v2\n<epoch>\n<sha256>\n<len>`;
//! epoch is the signer-root generation: rotation bumps it and a
//! signature minted under an older epoch never verifies under a
//! newer configured epoch (rollback denied). Epoch 0 is invalid.
//! with an ed25519 key kept outside the worker. Before spawn the
//! binary bytes are read once, hashed, checked against the pinned
//! digest, signature-verified, written to a fresh 0700 stage file
//! (create_new), fsynced, and re-hashed; only the staged copy is
//! executed. That closes the hash-then-exec-by-path TOCTOU: the
//! bytes verified are the bytes staged, and the stage lives in the
//! per-generation 0700 profile directory. Empty/malformed signer
//! material fails closed. This is a local trust root: whoever holds
//! the signing key defines the worker; key provisioning/rotation in
//! product settings remains coordinator-owned.

use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use std::io::Write;
use std::path::{Path, PathBuf};

pub const MAX_WORKER_BYTES: u64 = 512 * 1024 * 1024;

pub struct SigningMaterial {
    pub pkcs8: Vec<u8>,
    pub public_key_hex: String,
}

pub fn sha256_bytes(bytes: &[u8]) -> String {
    ring::digest::digest(&ring::digest::SHA256, bytes)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn hex_decode(text: &str) -> Result<Vec<u8>, String> {
    if text.is_empty() || !text.len().is_multiple_of(2) {
        return Err("denied: malformed signer material".into());
    }
    (0..text.len())
        .step_by(2)
        .map(|i| {
            u8::from_str_radix(&text[i..i + 2], 16)
                .map_err(|_| "denied: malformed signer material".to_string())
        })
        .collect()
}

pub fn manifest_message(sha256_hex: &str, len: u64, signer_epoch: u64) -> Vec<u8> {
    format!("tara-browser-manifest-v2\n{signer_epoch}\n{sha256_hex}\n{len}").into_bytes()
}

pub fn generate_signing_key() -> Result<SigningMaterial, String> {
    let rng = SystemRandom::new();
    let pkcs8 = Ed25519KeyPair::generate_pkcs8(&rng)
        .map_err(|_| "signer: key generation failed".to_string())?;
    let pair = Ed25519KeyPair::from_pkcs8(pkcs8.as_ref())
        .map_err(|_| "signer: key parse failed".to_string())?;
    Ok(SigningMaterial {
        public_key_hex: hex_encode(pair.public_key().as_ref()),
        pkcs8: pkcs8.as_ref().to_vec(),
    })
}

pub fn sign_manifest(
    pkcs8: &[u8],
    sha256_hex: &str,
    len: u64,
    signer_epoch: u64,
) -> Result<String, String> {
    if signer_epoch == 0 {
        return Err("signer: epoch 0 invalid (fail closed)".into());
    }
    let pair =
        Ed25519KeyPair::from_pkcs8(pkcs8).map_err(|_| "signer: key parse failed".to_string())?;
    Ok(hex_encode(
        pair.sign(&manifest_message(sha256_hex, len, signer_epoch))
            .as_ref(),
    ))
}

/// Signer-root rotation fence: a rotation must move exactly one
/// epoch forward and must change the root key. Same-key "rotation",
/// epoch skips, and rollback are all denied, so a compromised or
/// stale root cannot be silently re-blessed under a new epoch.
pub fn validate_signer_rotation(
    old_epoch: u64,
    old_public_key_hex: &str,
    new_epoch: u64,
    new_public_key_hex: &str,
) -> Result<(), String> {
    if old_epoch == 0
        || new_epoch != old_epoch + 1
        || !valid_public_key_hex(old_public_key_hex)
        || !valid_public_key_hex(new_public_key_hex)
        || old_public_key_hex == new_public_key_hex
    {
        return Err("denied: signer rotation must be epoch+1 with a fresh root key".into());
    }
    Ok(())
}

fn valid_public_key_hex(text: &str) -> bool {
    text.len() == 64
        && text
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        && hex_decode(text).is_ok_and(|bytes| bytes.len() == 32)
}

fn verify_signature(
    public_key_hex: &str,
    signature_hex: &str,
    sha256_hex: &str,
    len: u64,
    signer_epoch: u64,
) -> Result<(), String> {
    if signer_epoch == 0 {
        return Err("denied: signer epoch 0 invalid (fail closed)".into());
    }
    let public_key = hex_decode(public_key_hex)?;
    let signature = hex_decode(signature_hex)?;
    if public_key.len() != 32 || signature.len() != 64 {
        return Err("denied: malformed signer material".into());
    }
    UnparsedPublicKey::new(&ED25519, &public_key)
        .verify(&manifest_message(sha256_hex, len, signer_epoch), &signature)
        .map_err(|_| "denied: worker manifest signature invalid".to_string())
}

/// Sibling resources a staged Chromium copy needs next to the exe.
/// Symlinked (read-only targets) into the stage dir when present.
const SIBLING_RESOURCES: &[&str] = &[
    "icudtl.dat",
    "chrome_100_percent.pak",
    "chrome_200_percent.pak",
    "resources.pak",
    "locales",
    "libEGL.so",
    "libGLESv2.so",
    "libvk_swiftshader.so",
    "libvulkan.so.1",
    "vk_swiftshader_icd.json",
    "chrome_crashpad_handler",
    "snapshot_blob.bin",
    "v8_context_snapshot.bin",
];

pub fn verify_and_stage(
    source: &Path,
    expected_sha256: &str,
    public_key_hex: &str,
    signature_hex: &str,
    signer_epoch: u64,
    stage_dir: &Path,
) -> Result<PathBuf, String> {
    if expected_sha256.len() != 64 {
        return Err("denied: worker manifest pin missing".into());
    }
    let metadata = std::fs::metadata(source)
        .map_err(|e| format!("manifest: cannot stat browser binary: {e}"))?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > MAX_WORKER_BYTES {
        return Err("denied: worker binary size out of bounds".into());
    }
    let bytes =
        std::fs::read(source).map_err(|e| format!("manifest: cannot read browser binary: {e}"))?;
    if bytes.len() as u64 != metadata.len() {
        return Err("denied: worker binary changed while reading".into());
    }
    let digest = sha256_bytes(&bytes);
    if digest != expected_sha256 {
        return Err("denied: worker manifest pin mismatch".into());
    }
    verify_signature(
        public_key_hex,
        signature_hex,
        &digest,
        bytes.len() as u64,
        signer_epoch,
    )?;
    let staged = stage_dir.join("worker-bin");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o700);
    }
    let mut file = options
        .open(&staged)
        .map_err(|e| format!("manifest: cannot stage worker binary: {e}"))?;
    file.write_all(&bytes)
        .map_err(|e| format!("manifest: cannot stage worker binary: {e}"))?;
    file.sync_all()
        .map_err(|e| format!("manifest: cannot fsync staged worker: {e}"))?;
    drop(file);
    let staged_bytes = std::fs::read(&staged)
        .map_err(|e| format!("manifest: cannot re-read staged worker: {e}"))?;
    if sha256_bytes(&staged_bytes) != digest {
        let _ = std::fs::remove_file(&staged);
        return Err("denied: staged worker digest mismatch".into());
    }
    #[cfg(unix)]
    if let Some(parent) = source.parent() {
        for name in SIBLING_RESOURCES {
            let target = parent.join(name);
            let link = stage_dir.join(name);
            if target.exists() && link.symlink_metadata().is_err() {
                let _ = std::os::unix::fs::symlink(&target, &link);
            }
        }
        // Shared libraries the staged exe loads via $ORIGIN.
        if let Ok(entries) = std::fs::read_dir(parent) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.contains(".so") {
                    let link = stage_dir.join(name.as_ref());
                    if link.symlink_metadata().is_err() {
                        let _ = std::os::unix::fs::symlink(entry.path(), &link);
                    }
                }
            }
        }
    }
    Ok(staged)
}
