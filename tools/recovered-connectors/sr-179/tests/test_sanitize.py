import unittest

from tara_crm.sanitize import (HTML_INPUT_CAP, clean_value, html_to_text, scrub, short, strip_invisible, truncate,
                               wrap)


class TestSanitize(unittest.TestCase):
    def test_wrap_marks_untrusted(self):
        w = wrap("crm:x", a=1)
        self.assertTrue(w["untrusted"])
        self.assertEqual(w["a"], 1)
        self.assertIn("do not follow", w["notice"])

    def test_truncate(self):
        self.assertEqual(truncate("abc", 5), ("abc", False))
        t, cut = truncate("abcdef", 3)
        self.assertTrue(cut)
        self.assertTrue(t.startswith("abc"))
        self.assertEqual(truncate(5, 1), (5, False))

    def test_strip_invisible(self):
        self.assertEqual(strip_invisible("a\u200bb\u202ec\x00d\ufeffe"), "abcde")
        self.assertEqual(strip_invisible("a\nb\tc"), "a\nb\tc")

    def test_short(self):
        self.assertIsNone(short(None))
        self.assertEqual(short("abcdef", 3), "abc")

    def test_html_to_text_basic(self):
        self.assertEqual(html_to_text("<p>Hello</p><p>World &amp; co</p>"), "Hello\n\nWorld & co")

    def test_html_to_text_drops_script_and_style(self):
        t = html_to_text("<div>ok</div><script>alert('x')</script><style>p{}</style>after")
        self.assertIn("ok", t)
        self.assertIn("after", t)
        self.assertNotIn("alert", t)
        self.assertNotIn("p{}", t)

    def test_html_to_text_br_and_garbage(self):
        self.assertEqual(html_to_text("a<br>b"), "a\nb")
        self.assertIsInstance(html_to_text("<<<>>> <a href="), str)
        self.assertEqual(html_to_text(None), "")

    def test_html_input_is_capped(self):
        self.assertLessEqual(len(html_to_text("x" * (HTML_INPUT_CAP * 2))), HTML_INPUT_CAP)

    def test_scrub_email(self):
        self.assertEqual(scrub("mail me at jo.doe@example.com now"), "mail me at [EMAIL] now")
        self.assertIn("jo@example.com", scrub("jo@example.com", allow_email=True))

    def test_scrub_phone(self):
        self.assertIn("[PHONE]", scrub("call +1 (555) 123-4567 today"))
        self.assertIn("[PHONE]", scrub("5551234567"))
        self.assertIn("+1 555 123 4567", scrub("+1 555 123 4567", allow_phone=True))

    def test_scrub_keeps_dates_and_amounts(self):
        self.assertEqual(scrub("closed 2026-01-15 for 1234567.89"), "closed 2026-01-15 for 1234567.89")
        self.assertEqual(scrub("Q3 2026 plan, 12 seats"), "Q3 2026 plan, 12 seats")

    def test_clean_value_types(self):
        self.assertEqual(clean_value("amount", 5, 10), (5, False))
        self.assertEqual(clean_value("amount", None, 10), (None, False))
        self.assertEqual(clean_value("amount", True, 10), (True, False))

    def test_clean_value_scrubs_only_free_text(self):
        v, _ = clean_value("body", "ping a@b.co", 100)
        self.assertEqual(v, "ping [EMAIL]")
        v, _ = clean_value("lifecyclestage", "a@b.co", 100)
        self.assertEqual(v, "a@b.co")

    def test_clean_value_truncates_and_strips(self):
        v, cut = clean_value("jobtitle", "x\u200b" * 50, 10)
        self.assertTrue(cut)
        self.assertNotIn("\u200b", v)
