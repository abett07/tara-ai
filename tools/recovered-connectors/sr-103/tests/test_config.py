import os
import stat
import tempfile
import unittest

from tara_rcs import (AuthRequired, RcsConfig, env_provider, file_provider, normalize_number)


class NormalizeTests(unittest.TestCase):
    def test_variants(self):
        for raw in ("+1 (555) 123-0001", "15551230001", "+1.555.123.0001", " +15551230001 "[1:-1]):
            self.assertEqual(normalize_number(raw), "+15551230001", raw)

    def test_invalid(self):
        for bad in ("", "abc", "+0123456789", "12345", "+1" + "5" * 20, None, 15551230001, "+1555123000a"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                normalize_number(bad)


class ConfigTests(unittest.TestCase):
    def test_defaults_off(self):
        c = RcsConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(c.sms_fallback_enabled)
        self.assertEqual(c.allowed_numbers, frozenset())
        self.assertEqual(c.allowed_url_hosts, frozenset())
        self.assertIsNone(c.approver)

    def test_switches_need_literal_true(self):
        for v in (1, "yes", "true", [1], object()):
            c = RcsConfig(enabled=v, writes_enabled=v, sms_fallback_enabled=v)
            self.assertFalse(c.enabled or c.writes_enabled or c.sms_fallback_enabled)
        c = RcsConfig(enabled=True, writes_enabled=True, sms_fallback_enabled=True)
        self.assertTrue(c.enabled and c.writes_enabled and c.sms_fallback_enabled)

    def test_allow_list_normalised(self):
        c = RcsConfig(allowed_numbers=["+1 555 123 0001", "15551230002"])
        self.assertTrue(c.number_allowed("+15551230001"))
        self.assertTrue(c.number_allowed("+15551230002"))
        self.assertFalse(c.number_allowed("+15551230003"))

    def test_bad_allowed_number(self):
        with self.assertRaises(ValueError):
            RcsConfig(allowed_numbers=["nope"])

    def test_agent_id_validation(self):
        RcsConfig(agent_id="my_agent_1@rbm.goog")
        for bad in ("a", "has space", "x" * 101, "bad/slash", 5):
            with self.assertRaises(ValueError, msg=repr(bad)):
                RcsConfig(agent_id=bad)

    def test_url_hosts(self):
        c = RcsConfig(allowed_url_hosts=["Media.Example.test"])
        self.assertEqual(c.allowed_url_hosts, frozenset(["media.example.test"]))
        for bad in ("http://x.test", "x.test/path", "localhost", "1.2.3.4", "a b.test", "", "*.test"):
            with self.assertRaises(ValueError, msg=bad):
                RcsConfig(allowed_url_hosts=[bad])

    def test_signature_mode(self):
        self.assertEqual(RcsConfig(signature_mode="data").signature_mode, "data")
        with self.assertRaises(ValueError):
            RcsConfig(signature_mode="md5")

    def test_keyword_overlap_rejected(self):
        with self.assertRaises(ValueError):
            RcsConfig(optout_keywords=["stop", "go"], optin_keywords=["go"])

    def test_webhook_path(self):
        RcsConfig(webhook_path="/hooks/rcs")
        for bad in ("hooks", "/a b", "/../x?y", "/" + "a" * 200):
            with self.assertRaises(ValueError, msg=bad):
                RcsConfig(webhook_path=bad)

    def test_clamps(self):
        c = RcsConfig(max_text_chars=99999, max_suggestions=99, max_card_suggestions=99, max_suggestion_chars=99,
                      max_webhook_bytes=1, send_per_minute=0, max_results=9999)
        self.assertEqual((c.max_text_chars, c.max_suggestions, c.max_card_suggestions, c.max_suggestion_chars),
                         (3072, 11, 4, 25))
        self.assertEqual(c.max_webhook_bytes, 1024)
        self.assertEqual(c.send_per_minute, 1)
        self.assertEqual(c.max_results, 100)

    def test_repr_hides_secrets(self):
        c = RcsConfig(enabled=True, token_provider=lambda: "ya29.SECRETSECRETSECRET")
        self.assertNotIn("SECRET", repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_from_env(self):
        env = {"TARA_RCS_ENABLED": "1", "TARA_RCS_WRITES": "0", "TARA_RCS_AGENT_ID": "agent_x1",
               "TARA_RCS_TOKEN": "tok-1", "TARA_RCS_WEBHOOK_SECRET": "s-1", "TARA_RCS_CLIENT_TOKEN": "c-1"}
        c = RcsConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.agent_id, "agent_x1")
        self.assertEqual(c.token_provider(), "tok-1")
        self.assertEqual(c.webhook_secret_provider(), "s-1")
        self.assertEqual(c.client_token_provider(), "c-1")

    def test_from_env_defaults_off(self):
        c = RcsConfig.from_env({})
        self.assertFalse(c.enabled or c.writes_enabled or c.sms_fallback_enabled)
        self.assertIsNone(c.agent_id)

    def test_env_provider_reads_lazily(self):
        env = {}
        p = env_provider(env, "X")
        self.assertEqual(p(), "")
        env["X"] = "later"
        self.assertEqual(p(), "later")


class FileProviderTests(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.TemporaryDirectory()
        self.addCleanup(self.d.cleanup)
        self.path = os.path.join(self.d.name, "tok")

    def write(self, text, mode=0o600):
        with open(self.path, "w") as f:
            f.write(text)
        os.chmod(self.path, mode)

    def test_ok(self):
        self.write("  abc123\n")
        self.assertEqual(file_provider(self.path)(), "abc123")

    def test_group_readable_refused(self):
        self.write("abc", 0o640)
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_missing(self):
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_symlink_refused(self):
        self.write("abc")
        link = os.path.join(self.d.name, "link")
        os.symlink(self.path, link)
        with self.assertRaises(AuthRequired):
            file_provider(link)()

    def test_directory_refused(self):
        with self.assertRaises(AuthRequired):
            file_provider(self.d.name)()

    def test_too_large(self):
        self.write("x" * 5000)
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_error_does_not_leak_path_contents(self):
        self.write("SUPERSECRETVALUE", 0o644)
        try:
            file_provider(self.path)()
        except AuthRequired as e:
            self.assertNotIn("SUPERSECRETVALUE", str(e))


if __name__ == "__main__":
    unittest.main()
