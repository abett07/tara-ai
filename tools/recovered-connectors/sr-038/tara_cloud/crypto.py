"""Client-side encryption layer.

The Python standard library has NO authenticated cipher (no AES). This module therefore does NOT ship one and does
not pretend to encrypt on its own: it defines the Cipher interface and an optional AesGcmCipher that uses the
third-party 'cryptography' package (pip install cryptography), and refuses to run without a real cipher.
What the stdlib CAN do is done here: HKDF-SHA256 key derivation, scrypt passphrase stretching, keyed chunk ids
(HMAC-SHA256) and an Encrypt-then-MAC HMAC-SHA256 envelope that authenticates the ciphertext, its header and the
storage location (aad) BEFORE anything is decrypted. HMAC alone gives integrity/authenticity, never confidentiality.
"""
import base64
import binascii
import hashlib
import hmac
import os
import stat
import struct

from .errors import CipherUnavailable, IntegrityError, KeyMaterialError

MAGIC = b"TCL1"
TAG_LEN = 32
_BAD_CIPHER_NAMES = ("", "none", "null", "plain", "plaintext", "identity", "xor", "rot13", "base64")


class Cipher:
    """Interface for an authenticated cipher. Implementations must be reviewed, standard algorithms (AES-GCM,
    ChaCha20-Poly1305). encrypt returns a self-contained blob (nonce included); decrypt raises on any failure."""
    name = ""

    def encrypt(self, key, plaintext, aad):
        raise NotImplementedError

    def decrypt(self, key, blob, aad):
        raise NotImplementedError


class AesGcmCipher(Cipher):
    """AES-256-GCM via the optional 'cryptography' package. Random 96-bit nonces: fine for < 2**32 objects per key
    (rotate the key long before that; see README)."""
    name = "aes-256-gcm"

    def __init__(self):
        try:
            from cryptography.hazmat.primitives.ciphers.aead import AESGCM
        except ImportError:
            raise CipherUnavailable("AES-GCM needs the optional 'cryptography' package (pip install cryptography); "
                                    "the standard library has no AES") from None
        self._aesgcm = AESGCM

    def encrypt(self, key, plaintext, aad):
        nonce = os.urandom(12)
        return nonce + self._aesgcm(key).encrypt(nonce, plaintext, aad)

    def decrypt(self, key, blob, aad):
        if len(blob) < 12 + 16:
            raise IntegrityError("ciphertext too short")
        try:
            return self._aesgcm(key).decrypt(blob[:12], blob[12:], aad)
        except Exception:
            raise IntegrityError("decryption failed (wrong key or corrupted data)") from None


def hkdf_sha256(master, info, length=32, salt=b"tara-cloud-v1"):
    """RFC 5869 HKDF with SHA-256 (extract + expand)."""
    prk = hmac.new(salt, master, hashlib.sha256).digest()
    out, block, i = b"", b"", 1
    while len(out) < length:
        block = hmac.new(prk, block + info + bytes([i]), hashlib.sha256).digest()
        out += block
        i += 1
    return out[:length]


class KeyMaterial:
    """Master secret (>= 32 bytes) and the three independent subkeys derived from it."""

    def __init__(self, master):
        if not isinstance(master, (bytes, bytearray)) or len(master) < 32:
            raise KeyMaterialError("key must be at least 32 bytes")
        master = bytes(master)
        self.enc_key = hkdf_sha256(master, b"tara-cloud enc")
        self.mac_key = hkdf_sha256(master, b"tara-cloud mac")
        self.id_key = hkdf_sha256(master, b"tara-cloud id")
        self._kcv = hmac.new(hkdf_sha256(master, b"tara-cloud kcv"), b"tara-cloud", hashlib.sha256).hexdigest()[:16]

    @classmethod
    def from_base64(cls, text):
        try:
            raw = base64.b64decode(str(text).strip() + "=" * (-len(str(text).strip()) % 4), altchars=b"-_")
        except (binascii.Error, ValueError):
            raise KeyMaterialError("key is not valid base64") from None
        return cls(raw)

    @classmethod
    def from_passphrase(cls, passphrase, salt, n=2 ** 15, r=8, p=1):
        """scrypt-stretch a passphrase. The (non-secret) salt must be stored and reused; >= 16 random bytes."""
        if not isinstance(passphrase, str) or len(passphrase) < 12:
            raise KeyMaterialError("passphrase must be at least 12 characters")
        if not isinstance(salt, (bytes, bytearray)) or len(salt) < 16:
            raise KeyMaterialError("salt must be at least 16 bytes")
        return cls(hashlib.scrypt(passphrase.encode("utf-8"), salt=bytes(salt), n=n, r=r, p=p,
                                  maxmem=256 * 1024 * 1024, dklen=32))

    @staticmethod
    def generate_text():
        """A fresh random master key as base64 text (store it in a password manager AND the key file)."""
        return base64.urlsafe_b64encode(os.urandom(32)).decode("ascii")

    @property
    def check_value(self):
        """Non-secret fingerprint stored in manifests so a wrong key is reported as such."""
        return self._kcv

    def __repr__(self):
        return "KeyMaterial(<redacted>)"


