#!/usr/bin/env python3
"""T.A.R.A. M2 browser-worker signer provisioning (delegate-operated).

Owner Abett delegated signing to Muse/Gipsy Danger (2026-12-14 15:07 CST,
"G2 delegate chestunna"; M2 solve ordered 15:10 CST). This script is the
coordinator-side trust root for browser_manifest.rs: it generates/rotates
an Ed25519 signer, signs the pinned browser binary manifest message
`tara-browser-manifest-v2\\n<epoch>\\n<sha256>\\n<len>`, and writes
~/.config/tara/browser-worker.json (0600) that load_browser_settings()
requires. The private key NEVER enters browser-worker.json or any report;
it stays 0600 under ~/.config/tara/signer/ (0700).

Usage:
  provision-browser-signer.py [--chromium /opt/brave.com/brave/brave]
                              [--origin https://example.com] [--rotate]
                              [--check]
First run: epoch 1. --rotate: epoch+1 with a FRESH key (validate_signer_
rotation fence: same-key/skip/rollback denied), old key archived 0600.
Re-run without --rotate re-signs current binary under current epoch
(e.g. after a Brave update changes the sha) and rewrites settings.
"""
import argparse, hashlib, json, os, sys, time
from pathlib import Path

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

CONFIG = Path.home() / ".config" / "tara"
SIGNER_DIR = CONFIG / "signer"
KEY_PATH = SIGNER_DIR / "browser-manifest-signing-key.pem"
META_PATH = SIGNER_DIR / "browser-manifest-signer.json"
SETTINGS_PATH = CONFIG / "browser-worker.json"


def write_0600(path: Path, data: bytes) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    os.chmod(path.parent, 0o700)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "wb") as f:
        f.write(data)
    os.chmod(path, 0o600)


def load_key() -> Ed25519PrivateKey:
    return serialization.load_pem_private_key(KEY_PATH.read_bytes(), password=None)


def pub_hex(key: Ed25519PrivateKey) -> str:
    raw = key.public_key().public_bytes(
        serialization.Encoding.Raw, serialization.PublicFormat.Raw)
    return raw.hex()


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--chromium", default="/opt/brave.com/brave/brave")
    ap.add_argument("--origin", action="append", default=["https://example.com"])
    ap.add_argument("--rotate", action="store_true")
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--fixture-url", default="http://127.0.0.1:18134/fixture")
    ap.add_argument("--fixture-marker", default="M2-DISPATCH-MARKER")
    args = ap.parse_args()

    chromium = Path(args.chromium)
    if str(chromium).startswith("/snap/") or chromium.name == "chromium-browser":
        print("DENIED snap shim cannot be pinned"); return 2
    data = chromium.read_bytes()
    sha, length = hashlib.sha256(data).hexdigest(), len(data)

    meta = json.loads(META_PATH.read_text()) if META_PATH.exists() else None
    if args.check:
        if not meta or not SETTINGS_PATH.exists():
            print("CHECK FAIL not provisioned"); return 1
        s = json.loads(SETTINGS_PATH.read_text())
        ok = (s["manifest_sha256"] == sha and s["manifest_signer_epoch"] == meta["epoch"]
              and s["manifest_public_key_hex"] == meta["public_key_hex"]
              and oct(SETTINGS_PATH.stat().st_mode & 0o777) == "0o600"
              and oct(KEY_PATH.stat().st_mode & 0o777) == "0o600")
        # Verify signature exactly as browser_manifest::verify_signature does.
        from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
        msg = f"tara-browser-manifest-v2\n{meta['epoch']}\n{sha}\n{length}".encode()
        Ed25519PublicKey.from_public_bytes(bytes.fromhex(s["manifest_public_key_hex"])).verify(
            bytes.fromhex(s["manifest_signature_hex"]), msg)
        print(f"CHECK {'PASS' if ok else 'FAIL'} epoch={meta['epoch']} sha256={sha} "
              f"len={length} pubkey={meta['public_key_hex']}")
        return 0 if ok else 1

    if meta is None:
        epoch, key = 1, Ed25519PrivateKey.generate()
    elif args.rotate:
        epoch, key = meta["epoch"] + 1, Ed25519PrivateKey.generate()
        if pub_hex(key) == meta["public_key_hex"]:
            print("DENIED rotation must change root key"); return 2
        write_0600(SIGNER_DIR / f"retired-epoch{meta['epoch']}.pem", KEY_PATH.read_bytes())
    else:
        epoch, key = meta["epoch"], load_key()

    pem = key.private_bytes(serialization.Encoding.PEM,
                            serialization.PrivateFormat.PKCS8,
                            serialization.NoEncryption())
    write_0600(KEY_PATH, pem)
    meta = {"epoch": epoch, "public_key_hex": pub_hex(key),
            "delegate": "Muse/Gipsy Danger for Abett",
            "provisioned_at": int(time.time()), "chromium": str(chromium),
            "manifest_sha256": sha, "manifest_len": length}
    write_0600(META_PATH, (json.dumps(meta, indent=2) + "\n").encode())

    msg = f"tara-browser-manifest-v2\n{epoch}\n{sha}\n{length}".encode()
    settings = {
        "ledger_path": str(Path.home() / ".local/share/tara/browser-custody/ledger.db"),
        "chromium": str(chromium),
        "profile_root": str(Path.home() / ".local/share/tara/browser-profiles"),
        "manifest_sha256": sha,
        "manifest_public_key_hex": pub_hex(key),
        "manifest_signature_hex": key.sign(msg).hex(),
        "manifest_signer_epoch": epoch,
        "sandbox": "bubblewrap",
        "bwrap_path": "/usr/bin/bwrap",
        "fixture_origin": "https://127.0.0.1",
        "fixture_url": args.fixture_url,
        "fixture_marker": args.fixture_marker,
        "timeout_secs": 30,
        "allowed_origins": args.origin,
        "allowed_origins_review_expires_at": int(time.time()) + 30 * 86400,
    }
    write_0600(SETTINGS_PATH, (json.dumps(settings, indent=2) + "\n").encode())
    print(f"PROVISIONED epoch={epoch} sha256={sha} len={length} "
          f"pubkey={pub_hex(key)} settings={SETTINGS_PATH} mode=0600 "
          f"origins={args.origin}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
