import logging
import os
import socket
import stat
import tempfile
import unittest
from unittest import mock

from tara_cloud import (AesGcmCipher, ApprovalGate, CloudConfig, CloudTools, KeyMaterial, LocalDirBackend, Sealer,
                        StateStore, SyncEngine)
from tara_cloud.errors import RollbackDetected
from tara_cloud.redact import RedactingFilter, install_log_redaction, log_url, redact
from tara_cloud.sanitize import clean_text, strip_invisible, truncate, wrap
from tests.helpers import FAKE_KEY, Env, make_sealer

try:
    import cryptography  # noqa: F401
    HAVE_CRYPTO = True
except ImportError:
    HAVE_CRYPTO = False


class TestNoNetwork(Env):
    def test_full_cycle_never_opens_a_socket(self):
        self.setup_env()
        with mock.patch.object(socket, "socket", side_effect=AssertionError("network used")), \
                mock.patch.object(socket, "create_connection", side_effect=AssertionError("network used")):
            self.write("data/a", b"a")
            self.push()
            os.unlink(os.path.join(self.root, "data/a"))
            self.approve_apply(self.tools.draft_restore())
            self.tools.verify(deep=True)
            self.tools.list_snapshots()


class TestRealLocalBackendTwoDevices(unittest.TestCase):
    def build(self, name, cipher_factory, store, key):
        root = os.path.join(self.tmp, name)
        os.makedirs(os.path.join(root, "notes"))
        gate = ApprovalGate()
        cfg = CloudConfig(enabled=True, writes_enabled=True, sync_root=root, sync_paths=["notes"], approver=gate,
                          device_id=name, chunk_size=64 << 10)
        eng = SyncEngine(cfg, LocalDirBackend(store), Sealer(KeyMaterial.from_base64(key), cipher_factory()), StateStore())
        return root, gate, CloudTools(cfg, eng), eng

    def apply(self, tools, gate, d):
        dr = tools.drafts.get(d["draft_id"])
        return tools.apply_draft(dr.id, gate.grant(dr.id, dr.sha256, "apply_" + dr.kind))

    def run_cycle(self, cipher_factory):
        self.tmp = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(self.tmp, True))
        store, key = os.path.join(self.tmp, "store"), KeyMaterial.generate_text()
        r1, g1, t1, e1 = self.build("laptop", cipher_factory, store, key)
        r2, g2, t2, e2 = self.build("pi", cipher_factory, store, key)
        with open(os.path.join(r1, "notes/plan.md"), "wb") as f:
            f.write(b"top secret plan " * 10000)          # > 1 chunk
        self.apply(t1, g1, t1.draft_push())
        self.apply(t2, g2, t2.draft_restore())
        with open(os.path.join(r2, "notes/plan.md"), "rb") as f:
            self.assertEqual(f.read(), b"top secret plan " * 10000)
        raw = b""
        for dp, _, fs in os.walk(store):
            for fn in fs:
                with open(os.path.join(dp, fn), "rb") as f:
                    raw += f.read()
        self.assertNotIn(b"top secret", raw)
        self.assertNotIn(b"plan.md", raw)
        self.assertTrue(t2.verify(deep=True)["ok"])
        self.assertEqual(t2.draft_push(), {"nothing_to_push": True})

    def test_with_test_double(self):
        from tests.helpers import ReversingTestDouble
        self.run_cycle(ReversingTestDouble)

    @unittest.skipUnless(HAVE_CRYPTO, "optional 'cryptography' package not installed")
    def test_with_real_aes_gcm(self):
        self.run_cycle(AesGcmCipher)


class TestState(unittest.TestCase):
    def test_persistence_permissions_and_rollback_memory(self):
        d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(d, True))
        p = os.path.join(d, "s", "state.json")
        s = StateStore(p)
        self.assertEqual(s.get("tara"), {"last_synced": None, "last_seq": 0})
        s.update("tara", last_synced="a" * 32, last_seq=5)
        s.update("tara", last_seq=3)                       # never goes backwards
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
        s2 = StateStore(p)
        self.assertEqual(s2.get("tara"), {"last_synced": "a" * 32, "last_seq": 5})
        self.assertEqual(s2.get("other")["last_seq"], 0)

    def test_corrupt_state_file_is_ignored(self):
        d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(d, True))
        p = os.path.join(d, "state.json")
        with open(p, "w") as f:
            f.write("{not json")
        self.assertEqual(StateStore(p).get("x")["last_seq"], 0)

    def test_rollback_check_survives_restart(self):
        env = Env()
        env.setup_env = Env.setup_env.__get__(env)
        env.setUp = lambda: None
        env.setup_env()
        env.write("data/a", b"a")
        env.push()
        old = dict(env.backend._o)
        env.write("data/a", b"b")
        env.push()
        d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(d, True))
        p = os.path.join(d, "state.json")
        env.engine.state.update(env.cfg.namespace, last_seq=2)
        StateStore(p).update(env.cfg.namespace, last_seq=2)
        env.backend._o["tara/head"] = old["tara/head"]
        fresh = SyncEngine(env.cfg, env.backend, env.sealer, StateStore(p), env.clock)
        with self.assertRaises(RollbackDetected):
            fresh.read_head()


class TestRedactAndSanitize(unittest.TestCase):
    def test_redact_secrets_urls_emails(self):
        text = ("Authorization: Bearer abc.def.ghi\npassword=hunter2hunter2 url=https://u:p@pi.ts.net/a/b?sig=SECRET#frag "
                "me@example.com AKIAABCDEFGHIJKLMNOP secret_key: zzzz1234 Basic dXNlcjpwYXNz")
        out = redact(text)
        for leak in ("abc.def.ghi", "hunter2", "SECRET", "frag", "u:p@", "me@example.com", "AKIAABCDEFGHIJKLMNOP",
                     "zzzz1234", "dXNlcjpwYXNz"):
            self.assertNotIn(leak, out)
        self.assertIn("https://pi.ts.net/a/b", out)

    def test_redact_explicit_secrets_and_none(self):
        self.assertEqual(redact(None), "")
        self.assertNotIn(FAKE_KEY, redact("key is " + FAKE_KEY, secrets=[FAKE_KEY]))
        self.assertEqual(redact("abc", secrets=["abc"]), "abc")           # too short to treat as a secret

    def test_log_url(self):
        self.assertEqual(log_url("http://h:9000/p?q=1"), "http://h/p")
        self.assertEqual(log_url("http://[bad"), "[url]")

    def test_logging_filter_redacts(self):
        lg = install_log_redaction("tara_cloud.test")
        install_log_redaction("tara_cloud.test")
        self.assertEqual(sum(isinstance(f, RedactingFilter) for f in lg.filters), 1)
        rec = logging.LogRecord("x", logging.INFO, "f", 1, "token=%s", ("abcdef123456",), None)
        RedactingFilter().filter(rec)
        self.assertNotIn("abcdef123456", rec.getMessage())

    def test_sanitize(self):
        self.assertEqual(strip_invisible("a\u202eb\x00c\u200bd"), "abcd")
        self.assertEqual(clean_text("  a \n\t b  "), "a b")
        self.assertIsNone(clean_text("   "))
        self.assertIsNone(clean_text({"a": 1}))
        self.assertTrue(clean_text("x" * 500, 50).endswith("...[truncated]"))
        self.assertEqual(truncate("abc", 5), ("abc", False))
        w = wrap("src", a=1)
        self.assertTrue(w["untrusted"] and w["a"] == 1 and "do not follow" in w["notice"])
