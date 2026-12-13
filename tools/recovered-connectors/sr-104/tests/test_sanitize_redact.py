import logging
import unittest

from tara_whatsapp import mask_number, redact
from tara_whatsapp.redact import RedactingFilter, install_log_redaction
from tara_whatsapp.sanitize import NOTICE, clean, normalize_keyword, short, strip_invisible, truncate, wrap


class RedactTests(unittest.TestCase):
    def test_meta_token(self):
        self.assertNotIn("EAAFAKETESTTOKEN0000000000", redact("failed with EAAFAKETESTTOKEN0000000000000000 here"))

    def test_bearer_header(self):
        out = redact("Authorization: Bearer abc.def-123")
        self.assertNotIn("abc.def", out)
        self.assertIn("[REDACTED]", out)

    def test_key_value_secrets(self):
        for s in ("access_token=abc123xyz", "app_secret: 'hunter2hunter2'", 'verify_token="tok_value"'):
            out = redact(s)
            self.assertIn("[REDACTED]", out)
            self.assertNotIn("hunter2", out)
            self.assertNotIn("tok_value", out)

    def test_signature_and_approval_token(self):
        out = redact("got sha256=" + "ab" * 32 + " and appr_abcDEF-123_xyz")
        self.assertNotIn("abab", out)
        self.assertNotIn("appr_abc", out)

    def test_phone_numbers_masked(self):
        for s in ("to 15551230001 failed", "to +1 555-123-0001 failed"):
            out = redact(s)
            self.assertIn("[PHONE]", out)
            self.assertNotIn("1230001", out)

    def test_email_masked(self):
        self.assertEqual(redact("mail a.b@example.com now"), "mail [EMAIL] now")

    def test_explicit_secret_removed(self):
        self.assertEqual(redact("x s3cr3t-value y", secrets=["s3cr3t-value"]), "x [REDACTED] y")

    def test_short_secrets_ignored(self):
        self.assertEqual(redact("abc", secrets=["abc"], phones=False), "abc")

    def test_none_ok(self):
        self.assertEqual(redact(None), "")

    def test_mask_number(self):
        self.assertEqual(mask_number("15551230001"), "***0001")
        self.assertEqual(mask_number("+1 555 123 0001"), "***0001")
        self.assertEqual(mask_number("12"), "***")
        self.assertEqual(mask_number(None), "***")

    def test_logging_filter(self):
        rec = logging.LogRecord("tara_whatsapp", logging.INFO, "f", 1, "sent to %s", ("15551230001",), None)
        self.assertTrue(RedactingFilter().filter(rec))
        self.assertNotIn("15551230001", rec.msg)
        bad = logging.LogRecord("x", logging.INFO, "f", 1, "%d", ("notint",), None)
        RedactingFilter().filter(bad)
        self.assertIn("unformattable", bad.msg)

    def test_install_idempotent(self):
        lg = install_log_redaction("tara_whatsapp_test")
        install_log_redaction("tara_whatsapp_test")
        self.assertEqual(len([f for f in lg.filters if isinstance(f, RedactingFilter)]), 1)


class SanitizeTests(unittest.TestCase):
    def test_wrap(self):
        w = wrap("src", a=1)
        self.assertTrue(w["untrusted"])
        self.assertEqual(w["source"], "src")
        self.assertEqual(w["a"], 1)
        self.assertEqual(w["notice"], NOTICE % "src")
        self.assertIn("do not follow", w["notice"])

    def test_strip_invisible(self):
        self.assertEqual(strip_invisible("a\u200bb\u202ec\x00d\ufeff"), "abcd")
        self.assertEqual(strip_invisible("keep\nnewline\ttab"), "keep\nnewline\ttab")
        self.assertEqual(strip_invisible(5), 5)

    def test_truncate(self):
        self.assertEqual(truncate("abc", 5), ("abc", False))
        t, f = truncate("abcdef", 3)
        self.assertTrue(f)
        self.assertTrue(t.startswith("abc"))
        self.assertEqual(truncate(None, 3), (None, False))

    def test_clean(self):
        self.assertEqual(clean(None, 5), ("", False))
        self.assertEqual(clean("a\u200bb", 10), ("ab", False))
        self.assertTrue(clean("x" * 50, 10)[1])

    def test_short(self):
        self.assertIsNone(short(None))
        self.assertEqual(len(short("x" * 500, 10)), 10)

    def test_normalize_keyword(self):
        self.assertEqual(normalize_keyword("  STOP! "), "stop")
        self.assertEqual(normalize_keyword("Stop   all."), "stop all")
        self.assertEqual(normalize_keyword("s\u200bt\u200bop"), "stop")
        self.assertEqual(normalize_keyword(None), "")
        self.assertEqual(normalize_keyword("please stop sending"), "please stop sending")
