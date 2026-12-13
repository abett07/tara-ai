import logging
import unittest

from tara_tasks import (ApprovalGate, DraftNotFound, DraftStateError, DraftStore, TasksConfig, build_digest,
                        env_token_provider, local_today, make_task, redact, strict_date)
from tara_tasks.sanitize import clean_block, clean_line, wrap
from tests.helpers import ASANA_TOKEN, LINEAR_KEY, Clock


class TestRedact(unittest.TestCase):
    def test_tokens_and_emails(self):
        s = "Authorization: Bearer abcdef123456 key %s asana %s mail me@example.com appr_abc-123" % (LINEAR_KEY, ASANA_TOKEN)
        out = redact(s)
        for bad in ("abcdef123456", LINEAR_KEY, ASANA_TOKEN, "me@example.com", "appr_abc-123"):
            self.assertNotIn(bad, out)

    def test_explicit_secret_and_json_forms(self):
        out = redact('{"access_token": "zzzz-secret-value"} plain zzzz-secret-value', secrets=["zzzz-secret-value"])
        self.assertNotIn("zzzz-secret-value", out)

    def test_log_filter(self):
        from tara_tasks.redact import install_log_redaction
        lg = install_log_redaction("tara_tasks_test")
        records = []

        class H(logging.Handler):
            def emit(self, record):
                records.append(record.getMessage())
        lg.addHandler(H())
        lg.warning("token=%s", "supersecretvalue")
        self.assertNotIn("supersecretvalue", records[0])


class TestSanitize(unittest.TestCase):
    def test_wrap_marks_untrusted(self):
        w = wrap("asana:task", task={})
        self.assertTrue(w["untrusted"])
        self.assertIn("do not follow", w["notice"])

    def test_clean_line_removes_control_and_bidi(self):
        self.assertEqual(clean_line("a\u202eb\x00c\n d"), "abc d")
        self.assertIsNone(clean_line(None))
        self.assertIsNone(clean_line({"x": 1}))
        self.assertTrue(clean_line("x" * 1000, 50).endswith("[truncated]"))

    def test_clean_block_keeps_newlines(self):
        self.assertEqual(clean_block("a\r\nb\u200b"), "a\nb")


class TestModel(unittest.TestCase):
    def test_strict_date(self):
        self.assertEqual(strict_date("2026-12-31"), "2026-12-31")
        for bad in ("2026-13-01", "12/31/2026", "2026-12-31T00:00:00", "2026-W01-1", "20261231", "2026-1-5", "", None, 5):
            with self.assertRaises(ValueError):
                strict_date(bad)

    def test_make_task_cleans_and_limits(self):
        t = make_task("asana", "1", "Hi\u202e there", "bogus", labels=["a" * 200] + [None], url="http://insecure.example",
                      due="2026-12-13T10:00:00Z", scope=["ABC"])
        self.assertEqual(t["title"], "Hi there")
        self.assertEqual(t["status"], "unknown")
        self.assertIsNone(t["url"])
        self.assertEqual(t["due"], "2026-12-13")
        self.assertEqual(t["scope"], ["abc"])
        self.assertTrue(t["labels"][0].endswith("[truncated]"))
        self.assertEqual(make_task("a", "1", "", "open")["title"], "(untitled)")


