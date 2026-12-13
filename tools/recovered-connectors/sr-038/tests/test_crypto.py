import os
import stat
import sys
import tempfile
import unittest
from unittest import mock

from tara_cloud import AesGcmCipher, Cipher, KeyMaterial, Sealer, load_key, read_secret
from tara_cloud.crypto import hkdf_sha256
from tara_cloud.errors import CipherUnavailable, IntegrityError, KeyMaterialError
from tests.helpers import FAKE_KEY, ReversingTestDouble, make_sealer

try:
    import cryptography  # noqa: F401
    HAVE_CRYPTO = True
except ImportError:
    HAVE_CRYPTO = False


class TestKeys(unittest.TestCase):
    def test_hkdf_rfc5869_case1(self):
        okm = hkdf_sha256(bytes([0x0b] * 22), bytes.fromhex("f0f1f2f3f4f5f6f7f8f9"), 42,
                          salt=bytes.fromhex("000102030405060708090a0b0c"))
        self.assertEqual(okm.hex(), "3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865")

    def test_subkeys_are_independent(self):
        k = KeyMaterial(b"k" * 32)
        self.assertEqual(len({k.enc_key, k.mac_key, k.id_key}), 3)
        self.assertEqual(KeyMaterial(b"k" * 32).enc_key, k.enc_key)
        self.assertNotEqual(KeyMaterial(b"j" * 32).enc_key, k.enc_key)

    def test_short_or_bad_keys_rejected(self):
        for bad in (b"short", "x" * 40, None, 5):
            with self.assertRaises(KeyMaterialError):
                KeyMaterial(bad)
        with self.assertRaises(KeyMaterialError):
            KeyMaterial.from_base64("!!!not base64!!!")
        with self.assertRaises(KeyMaterialError):
            KeyMaterial.from_base64("c2hvcnQ=")

    def test_generate_roundtrip_and_repr(self):
        text = KeyMaterial.generate_text()
        k = KeyMaterial.from_base64(text)
        self.assertNotIn(text, repr(k))
        self.assertNotIn(k.check_value + "x", repr(k))
        self.assertEqual(len(k.check_value), 16)
        self.assertNotEqual(KeyMaterial.generate_text(), text)

    def test_passphrase(self):
        a = KeyMaterial.from_passphrase("correct horse battery", b"s" * 16, n=16)
        b = KeyMaterial.from_passphrase("correct horse battery", b"s" * 16, n=16)
        c = KeyMaterial.from_passphrase("correct horse batterz", b"s" * 16, n=16)
        self.assertEqual(a.check_value, b.check_value)
        self.assertNotEqual(a.check_value, c.check_value)
        with self.assertRaises(KeyMaterialError):
            KeyMaterial.from_passphrase("short", b"s" * 16, n=16)
        with self.assertRaises(KeyMaterialError):
            KeyMaterial.from_passphrase("long enough passphrase", b"s", n=16)


class TestSecretLoading(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(self.d, True))

    def test_env_var_wins(self):
        self.assertEqual(read_secret({"A": " v "}, "A", "B"), "v")
        self.assertEqual(load_key({"TARA_CLOUD_KEY": FAKE_KEY}).check_value, KeyMaterial.from_base64(FAKE_KEY).check_value)

    def test_file_must_be_chmod_600_regular_and_not_symlink(self):
        p = os.path.join(self.d, "key")
        with open(p, "w") as f:
            f.write(FAKE_KEY)
        os.chmod(p, 0o644)
        with self.assertRaises(KeyMaterialError):
            read_secret({"F": p}, "A", "F")
        os.chmod(p, 0o600)
        self.assertEqual(read_secret({"F": p}, "A", "F"), FAKE_KEY)
        link = os.path.join(self.d, "link")
        os.symlink(p, link)
        with self.assertRaises(KeyMaterialError):
            read_secret({"F": link}, "A", "F")
        with self.assertRaises(KeyMaterialError):
            read_secret({"F": self.d}, "A", "F")

    def test_missing_secret_message_has_no_value(self):
        with self.assertRaises(KeyMaterialError) as cm:
            read_secret({}, "TARA_CLOUD_KEY", "TARA_CLOUD_KEY_FILE")
        self.assertIn("not configured", str(cm.exception))
        with self.assertRaises(KeyMaterialError):
            read_secret({"F": os.path.join(self.d, "nope")}, "A", "F")


