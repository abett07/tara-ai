import logging
import os
import stat
import tempfile
import unittest

from tests.helpers import ALICE, TOKEN, make
from tara_outlook import (ApprovalGate, AuthRequired, OutlookConfig, env_token_provider, file_token_provider,
                          install_log_redaction, msal_token_provider, redact)
from tara_outlook.config import _allow
from tara_outlook.redact import REDACTED


class Defaults(unittest.TestCase):
    def test_everything_off(self):
        c = OutlookConfig()
        self.assertEqual((c.enabled, c.writes_enabled, c.sending_enabled), (False, False, False))
        self.assertIsNone(c.allowed_recipients)
        self.assertIsNone(c.download_dir)
        self.assertEqual(c.default_timezone, "America/Chicago")

    def test_switches_need_literal_true(self):
        c = OutlookConfig(enabled=1, writes_enabled="yes", sending_enabled="true")
        self.assertEqual((c.enabled, c.writes_enabled, c.sending_enabled), (False, False, False))

    def test_from_env(self):
        env = {"TARA_OUTLOOK_ENABLED": "1", "TARA_OUTLOOK_WRITES": "1", "TARA_OUTLOOK_SCOPES": "Mail.Read Mail.ReadWrite",
               "TARA_OUTLOOK_ALLOWED_RECIPIENTS": "a@example.test, @corp.test", "TARA_OUTLOOK_TIMEZONE": "America/New_York"}
        c = OutlookConfig.from_env(env)
        self.assertTrue(c.enabled and c.writes_enabled)
        self.assertFalse(c.sending_enabled)
        self.assertEqual(c.granted_scopes, {"mail.read", "mail.readwrite"})
        self.assertEqual(c.allowed_recipients, {"a@example.test", "@corp.test"})
        self.assertEqual(c.default_timezone, "America/New_York")

    def test_bad_timezone_refused(self):
        with self.assertRaises(ValueError):
            OutlookConfig(default_timezone="Nowhere/City")

    def test_caps_clamped(self):
        c = OutlookConfig(max_attachment_bytes=10 ** 9, max_response_bytes=10 ** 10, max_body_chars=10 ** 9)
        self.assertEqual(c.max_attachment_bytes, 10 * 1024 * 1024)
        self.assertEqual(c.max_response_bytes, 16 * 1024 * 1024)
        self.assertEqual(c.max_body_chars, 50000)

    def test_repr_hides_token(self):
        c = OutlookConfig(token_provider=lambda refresh=False: TOKEN)
        self.assertNotIn(TOKEN, repr(c))
        self.assertIn("[HIDDEN]", repr(c))

    def test_scope_urls_normalised(self):
        c = OutlookConfig(granted_scopes=["https://graph.microsoft.com/Mail.Read", " MAIL.SEND "])
        self.assertEqual(c.granted_scopes, {"mail.read", "mail.send"})


class AllowList(unittest.TestCase):
    def test_entries(self):
        self.assertEqual(_allow(["A@Example.test", "@Corp.Test"]), {"a@example.test", "@corp.test"})
        self.assertIsNone(_allow(None))
        self.assertEqual(_allow([]), frozenset())

    def test_bad_entries(self):
        for bad in (["@"], ["not-an-address"], ["@a b.com"], ["a@b.com\n"]):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                _allow(bad)

    def test_recipient_ok(self):
        c = OutlookConfig(allowed_recipients=["a@example.test", "@corp.test"])
        self.assertTrue(c.recipient_ok("A@example.test"))
        self.assertTrue(c.recipient_ok("anyone@corp.test"))
        self.assertFalse(c.recipient_ok("x@example.test"))
        self.assertFalse(c.recipient_ok("x@sub.corp.test"))
        self.assertTrue(OutlookConfig().recipient_ok("any@thing.test"))
        self.assertFalse(OutlookConfig(allowed_recipients=[]).recipient_ok("any@thing.test"))


