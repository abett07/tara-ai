import logging
import unittest

from tara_push.redact import (REDACTED, RedactingFilter, host_only, install_log_redaction, log_url, redact,
                              redact_content)
from tara_push.sanitize import clean_text, strip_invisible, truncate, wrap


class RedactTests(unittest.TestCase):
    def test_known_secrets(self):
        self.assertNotIn("sekrit-topic", redact("topic sekrit-topic failed", ["sekrit-topic"]))

    def test_short_secret_ignored(self):
        self.assertEqual(redact("abc", ["ab"]), "abc")

    def test_bearer_and_headers(self):
        out = redact("Authorization: Bearer abc.def.ghi and X-Gotify-Key: k123456")
        self.assertNotIn("abc.def", out)
        self.assertNotIn("k123456", out)

    def test_topic_kv(self):
        self.assertNotIn("zzzz1234", redact("topic=zzzz1234"))

    def test_url_query_removed(self):
        out = redact("GET https://u:p@host.example:8080/a/b?token=1#x failed")
        self.assertIn("https://host.example/a/b", out)
        self.assertNotIn("token", out)
        self.assertNotIn("u:p", out)

    def test_email(self):
        self.assertEqual(redact("mail a.b@example.com now"), "mail [EMAIL] now")

    def test_none(self):
        self.assertEqual(redact(None), "")

    def test_log_url_and_host_only(self):
        self.assertEqual(log_url("https://h.example/p?q=1"), "https://h.example/p")
        self.assertEqual(log_url("https://[bad"), "[url]")
        self.assertEqual(host_only("https://h.example:81/x"), "h.example")
        self.assertEqual(host_only("https://[bad"), "[host]")


class ContentRedactionTests(unittest.TestCase):
    def test_links_removed(self):
        self.assertEqual(redact_content("see https://evil.example/x?y=1 now"), "see [link] now")

    def test_phone_and_long_numbers(self):
        self.assertIn("[NUMBER]", redact_content("call +1 (940) 555-0134 today"))
        self.assertIn("[NUMBER]", redact_content("card 4111 1111 1111 1111"))
        self.assertIn("[NUMBER]", redact_content("ssn 123-45-6789"))

    def test_short_numbers_kept(self):
        self.assertEqual(redact_content("3 new items at 5 pm"), "3 new items at 5 pm")

    def test_otp(self):
        out = redact_content("Your code is 482913, do not share")
        self.assertNotIn("482913", out)
        out = redact_content("password: hunter2x")
        self.assertNotIn("hunter2x", out)

    def test_otp_needs_digit(self):
        self.assertEqual(redact_content("the code review is done"), "the code review is done")

    def test_prefixed_and_long_tokens(self):
        self.assertNotIn("ghp_abcdefghijklmnop", redact_content("t=ghp_abcdefghijklmnop"))
        self.assertNotIn("A" * 40, redact_content("x " + "A" * 40))
        self.assertNotIn("AKIA1234567890ABCD", redact_content("AKIA1234567890ABCD"))

    def test_email_removed(self):
        self.assertIn("[EMAIL]", redact_content("from bob@example.com"))

    def test_extra_secrets(self):
        self.assertNotIn("my-topic-9", redact_content("topic my-topic-9", ["my-topic-9"]))
        self.assertIn(REDACTED, redact_content("topic my-topic-9", ["my-topic-9"]))


class FilterTests(unittest.TestCase):
    def test_filter_redacts_records(self):
        rec = logging.LogRecord("tara_push", logging.INFO, "f", 1, "Bearer %s", ("secret123456",), None)
        self.assertTrue(RedactingFilter().filter(rec))
        self.assertNotIn("secret123456", rec.msg)

    def test_filter_survives_bad_record(self):
        rec = logging.LogRecord("tara_push", logging.INFO, "f", 1, "%d", ("x",), None)
        self.assertTrue(RedactingFilter().filter(rec))
        self.assertIn("unformattable", rec.msg)

    def test_install_once(self):
        lg = install_log_redaction("tara_push_test_logger")
        install_log_redaction("tara_push_test_logger")
        self.assertEqual(len([x for x in lg.filters if isinstance(x, RedactingFilter)]), 1)


class SanitizeTests(unittest.TestCase):
    def test_strip_invisible(self):
        self.assertEqual(strip_invisible("a\u202eb\u200bc\x00d"), "abcd")
        self.assertEqual(strip_invisible(5), 5)

    def test_clean_text(self):
        self.assertEqual(clean_text("  a \n\t b  "), "a b")
        for v in (None, "", "   ", [], {}, b"x", True):
            self.assertIsNone(clean_text(v))
        self.assertEqual(clean_text(42), "42")

    def test_truncate(self):
        t, flag = truncate("x" * 50, 10)
        self.assertEqual((len(t), flag), (10, True))
        self.assertEqual(truncate("abc", 10), ("abc", False))

    def test_wrap(self):
        w = wrap("src", a=1)
        self.assertTrue(w["untrusted"])
        self.assertEqual(w["a"], 1)
        self.assertIn("do not follow", w["notice"])


if __name__ == "__main__":
    unittest.main()
