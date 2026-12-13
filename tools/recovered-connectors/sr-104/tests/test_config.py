import os
import stat
import tempfile
import unittest

from tara_whatsapp import AuthRequired, WhatsAppConfig, env_provider, file_provider, normalize_number

from .helpers import NUM, PHONE_ID, WABA


class NumberTests(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual(normalize_number("+1 (555) 123-0001"), NUM)
        self.assertEqual(normalize_number(NUM), NUM)
        self.assertEqual(normalize_number("+91 98765-43210"), "919876543210")

    def test_bad_numbers(self):
        for bad in ["", "123", "abc", "+1 555 123 000 1 9999999", None, 15551230001, "1555123000a", "++15551230001"]:
            with self.assertRaises(ValueError):
                normalize_number(bad)


class ConfigTests(unittest.TestCase):
    def test_off_by_default(self):
        c = WhatsAppConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(c.media_download_enabled)
        self.assertEqual(c.allowed_numbers, frozenset())
        self.assertEqual(c.allowed_templates, frozenset())
        self.assertEqual(c.db_path, ":memory:")
        self.assertIsNone(c.media_dir)

    def test_switches_must_be_literal_true(self):
        for v in ("true", 1, "1", None, [1]):
            c = WhatsAppConfig(enabled=v, writes_enabled=v, media_download_enabled=v)
            self.assertFalse(c.enabled or c.writes_enabled or c.media_download_enabled)
        c = WhatsAppConfig(enabled=True, writes_enabled=True, media_download_enabled=True)
        self.assertTrue(c.enabled and c.writes_enabled and c.media_download_enabled)

    def test_ids_validated(self):
        for kw in ({"phone_number_id": "abc"}, {"phone_number_id": 12345}, {"phone_number_id": "+15551230001"},
                   {"waba_id": "x1"}, {"waba_id": ""}):
            with self.assertRaises(ValueError):
                WhatsAppConfig(**kw)
        WhatsAppConfig(phone_number_id=PHONE_ID, waba_id=WABA)

    def test_api_version(self):
        for bad in ("21.0", "v21", "v21.0/../x", None, "latest"):
            with self.assertRaises(ValueError):
                WhatsAppConfig(api_version=bad)
        self.assertEqual(WhatsAppConfig(api_version="v22.0").api_version, "v22.0")

    def test_window_hours(self):
        for bad in (0, -1, 25, True, "24"):
            with self.assertRaises(ValueError):
                WhatsAppConfig(window_hours=bad)
        self.assertEqual(WhatsAppConfig().window_seconds, 86400)
        self.assertEqual(WhatsAppConfig(window_hours=1).window_seconds, 3600)

    def test_allowed_numbers_normalised(self):
        c = WhatsAppConfig(allowed_numbers=["+1 555 123 0001"])
        self.assertTrue(c.number_allowed(NUM))
        self.assertFalse(c.number_allowed("15550000000"))
        with self.assertRaises(ValueError):
            WhatsAppConfig(allowed_numbers=["nope"])

    def test_template_names(self):
        WhatsAppConfig(allowed_templates=["order_update", "hello_world"])
        for bad in ("Order", "a b", "x-y", "", None):
            with self.assertRaises(ValueError):
                WhatsAppConfig(allowed_templates=[bad])

    def test_keyword_overlap_rejected(self):
        with self.assertRaises(ValueError):
            WhatsAppConfig(optout_keywords=["stop"], optin_keywords=["stop"])

    def test_webhook_path(self):
        for bad in ("webhook", "/a b", "/x?y=1", None, "/" + "a" * 200):
            with self.assertRaises(ValueError):
                WhatsAppConfig(webhook_path=bad)
        self.assertEqual(WhatsAppConfig(webhook_path="/wa/hook").webhook_path, "/wa/hook")

    def test_media_types_validated(self):
        with self.assertRaises(ValueError):
            WhatsAppConfig(allowed_media_types=["not a mime"])

    def test_caps_clamped(self):
        c = WhatsAppConfig(max_text_chars=10 ** 6, max_media_bytes=10 ** 12, max_results=10 ** 6, send_per_minute=0)
        self.assertEqual(c.max_text_chars, 4096)
        self.assertEqual(c.max_media_bytes, 64 * 1024 * 1024)
        self.assertEqual(c.max_results, 100)
        self.assertEqual(c.send_per_minute, 1)

    def test_repr_hides_secrets(self):
        c = WhatsAppConfig(token_provider=lambda: "EAASECRETSECRETSECRET1234")
        self.assertNotIn("SECRET", repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_from_env(self):
        env = {"TARA_WHATSAPP_ENABLED": "1", "TARA_WHATSAPP_WRITES": "0", "TARA_WHATSAPP_PHONE_NUMBER_ID": PHONE_ID,
               "TARA_WHATSAPP_TOKEN": "EAAFAKE", "TARA_WHATSAPP_APP_SECRET": "s", "TARA_WHATSAPP_VERIFY_TOKEN": "v"}
        c = WhatsAppConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.phone_number_id, PHONE_ID)
        self.assertEqual(c.token_provider(), "EAAFAKE")
        self.assertEqual(c.app_secret_provider(), "s")
        self.assertEqual(c.verify_token_provider(), "v")
        self.assertFalse(WhatsAppConfig.from_env({}).enabled)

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

    def _write(self, text="EAAFAKE\n", mode=0o600):
        with open(self.path, "w") as f:
            f.write(text)
        os.chmod(self.path, mode)

    def test_ok(self):
        self._write()
        self.assertEqual(file_provider(self.path)(), "EAAFAKE")

    def test_permissions_too_open(self):
        self._write(mode=0o644)
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_missing(self):
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_symlink_refused(self):
        self._write()
        link = os.path.join(self.d.name, "link")
        os.symlink(self.path, link)
        with self.assertRaises(AuthRequired):
            file_provider(link)()

    def test_directory_refused(self):
        with self.assertRaises(AuthRequired):
            file_provider(self.d.name)()

    def test_too_large(self):
        self._write("x" * 5000)
        with self.assertRaises(AuthRequired):
            file_provider(self.path)()

    def test_error_message_has_no_path_or_secret(self):
        self._write(mode=0o644)
        try:
            file_provider(self.path)()
        except AuthRequired as e:
            self.assertNotIn(self.d.name, str(e))
            self.assertNotIn("EAAFAKE", str(e))