class TestSealer(unittest.TestCase):
    def test_roundtrip_and_ciphertext_differs(self):
        s = make_sealer()
        sealed = s.seal(b"hello world", b"chunk:a")
        self.assertNotIn(b"hello world", sealed)
        self.assertEqual(s.open(sealed, b"chunk:a"), b"hello world")

    def test_tamper_anywhere_is_detected_before_decrypt(self):
        s = make_sealer()
        sealed = bytearray(s.seal(b"payload" * 10, b"aad"))
        for i in (0, 3, 6, 12, len(sealed) // 2, len(sealed) - 1):
            t = bytearray(sealed)
            t[i] ^= 1
            with self.assertRaises(IntegrityError):
                s.open(bytes(t), b"aad")
        with self.assertRaises(IntegrityError):
            s.open(bytes(sealed[:-5]), b"aad")
        with self.assertRaises(IntegrityError):
            s.open(b"", b"aad")

    def test_mac_checked_before_cipher_is_called(self):
        calls = []

        class Spy(ReversingTestDouble):
            def decrypt(self, key, blob, aad):
                calls.append(1)
                return super().decrypt(key, blob, aad)
        s = Sealer(KeyMaterial.from_base64(FAKE_KEY), Spy())
        sealed = bytearray(s.seal(b"abc", b"a"))
        sealed[8] ^= 1
        calls.clear()
        with self.assertRaises(IntegrityError):
            s.open(bytes(sealed), b"a")
        self.assertEqual(calls, [])

    def test_aad_binds_location(self):
        s = make_sealer()
        sealed = s.seal(b"data", b"chunk:ns:aaa")
        with self.assertRaises(IntegrityError):
            s.open(sealed, b"chunk:ns:bbb")

    def test_wrong_key_rejected(self):
        a, b = make_sealer(), make_sealer(KeyMaterial.generate_text())
        with self.assertRaises(IntegrityError):
            b.open(a.seal(b"data", b"x"), b"x")
        self.assertNotEqual(a.check_value, b.check_value)

    def test_other_cipher_name_rejected(self):
        class Other(ReversingTestDouble):
            name = "test-double-other"
        a = make_sealer()
        b = Sealer(KeyMaterial.from_base64(FAKE_KEY), Other())
        with self.assertRaises(IntegrityError):
            b.open(a.seal(b"x", b"y"), b"y")

    def test_keyed_ids_depend_on_key_and_label(self):
        a, b = make_sealer(), make_sealer(KeyMaterial.generate_text())
        self.assertEqual(a.keyed_id(b"chunk", b"data"), a.keyed_id(b"chunk", b"data"))
        self.assertNotEqual(a.keyed_id(b"chunk", b"data"), b.keyed_id(b"chunk", b"data"))
        self.assertNotEqual(a.keyed_id(b"chunk", b"data"), a.keyed_id(b"file", b"data"))
        self.assertEqual(len(a.keyed_id(b"chunk", b"")), 64)

    def test_refuses_fake_ciphers(self):
        keys = KeyMaterial.from_base64(FAKE_KEY)

        class Identity(Cipher):
            name = "aes-256-gcm"          # lies about its name

            def encrypt(self, key, pt, aad):
                return pt

            def decrypt(self, key, blob, aad):
                return blob

        class Named(ReversingTestDouble):
            name = "none"

        class NoAad(Cipher):
            name = "toy-noaad"

            def encrypt(self, key, pt, aad):
                return b"zz" + pt[::-1] + b"!!"

            def decrypt(self, key, blob, aad):
                return blob[2:-2][::-1]
        for c in (Identity(), Named(), NoAad()):
            with self.assertRaises(CipherUnavailable):
                Sealer(keys, c)
        with self.assertRaises(CipherUnavailable):
            Sealer(keys, object())
        with self.assertRaises(KeyMaterialError):
            Sealer(b"k" * 32, ReversingTestDouble())

    def test_no_stdlib_cipher_is_shipped(self):
        import tara_cloud.crypto as c
        ciphers = [n for n, v in vars(c).items() if isinstance(v, type) and issubclass(v, Cipher) and v is not Cipher]
        self.assertEqual(ciphers, ["AesGcmCipher"])
        self.assertIn("NO authenticated cipher", c.__doc__)

    def test_aesgcm_unavailable_message(self):
        with mock.patch.dict(sys.modules, {"cryptography.hazmat.primitives.ciphers.aead": None}):
            with self.assertRaises(CipherUnavailable) as cm:
                AesGcmCipher()
        self.assertIn("cryptography", str(cm.exception))

    @unittest.skipUnless(HAVE_CRYPTO, "optional 'cryptography' package not installed")
    def test_aesgcm_end_to_end(self):
        s = Sealer(KeyMaterial.from_base64(FAKE_KEY), AesGcmCipher())
        sealed = s.seal(b"secret data" * 100, b"loc")
        self.assertNotIn(b"secret data", sealed)
        self.assertEqual(s.open(sealed, b"loc"), b"secret data" * 100)
        self.assertNotEqual(s.seal(b"a", b"loc"), s.seal(b"a", b"loc"))       # random nonce
        with self.assertRaises(IntegrityError):
            s.open(sealed, b"other")
        t = bytearray(sealed)
        t[20] ^= 1
        with self.assertRaises(IntegrityError):
            s.open(bytes(t), b"loc")
        with self.assertRaises(IntegrityError):
            AesGcmCipher().decrypt(b"k" * 32, b"short", b"")
