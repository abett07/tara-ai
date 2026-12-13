import logging
import os
import stat
import tempfile
import unittest

from tests.helpers import CLIENT_SECRET, TOKEN
from tara_vanta import (AuthRequired, VantaConfig, env_secret, env_token_provider, file_secret, file_token_provider,
                        install_log_redaction, redact)
from tara_vanta.redact import REDACTED, RedactingFilter


class Redact(unittest.TestCase):
    def test_known_secret(self):
        self.assertNotIn("supersecretvalue", redact("x supersecretvalue y", ["supersecretvalue"]))

    def test_short_secret_ignored(self):
        self.assertEqual(redact("abc", ["abc"]), "abc")

    def test_bearer(self):
        self.assertNotIn("abcDEF123", redact("Authorization: Bearer abcDEF123"))

    def test_jwt_shape(self):
        self.assertNotIn("FAKEPAYLOAD", redact("tok " + TOKEN))

    def test_client_secret_pairs(self):
        for raw in ('client_secret=abcd1234', '"client_secret": "abcd1234"', "access_token: abcd1234", "client_id=abcd1234"):
            self.assertNotIn("abcd1234", redact(raw), raw)

    def test_approval_token(self):
        self.assertNotIn("appr_abc123", redact("token appr_abc123"))

    def test_emails_masked_by_default(self):
        self.assertEqual(redact("mail bob@example.test now"), "mail [EMAIL] now")
        self.assertIn("bob@example.test", redact("mail bob@example.test", emails=False))

    def test_none(self):
        self.assertEqual(redact(None), "")

    def test_filter_redacts_log_record(self):
        rec = logging.LogRecord("x", logging.INFO, "f", 1, "token %s", (TOKEN,), None)
        RedactingFilter().filter(rec)
        self.assertNotIn("FAKEPAYLOAD", rec.msg)

    def test_install_log_redaction_idempotent(self):
        lg = install_log_redaction("tara_vanta_test")
        install_log_redaction("tara_vanta_test")
        self.assertEqual(len([f for f in lg.filters if isinstance(f, RedactingFilter)]), 1)


class Config(unittest.TestCase):
    def test_everything_off_by_default(self):
        c = VantaConfig()
        self.assertIs(c.enabled, False)
        self.assertIs(c.writes_enabled, False)
        self.assertEqual(c.upload_dirs, ())
        self.assertEqual(c.granted_scopes, frozenset())
        self.assertIs(c.include_people_email, False)
        self.assertIsNone(c.approver)

    def test_switches_need_literal_true(self):
        c = VantaConfig(enabled=1, writes_enabled="yes", include_people_email="true")
        self.assertIs(c.enabled, False)
        self.assertIs(c.writes_enabled, False)
        self.assertIs(c.include_people_email, False)

    def test_from_env(self):
        c = VantaConfig.from_env({"TARA_VANTA_ENABLED": "1", "TARA_VANTA_WRITES": "1", "TARA_VANTA_SCOPES": "vanta-api.all:read, vanta-api.all:write",
                                  "TARA_VANTA_UPLOAD_DIRS": os.pathsep.join(["/tmp", "/var"]), "TARA_VANTA_PEOPLE_EMAIL": "1"})
        self.assertTrue(c.enabled and c.writes_enabled and c.include_people_email)
        self.assertEqual(c.granted_scopes, frozenset({"vanta-api.all:read", "vanta-api.all:write"}))
        self.assertEqual(len(c.upload_dirs), 2)

    def test_from_env_defaults_off(self):
        c = VantaConfig.from_env({})
        self.assertFalse(c.enabled or c.writes_enabled)

    def test_repr_hides_provider(self):
        c = VantaConfig(token_provider=lambda refresh=False: TOKEN)
        self.assertNotIn("lambda", repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_caps_clamped(self):
        c = VantaConfig(max_upload_bytes=10 ** 9, max_response_bytes=10 ** 10, max_comment_chars=10 ** 9)
        self.assertEqual(c.max_upload_bytes, 20 * 1024 * 1024)
        self.assertEqual(c.max_response_bytes, 16 * 1024 * 1024)
        self.assertEqual(c.max_comment_chars, 10000)
        self.assertEqual(VantaConfig(max_upload_bytes=0).max_upload_bytes, 1)

    def test_scope_normalized(self):
        self.assertEqual(VantaConfig(granted_scopes=[" Vanta-API.All:Read "]).granted_scopes, frozenset({"vanta-api.all:read"}))

    def test_env_token_provider(self):
        env = {"X": " tok "}
        self.assertEqual(env_token_provider(env, "X")(), "tok")
        with self.assertRaises(AuthRequired):
            env_token_provider({}, "X")()

    def test_env_secret(self):
        self.assertEqual(env_secret("S", {"S": " v "})(), "v")
        with self.assertRaises(AuthRequired):
            env_secret("S", {})()

    @unittest.skipUnless(os.name == "posix", "posix permissions")
    def test_file_secret_permissions(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "s")
            with open(p, "w") as fh:
                fh.write(CLIENT_SECRET + "\n")
            os.chmod(p, 0o644)
            with self.assertRaises(AuthRequired) as cm:
                file_secret(p)()
            self.assertNotIn(CLIENT_SECRET, str(cm.exception))
            os.chmod(p, 0o600)
            self.assertEqual(file_secret(p)(), CLIENT_SECRET)
            self.assertEqual(file_token_provider(p)(), CLIENT_SECRET)

    def test_file_secret_missing_and_empty(self):
        with tempfile.TemporaryDirectory() as d:
            with self.assertRaises(AuthRequired):
                file_secret(os.path.join(d, "none"))()
            p = os.path.join(d, "e")
            with open(p, "w") as fh:
                fh.write("  \n")
            os.chmod(p, stat.S_IRUSR | stat.S_IWUSR)
            with self.assertRaises(AuthRequired):
                file_secret(p)()


if __name__ == "__main__":
    unittest.main()