def read_secret(environ=None, var=None, file_var=None):
    """Secret text from env var, else from the chmod-600 file named by file_var. Never logged."""
    env = os.environ if environ is None else environ
    if var and env.get(var):
        return env[var].strip()
    path = env.get(file_var) if file_var else None
    if not path:
        raise KeyMaterialError("secret not configured (set %s or %s)" % (var, file_var))
    try:
        st = os.lstat(path)
    except OSError:
        raise KeyMaterialError("secret file is not readable") from None
    if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
        raise KeyMaterialError("secret file must be a regular file, not a symlink")
    if st.st_mode & 0o077:
        raise KeyMaterialError("secret file must be chmod 600 (no group/other access)")
    if hasattr(os, "getuid") and st.st_uid != os.getuid():
        raise KeyMaterialError("secret file must be owned by the current user")
    if st.st_size > 4096:
        raise KeyMaterialError("secret file is unexpectedly large")
    with open(path, "r", encoding="utf-8") as f:
        return f.read().strip()


def load_key(environ=None, var="TARA_CLOUD_KEY", file_var="TARA_CLOUD_KEY_FILE"):
    return KeyMaterial.from_base64(read_secret(environ, var, file_var))


class Sealer:
    """Seal(plaintext, aad) -> MAGIC | len(name) | name | cipher blob | HMAC-SHA256(mac_key, header | aad | blob).
    aad binds each blob to its storage location (e.g. b"chunk:<ns>:<id>") so objects cannot be swapped."""

    def __init__(self, keys, cipher):
        if not isinstance(keys, KeyMaterial):
            raise KeyMaterialError("keys must be KeyMaterial")
        if not isinstance(cipher, Cipher):
            raise CipherUnavailable("a Cipher implementation is required (see AesGcmCipher)")
        name = getattr(cipher, "name", "")
        if not isinstance(name, str) or name.lower() in _BAD_CIPHER_NAMES or not name.isascii() or len(name) > 40:
            raise CipherUnavailable("refusing a cipher without a real algorithm name")
        self.keys, self.cipher, self._name = keys, cipher, name.encode("ascii")
        probe = b"tara-cloud self-test " + os.urandom(8)
        ct = cipher.encrypt(keys.enc_key, probe, b"probe")
        if probe in ct or len(ct) <= len(probe) or cipher.decrypt(keys.enc_key, ct, b"probe") != probe:
            raise CipherUnavailable("cipher self-test failed (not a working authenticated cipher)")
        try:
            cipher.decrypt(keys.enc_key, ct, b"other-aad")
        except Exception:
            return
        raise CipherUnavailable("cipher self-test failed (aad is not authenticated)")

    @property
    def check_value(self):
        return self.keys.check_value

    def _tag(self, header, aad, blob):
        return hmac.new(self.keys.mac_key, header + struct.pack(">I", len(aad)) + aad + blob, hashlib.sha256).digest()

    def seal(self, plaintext, aad):
        blob = self.cipher.encrypt(self.keys.enc_key, bytes(plaintext), aad)
        header = MAGIC + bytes([len(self._name)]) + self._name
        return header + blob + self._tag(header, aad, blob)

    def open(self, sealed, aad):
        if not isinstance(sealed, (bytes, bytearray)) or len(sealed) < len(MAGIC) + 2 + TAG_LEN or \
                sealed[:4] != MAGIC:
            raise IntegrityError("not a T.A.R.A. cloud object")
        n = sealed[4]
        header = bytes(sealed[:5 + n])
        if header[5:] != self._name:
            raise IntegrityError("object was written with a different cipher")
        blob, tag = bytes(sealed[5 + n:-TAG_LEN]), bytes(sealed[-TAG_LEN:])
        if not hmac.compare_digest(tag, self._tag(header, aad, blob)):
            raise IntegrityError("authentication failed (wrong key, tampered or misplaced object)")
        return self.cipher.decrypt(self.keys.enc_key, blob, aad)

    def keyed_id(self, label, data):
        """Hex HMAC-SHA256 under the id key: content-addressed ids that do not reveal plaintext hashes."""
        return hmac.new(self.keys.id_key, label + b"\x00" + data, hashlib.sha256).hexdigest()

    def new_hasher(self, label):
        h = hmac.new(self.keys.id_key, label + b"\x00", hashlib.sha256)
        return h