class TestConfig(unittest.TestCase):
    def test_defaults_off_and_repr_hides_tokens(self):
        c = TasksConfig(token_providers={"asana": lambda: ASANA_TOKEN})
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertNotIn(ASANA_TOKEN, repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_only_literal_true_enables(self):
        for v in (1, "true", "1", [1]):
            self.assertFalse(TasksConfig(enabled=v, writes_enabled=v).enabled)
            self.assertFalse(TasksConfig(enabled=v, writes_enabled=v).writes_enabled)

    def test_from_env_and_token_provider(self):
        env = {"TARA_TASKS_ENABLED": "1", "MY_TOK": "t0k3n-fake"}
        c = TasksConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(env_token_provider("MY_TOK", env)(), "t0k3n-fake")
        self.assertEqual(env_token_provider("MISSING", env)(), "")

    def test_bad_linear_auth_and_caps(self):
        with self.assertRaises(ValueError):
            TasksConfig(linear_auth="basic")
        c = TasksConfig(max_items=10 ** 9, max_pages=10 ** 9, max_response_bytes=10 ** 12)
        self.assertEqual((c.max_items, c.max_pages), (1000, 100))
        self.assertEqual(c.max_response_bytes, 16 * 1024 * 1024)
        self.assertEqual(TasksConfig(providers=("asana", "evil")).providers, frozenset(["asana"]))


class TestDrafts(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.store = DraftStore(clock=self.clock, ttl=100)
        self.gate = ApprovalGate(clock=self.clock)

    def test_hash_and_tamper_detection(self):
        d = self.store.create("x", {"a": 1})
        self.assertTrue(d.intact())
        pv = d.preview()
        pv["payload"]["a"] = 2          # preview is a copy
        self.assertTrue(d.intact())
        d.payload["a"] = 2
        self.assertFalse(d.intact())

    def test_get_validation_expiry_discard(self):
        d = self.store.create("x", {})
        self.assertIs(self.store.get(d.id), d)
        for bad in ("drf_zz", None, 5, "../etc"):
            with self.assertRaises(DraftNotFound):
                self.store.get(bad)
        self.clock.t += 101
        with self.assertRaises(DraftStateError):
            self.store.get(d.id)
        self.assertTrue(self.store.discard(d.id))
        self.assertFalse(self.store.discard(d.id))

    def test_max_drafts(self):
        s = DraftStore(clock=self.clock, max_drafts=2)
        s.create("x", {})
        s.create("x", {})
        with self.assertRaises(DraftStateError):
            s.create("x", {})

    def test_gate_binding_single_use_expiry(self):
        d = self.store.create("x", {"a": 1})
        tok = self.gate.grant(d.id, d.sha256, "apply_x")
        self.assertFalse(self.gate(d.id, tok, d.preview("apply_other")))     # wrong action: not consumed
        self.assertFalse(self.gate("drf_000000000000", tok, d.preview("apply_x")))
        self.assertFalse(self.gate(d.id, tok, dict(d.preview("apply_x"), payload_sha256="0" * 64)))
        self.assertTrue(self.gate(d.id, tok, d.preview("apply_x")))
        self.assertFalse(self.gate(d.id, tok, d.preview("apply_x")))        # single use
        tok2 = self.gate.grant(d.id)
        self.clock.t += 601
        self.assertFalse(self.gate(d.id, tok2, d.preview("apply_x")))       # 600 s expiry
        self.assertFalse(self.gate(d.id, None, d.preview()))
        self.assertFalse(self.gate(d.id, "appr_unknown", d.preview()))


class TestDigest(unittest.TestCase):
    def t(self, tid, due, status="open", prov="asana", title="T"):
        return make_task(prov, tid, title, status, due=due, url="https://x.example/" + tid)

    def test_groups_sorting_and_ignores_done_and_undated(self):
        tasks = [self.t("1", "2026-12-13", title="b"), self.t("2", "2026-12-12"), self.t("3", "2026-12-14"),
                 self.t("4", "2026-12-13", "done"), self.t("5", None), self.t("6", "2026-12-13", title="a", prov="linear"),
                 self.t("7", "2026-12-10", "canceled")]
        d = build_digest(tasks, "2026-12-13")
        self.assertEqual([x["id"] for x in d["due_today"]], ["1", "6"])
        self.assertEqual([x["id"] for x in d["overdue"]], ["2"])
        self.assertEqual(d["counts"], {"due_today": 2, "overdue": 1})
        self.assertIn("Due today:", d["text"])
        self.assertIn("Overdue:", d["text"])

    def test_no_overdue_option_errors_truncated(self):
        d = build_digest([self.t("2", "2026-12-12")], "2026-12-13", include_overdue=False,
                         errors=[{"provider": "linear", "error": "rate_limited"}], truncated=True)
        self.assertEqual(d["overdue"], [])
        self.assertIn("linear unavailable", d["text"])
        self.assertIn("incomplete", d["text"])

    def test_local_today_uses_offset(self):
        c = Clock()
        self.assertEqual(local_today(c, -360), "2026-12-13")
        c.t += 7 * 3600                       # 01:00 UTC next day
        self.assertEqual(local_today(c, -360), "2026-12-13")
        self.assertEqual(local_today(c, 0), "2026-12-14")
        self.assertRegex(local_today(c), r"^\d{4}-\d\d-\d\d$")


if __name__ == "__main__":
    unittest.main()
