import logging
import os
import stat
import unittest

from tests.helpers import TOKEN, TmpCase
from tara_onedrive import (ApprovalGate, FileDeltaStore, MemoryDeltaStore, OneDriveConfig, install_log_redaction, redact)
from tara_onedrive.config import env_token_provider, file_token_provider
from tara_onedrive.content import clean_text, looks_secret_name, safe_local_name, truncate, valid_remote_name
from tara_onedrive.errors import AuthRequired, OneDriveError
from tests.helpers import Clock, wr


class Config(unittest.TestCase):
    def test_off_by_default_and_literal_true(self):
        c = OneDriveConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.allowed_write_drive_ids, frozenset())
        self.assertFalse(c.allow_anonymous_links)
        self.assertIsNone(c.download_dir)
        self.assertIsNone(c.upload_dir)
        for v in (1, "yes", "true", [1]):
            c = OneDriveConfig(enabled=v, writes_enabled=v, allow_anonymous_links=v)
            self.assertFalse(c.enabled)
            self.assertFalse(c.writes_enabled)
            self.assertFalse(c.allow_anonymous_links)
        self.assertTrue(OneDriveConfig(enabled=True, writes_enabled=True).writes_enabled)

    def test_caps_are_bounded(self):
        c = OneDriveConfig(max_download_bytes=10 ** 12, max_upload_bytes=10 ** 12, max_anonymous_days=999, max_retries=99)
        self.assertLessEqual(c.max_download_bytes, 256 * 1024 * 1024)
        self.assertLessEqual(c.max_upload_bytes, 64 * 1024 * 1024)
        self.assertEqual(c.max_anonymous_days, 30)
        self.assertEqual(c.max_retries, 8)
        self.assertEqual(OneDriveConfig(max_download_bytes=-5).max_download_bytes, 1)

    def test_scope_names_normalised(self):
        c = OneDriveConfig(granted_scopes=["https://graph.microsoft.com/Files.Read.All", " Sites.Read.All "])
        self.assertEqual(c.granted_scopes, frozenset(["files.read.all", "sites.read.all"]))

    def test_from_env(self):
        env = {"TARA_ONEDRIVE_ENABLED": "1", "TARA_ONEDRIVE_WRITES": "0", "TARA_ONEDRIVE_SCOPES": "Files.Read.All Sites.Read.All",
               "TARA_ONEDRIVE_DRIVES": "me d1", "TARA_ONEDRIVE_WRITE_DRIVES": "me", "TARA_ONEDRIVE_DOWNLOAD_DIR": "/x"}
        c = OneDriveConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.allowed_drive_ids, frozenset(["me", "d1"]))
        self.assertEqual(c.allowed_write_drive_ids, frozenset(["me"]))
        self.assertEqual(c.download_dir, "/x")
        self.assertFalse(OneDriveConfig.from_env({}).enabled)

    def test_repr_hides_token(self):
        c = OneDriveConfig(token_provider=lambda refresh=False: TOKEN)
        self.assertNotIn(TOKEN, repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_env_token_provider(self):
        p = env_token_provider({"TARA_ONEDRIVE_ACCESS_TOKEN": " " + TOKEN + " "})
        self.assertEqual(p(), TOKEN)
        with self.assertRaises(AuthRequired):
            env_token_provider({})()


class TokenFile(TmpCase):
    def test_file_token_provider_permissions(self):
        p = os.path.join(self.root, "tok")
        wr(p, TOKEN + "\n")
        os.chmod(p, 0o644)
        with self.assertRaises(AuthRequired) as cm:
            file_token_provider(p)()
        self.assertNotIn(TOKEN, str(cm.exception))
        os.chmod(p, 0o600)
        self.assertEqual(file_token_provider(p)(), TOKEN)
        with self.assertRaises(AuthRequired):
            file_token_provider(os.path.join(self.root, "missing"))()
        wr(p)
        os.chmod(p, 0o600)
        with self.assertRaises(AuthRequired):
            file_token_provider(p)()

    def test_file_delta_store(self):
        p = os.path.join(self.root, "delta.json")
        s = FileDeltaStore(p)
        self.assertEqual(s.load("k"), {})
        s.save("k", {"token": "FAKETOKEN1"})
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
        self.assertEqual(FileDeltaStore(p).load("k"), {"token": "FAKETOKEN1"})
        s.clear("k")
        self.assertEqual(s.load("k"), {})
        s.save("k", {"token": "x"})
        os.chmod(p, 0o644)
        with self.assertRaises(OneDriveError):
            s.load("k")
        os.chmod(p, 0o600)
        wr(p, "not json")
        with self.assertRaises(OneDriveError):
            s.load("k")
        self.assertEqual([f for f in os.listdir(self.root) if f.endswith(".tmp")], [])

    def test_memory_delta_store_returns_copies(self):
        s = MemoryDeltaStore()
        s.save("a", {"token": "t"})
        s.load("a")["token"] = "changed"
        self.assertEqual(s.load("a")["token"], "t")


class Redaction(unittest.TestCase):
    def test_tokens_links_emails(self):
        text = ("Authorization: Bearer %s failed for alex@example.invalid; access_token=abc123 "
                "see https://contoso-my.sharepoint.com/personal/x/download.aspx?tempauth=SECRET and "
                "https://1drv.ms/u/s!FAKE and appr_abcDEF-12 and deltatoken=ZZZZZZ") % TOKEN
        out = redact(text)
        for s in (TOKEN, "alex@example.invalid", "abc123", "SECRET", "1drv.ms/u", "appr_abcDEF", "ZZZZZZ"):
            self.assertNotIn(s, out)
        self.assertIn("[LINK]", out)
        self.assertIn("[EMAIL]", out)

    def test_known_secret_and_none(self):
        self.assertEqual(redact("pw is hunter2hunter2", ["hunter2hunter2"]), "pw is [REDACTED]")
        self.assertEqual(redact(None), "")
        self.assertEqual(redact("hi", ["ab"]), "hi")      # secrets shorter than 4 chars are ignored

    def test_log_filter(self):
        lg = install_log_redaction("tara_onedrive.test")
        install_log_redaction("tara_onedrive.test")
        self.assertEqual(len(lg.filters), 1)
        recs = []

        class H(logging.Handler):
            def emit(self, r):
                recs.append(self.format(r))
        h = H()
        lg.addHandler(h)
        lg.propagate = False
        lg.warning("token=%s user=%s", "SECRETVALUE", "bob@example.invalid")
        lg.removeHandler(h)
        self.assertEqual(len(recs), 1)
        self.assertNotIn("SECRETVALUE", recs[0])
        self.assertNotIn("bob@example.invalid", recs[0])


class Content(unittest.TestCase):
    def test_clean_text(self):
        self.assertEqual(clean_text("a\x00b\x1b[0mc\u202eexe.txt\u200b"), "a b [0mcexe.txt")
        self.assertIsNone(clean_text(None))
        self.assertIsNone(clean_text(5))
        self.assertTrue(clean_text("x" * 1000, 10).endswith("...[truncated]"))
        self.assertEqual(truncate(5, 3), 5)

    def test_valid_remote_name(self):
        for ok in ("report.txt", "Q3 plan (final).docx", "caf\u00e9.md", "a" * 255):
            self.assertTrue(valid_remote_name(ok), ok)
        for bad in ("", " x", "x ", "x.", ".", "..", "a/b", "a\\b", "a:b", "a*b", "a?b", 'a"b', "a<b", "a|b", "a%b", "a\x00b",
                    "a\nb", "a\u202eb", "a" * 256, "~$lock.docx", "CON", "nul", None, 5):
            self.assertFalse(valid_remote_name(bad), repr(bad))

    def test_safe_local_name(self):
        self.assertEqual(safe_local_name("../../etc/passwd"), ".._.._etc_passwd".lstrip("."))
        self.assertNotIn("/", safe_local_name("a/b\\c"))
        self.assertEqual(safe_local_name("CON.txt"), "_CON.txt")
        self.assertEqual(safe_local_name(""), "download")
        self.assertEqual(safe_local_name("..."), "download")
        self.assertEqual(safe_local_name(None), "download")
        self.assertLessEqual(len(safe_local_name("x" * 500 + ".pdf").encode()), 140)
        self.assertTrue(safe_local_name("x" * 500 + ".pdf").endswith(".pdf"))
        self.assertNotIn("\u202e", safe_local_name("a\u202eb.txt"))

    def test_secret_names(self):
        for n in (".env", ".env.local", "id_rsa", "server.pem", "my.key", "credentials.json", "token.txt", "secrets.yaml",
                  "vault.kdbx"):
            self.assertTrue(looks_secret_name(n), n)
        for n in ("report.txt", "Q3 password policy.docx", "keynote.pptx", "notes.md"):
            self.assertFalse(looks_secret_name(n), n)


class Gate(unittest.TestCase):
    def test_gate_semantics(self):
        clk = Clock()
        g = ApprovalGate(clock=clk)
        pv = {"payload_sha256": "h1", "action": "apply"}
        t = g.grant("drf_a", "h1", "apply")
        self.assertFalse(g("drf_b", t, pv))                       # wrong draft: not consumed
        self.assertFalse(g("drf_a", t, {"payload_sha256": "h2", "action": "apply"}))   # changed content: not consumed
        self.assertTrue(g("drf_a", t, pv))
        self.assertFalse(g("drf_a", t, pv))                       # single use
        t = g.grant("drf_a", "h1")
        clk.advance(601)
        self.assertFalse(g("drf_a", t, pv))                       # 600 s expiry
        self.assertFalse(g("drf_a", None, pv))
        self.assertFalse(g("drf_a", "appr_unknown", pv))
        with self.assertRaises(TypeError):
            g.grant("drf_a")                                      # content hash is mandatory
        t = g.grant("drf_a", "h1")
        clk.advance(599)
        self.assertTrue(g("drf_a", t, pv))


if __name__ == "__main__":
    unittest.main()
