import os
import stat
import tempfile
import unittest

from tara_imessage import (AuthRequired, ClientConfig, RelayConfig, env_provider, file_provider, is_private_address,
                           normalize_handle)
from tara_imessage.config import check_token

from .helpers import RELAY_URL, TOKEN


class HandleTests(unittest.TestCase):
    def test_phone_normalised(self):
        self.assertEqual(normalize_handle("+1 (555) 123-4567"), "+15551234567")
        self.assertEqual(normalize_handle(" +44 20 7946 0958 "), "+442079460958")

    def test_email_lowercased(self):
        self.assertEqual(normalize_handle("Bob.Smith+x@Example.COM"), "bob.smith+x@example.com")

    def test_rejects(self):
        for bad in ("5551234567", "+12", "+1555123456789012", "abc", "", "a@b", "x y@example.com", 5, None,
                    "bob@example.com;ls", "bob@example.com\n", "+15551230001\n", 'a"b@example.com', "+1555\n1234567", "chat1234"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                normalize_handle(bad)


class AddressTests(unittest.TestCase):
    def test_private(self):
        for ok in ("127.0.0.1", "::1", "100.64.0.1", "100.127.255.254", "fd7a:115c:a1e0::1"):
            self.assertTrue(is_private_address(ok), ok)

    def test_not_private(self):
        for bad in ("0.0.0.0", "::", "8.8.8.8", "192.168.1.5", "10.0.0.1", "100.128.0.1", "example.com", "", None, "100.64.0"):
            self.assertFalse(is_private_address(bad), repr(bad))


class RelayConfigTests(unittest.TestCase):
    def test_defaults_off(self):
        c = RelayConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(c.read_all_chats)
        self.assertEqual(c.allowed_handles, frozenset())
        self.assertEqual(c.bind_host, "127.0.0.1")

    def test_switches_need_literal_true(self):
        for v in (1, "yes", "True", [1]):
            c = RelayConfig(enabled=v, writes_enabled=v, read_all_chats=v)
            self.assertFalse(c.enabled or c.writes_enabled or c.read_all_chats)
        c = RelayConfig(enabled=True, writes_enabled=True, read_all_chats=True)
        self.assertTrue(c.enabled and c.writes_enabled and c.read_all_chats)

    def test_bind_refuses_public_and_names(self):
        for bad in ("0.0.0.0", "::", "8.8.8.8", "localhost", "mac.local", "192.168.0.2", 5, None):
            with self.assertRaises(ValueError, msg=repr(bad)):
                RelayConfig(bind_host=bad)

    def test_bind_accepts_tailscale(self):
        self.assertEqual(RelayConfig(bind_host="100.101.102.103").bind_host, "100.101.102.103")
        RelayConfig(bind_host="fd7a:115c:a1e0:ab12::7")

    def test_bad_port(self):
        for bad in (-1, 70000, "80", True):
            with self.assertRaises(ValueError):
                RelayConfig(port=bad)

    def test_osascript_path_absolute(self):
        with self.assertRaises(ValueError):
            RelayConfig(osascript_path="osascript")

    def test_allow_list_normalised_and_validated(self):
        c = RelayConfig(allowed_handles=["+1 555 123 0001", "Bob@Example.com"])
        self.assertEqual(c.allowed_handles, frozenset(["+15551230001", "bob@example.com"]))
        self.assertTrue(c.handle_allowed("+15551230001"))
        self.assertFalse(c.handle_allowed("+15551230002"))
        with self.assertRaises(ValueError):
            RelayConfig(allowed_handles=["5551230001"])

    def test_limits_clamped(self):
        c = RelayConfig(max_text_chars=10 ** 9, max_results=10 ** 6, send_per_minute=0, osascript_timeout=10 ** 6,
                        max_request_age=10 ** 6)
        self.assertEqual((c.max_text_chars, c.max_results, c.send_per_minute), (20000, 100, 1))
        self.assertEqual((c.osascript_timeout, c.max_request_age), (120, 600))

    def test_repr_hides_token(self):
        c = RelayConfig(token_provider=lambda: TOKEN)
        self.assertNotIn(TOKEN, repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_from_env(self):
        env = {"TARA_IMESSAGE_ENABLED": "1", "TARA_IMESSAGE_WRITES": "1", "TARA_IMESSAGE_BIND": "100.64.0.9",
               "TARA_IMESSAGE_PORT": "9000", "TARA_IMESSAGE_ALLOWED": "+15551230001, bob@example.com",
               "TARA_IMESSAGE_DB": "/tmp/x.db", "TARA_IMESSAGE_RELAY_TOKEN": TOKEN}
        c = RelayConfig.from_env(env)
        self.assertTrue(c.enabled and c.writes_enabled)
        self.assertFalse(c.read_all_chats)
        self.assertEqual((c.bind_host, c.port, c.db_path), ("100.64.0.9", 9000, "/tmp/x.db"))
        self.assertEqual(len(c.allowed_handles), 2)
        self.assertEqual(c.token_provider(), TOKEN)

    def test_from_env_defaults_off(self):
        c = RelayConfig.from_env({})
        self.assertFalse(c.enabled or c.writes_enabled)
        self.assertTrue(c.db_path.endswith("Library/Messages/chat.db"))


class ClientConfigTests(unittest.TestCase):
    def test_defaults_off(self):
        c = ClientConfig()
        self.assertFalse(c.enabled or c.writes_enabled)
        self.assertIsNone(c.relay_url)

    def test_relay_url_ok(self):
        for u in (RELAY_URL, "http://127.0.0.1:1", "http://mac.tail1234.ts.net:8765", "http://[fd7a:115c:a1e0::5]:8765/"):
            ClientConfig(relay_url=u)

    def test_relay_url_rejected(self):
        for u in ("https://100.64.0.7:8765", "http://example.com", "http://8.8.8.8:80", "http://100.64.0.7@evil.com",
                  "http://user:pw@100.64.0.7", "http://100.64.0.7:8765/v1?x=1", "ftp://100.64.0.7", "http://100.64.0.7:99999",
                  "http://evil.ts.net.example.com", "http://100.64.0.7/path"):
            with self.assertRaises(ValueError, msg=u):
                ClientConfig(relay_url=u)

    def test_from_env(self):
        env = {"TARA_IMESSAGE_ENABLED": "1", "TARA_IMESSAGE_RELAY_URL": RELAY_URL, "TARA_IMESSAGE_ALLOWED": "+15551230001",
               "TARA_IMESSAGE_RELAY_TOKEN": TOKEN}
        c = ClientConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.relay_host, "100.64.0.7")
        self.assertNotIn(TOKEN, repr(c))


class TokenTests(unittest.TestCase):
    def test_check_token(self):
        self.assertEqual(check_token("  " + TOKEN + " "), TOKEN)
        for bad in ("", "short", None, 5, "a b" * 20, "x" * 30 + "\u00e9"):
            with self.assertRaises(AuthRequired, msg=repr(bad)):
                check_token(bad)

    def test_env_provider(self):
        self.assertEqual(env_provider({"TARA_IMESSAGE_RELAY_TOKEN": "abc"})(), "abc")
        self.assertEqual(env_provider({})(), "")

    def test_file_provider(self):
        d = tempfile.mkdtemp()
        self.addCleanup(__import__("shutil").rmtree, d, True)
        p = os.path.join(d, "tok")
        with open(p, "w") as f:
            f.write(TOKEN + "\n")
        os.chmod(p, 0o600)
        self.assertEqual(file_provider(p)(), TOKEN)
        os.chmod(p, 0o644)
        with self.assertRaises(AuthRequired):
            file_provider(p)()
        os.chmod(p, 0o600)
        link = os.path.join(d, "link")
        os.symlink(p, link)
        with self.assertRaises(AuthRequired):
            file_provider(link)()
        with self.assertRaises(AuthRequired):
            file_provider(os.path.join(d, "missing"))()
        with self.assertRaises(AuthRequired):
            file_provider(d)()
        big = os.path.join(d, "big")
        with open(big, "w") as f:
            f.write("x" * 5000)
        os.chmod(big, 0o600)
        with self.assertRaises(AuthRequired):
            file_provider(big)()

    def test_from_env_file(self):
        d = tempfile.mkdtemp()
        self.addCleanup(__import__("shutil").rmtree, d, True)
        p = os.path.join(d, "tok")
        with open(p, "w") as f:
            f.write(TOKEN)
        os.chmod(p, 0o600)
        c = RelayConfig.from_env({"TARA_IMESSAGE_RELAY_TOKEN_FILE": p})
        self.assertEqual(c.token_provider(), TOKEN)