class Providers(unittest.TestCase):
    def test_env_provider_rereads(self):
        env = {}
        p = env_token_provider(env)
        with self.assertRaises(AuthRequired):
            p()
        env["TARA_OUTLOOK_ACCESS_TOKEN"] = " tok-1 "
        self.assertEqual(p(), "tok-1")
        env["TARA_OUTLOOK_ACCESS_TOKEN"] = "tok-2"
        self.assertEqual(p(refresh=True), "tok-2")

    def test_file_provider_perms(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "tok")
            with open(path, "w") as fh:
                fh.write("filetoken123\n")
            os.chmod(path, 0o644)
            with self.assertRaises(AuthRequired) as cm:
                file_token_provider(path)()
            self.assertNotIn("filetoken123", str(cm.exception))
            os.chmod(path, 0o600)
            self.assertEqual(file_token_provider(path)(), "filetoken123")
            with open(path, "w") as fh:
                fh.write("  ")
            with self.assertRaises(AuthRequired):
                file_token_provider(path)()
            with self.assertRaises(AuthRequired):
                file_token_provider(os.path.join(d, "missing"))()

    def test_msal_adapter(self):
        class App:
            def __init__(self):
                self.calls = []

            def acquire_token_silent(self, scopes, account=None, force_refresh=False):
                self.calls.append((list(scopes), account, force_refresh))
                return {"access_token": "msal-fake-1"}
        app = App()
        p = msal_token_provider(app, ["Mail.Read"], account={"home_account_id": "x"})
        self.assertEqual(p(), "msal-fake-1")
        p(refresh=True)
        self.assertEqual(app.calls[0][2], False)
        self.assertEqual(app.calls[1][2], True)

    def test_msal_adapter_errors_do_not_leak(self):
        class Bad:
            def acquire_token_silent(self, scopes, account=None):
                return {"error": "invalid_grant", "error_description": "secret detail refresh_token=abc"}

        class Boom:
            def acquire_token_silent(self, scopes, account=None):
                raise RuntimeError("client_secret=hunter2")
        for app in (Bad(), Boom()):
            with self.assertRaises(AuthRequired) as cm:
                msal_token_provider(app, ["Mail.Read"])()
            self.assertNotIn("hunter2", str(cm.exception))
            self.assertNotIn("abc", str(cm.exception))


class Redaction(unittest.TestCase):
    def test_tokens_and_emails(self):
        t = redact("Authorization: Bearer abc.def.ghi to %s with access_token=xyz123 and %s" % (ALICE, TOKEN))
        for s in ("abc.def.ghi", ALICE, "xyz123", TOKEN):
            self.assertNotIn(s, t)
        self.assertIn(REDACTED, t)

    def test_delta_and_skip_tokens(self):
        t = redact("https://graph.microsoft.com/v1.0/me/messages/delta?$deltatoken=SECRETSTATE&$skiptoken=PAGE1")
        self.assertNotIn("SECRETSTATE", t)
        self.assertNotIn("PAGE1", t)

    def test_approval_token(self):
        self.assertNotIn("appr_abcDEF_123", redact("grant appr_abcDEF_123 used"))

    def test_known_secret_replaced(self):
        self.assertNotIn("S3cretValue", redact("oops S3cretValue", secrets=["S3cretValue"]))

    def test_filter_installs_once_and_redacts(self):
        lg = install_log_redaction("tara_outlook_test")
        install_log_redaction("tara_outlook_test")
        self.assertEqual(len(lg.filters), 1)
        with self.assertLogs("tara_outlook_test", level="INFO") as cm:
            logging.getLogger("tara_outlook_test").info("token %s for %s", "access_token=ZZZ999", ALICE)
        self.assertNotIn("ZZZ999", cm.output[0])
        self.assertNotIn(ALICE, cm.output[0])


if __name__ == "__main__":
    unittest.main()
