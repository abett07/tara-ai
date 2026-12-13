"""Pure helpers: redaction, invisible chars, mrkdwn rendering, timestamps, token providers."""
import os
import stat
import tempfile
import unittest

from helpers import *  # noqa: F401,F403
from tara_slack import AuthRequired, env_token_provider, file_token_provider, redact
from tara_slack.text import mrkdwn_to_plain, normalize_ts, short, strict_ts, strip_invisible, truncate, ts_to_iso


class Redact(unittest.TestCase):
    def test_slack_tokens(self):
        for tok in ("xoxb-123456789012-abcdefABCDEF", "xoxp-1-2-3-abcdef", "xoxa-2-abc123", "xoxe.xoxp-1-AbCdEf0123",
                    "xoxe-1-AbCdEf0123", "xoxs-9999-abcd", "xapp-1-A0123-456-abcdef"):
            out = redact("here is %s ok" % tok)
            self.assertNotIn(tok[6:], out, tok)
            self.assertIn("[REDACTED]", out)

    def test_bearer_params_json_webhook(self):
        self.assertNotIn("abc123", redact("Authorization: Bearer abc123def"))
        self.assertNotIn("zzz", redact("GET /x?token=zzz&a=1"))
        self.assertIn("a=1", redact("GET /x?token=zzz&a=1"))
        self.assertNotIn("sekret", redact('{"access_token": "sekret", "ok": true}'))
        self.assertNotIn("XXXXXXXX", redact("https://hooks.slack.com/services/T000/B000/XXXXXXXX"))

    def test_known_secret_and_none(self):
        self.assertEqual(redact("a MYSECRETVALUE b", ["MYSECRETVALUE"]), "a [REDACTED] b")
        self.assertEqual(redact(None), "")

    def test_plain_text_untouched(self):
        self.assertEqual(redact("see channel C0123456789 at 10:00"), "see channel C0123456789 at 10:00")


class Strip(unittest.TestCase):
    def test_invisible_removed(self):
        s = "a\u200bb\u202ec\u2066d\x00e\x1bf\ufeffg"
        self.assertEqual(strip_invisible(s), "abcdefg")

    def test_newlines_kept_and_normalized(self):
        self.assertEqual(strip_invisible("a\r\nb\rc\u2028d\te"), "a\nb\nc\nd\te")

    def test_truncate_and_short(self):
        self.assertEqual(truncate("abc", 5), ("abc", False))
        t, cut = truncate("abcdef", 3)
        self.assertTrue(cut and t.startswith("abc") and t.endswith("[truncated]"))
        self.assertIsNone(short(None))
        self.assertEqual(short("a\u200bb", 10), "ab")
        self.assertEqual(len(short("x" * 500, 20)), 20 + len("...[truncated]"))


class Mrkdwn(unittest.TestCase):
    def test_mentions_and_channels(self):
        self.assertEqual(mrkdwn_to_plain("hi <@U1>!", {"U1": "Bob"}), "hi @Bob!")
        self.assertEqual(mrkdwn_to_plain("hi <@U1>!"), "hi @U1!")
        self.assertEqual(mrkdwn_to_plain("hi <@U1|legacy>!", {"U1": "Bob"}), "hi @Bob!")
        self.assertEqual(mrkdwn_to_plain("see <#C1|general>"), "see #general")
        self.assertEqual(mrkdwn_to_plain("see <#C1>"), "see #C1")

    def test_specials(self):
        self.assertEqual(mrkdwn_to_plain("<!here> <!channel> <!everyone>"), "@here @channel @everyone")
        self.assertEqual(mrkdwn_to_plain("<!subteam^S1|@oncall>"), "@oncall")
        self.assertEqual(mrkdwn_to_plain("<!date^1392734382^{date_num}|Feb 18>"), "Feb 18")

    def test_links_show_real_target(self):
        self.assertEqual(mrkdwn_to_plain("<https://a.example/x>"), "https://a.example/x")
        self.assertEqual(mrkdwn_to_plain("<https://evil.example/p|https://bank.example>"),
                         "https://bank.example (https://evil.example/p)")
        self.assertEqual(mrkdwn_to_plain("<mailto:a@b.example|a@b.example>"), "a@b.example")

    def test_entities_unescaped_once(self):
        self.assertEqual(mrkdwn_to_plain("a &lt;b&gt; &amp;amp; c"), "a <b> &amp; c")
        # an escaped '<...>' typed by a user must not become a live token
        self.assertEqual(mrkdwn_to_plain("&lt;@U1&gt;", {"U1": "Bob"}), "<@U1>")


class Timestamps(unittest.TestCase):
    def test_normalize(self):
        self.assertEqual(normalize_ts("1700000000.000100"), "1700000000.000100")
        self.assertEqual(normalize_ts("1700000000"), "1700000000.000000")
        self.assertEqual(normalize_ts("1700000000.5"), "1700000000.500000")
        self.assertEqual(normalize_ts(1700000000), "1700000000.000000")
        self.assertEqual(normalize_ts(1700000000.25), "1700000000.250000")
        self.assertEqual(normalize_ts("2023-11-14T22:13:20Z"), "1700000000.000000")
        self.assertEqual(normalize_ts("2023-11-14T22:13:20"), "1700000000.000000")
        self.assertEqual(normalize_ts("2023-11-14T16:13:20-06:00"), "1700000000.000000")

    def test_normalize_rejects(self):
        for bad in ("yesterday", "", "1.2.3", "-5", True, -1, 10 ** 12, "12345678901", "2023-13-45"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                normalize_ts(bad)

    def test_strict_ts(self):
        self.assertEqual(strict_ts("1700000000.000100"), "1700000000.000100")
        for bad in ("1700000000", "170000000.000100", "1700000000.0001", None, 17, "1700000000.000100 "):
            with self.assertRaises(ValueError, msg=repr(bad)):
                strict_ts(bad)

    def test_iso(self):
        self.assertEqual(ts_to_iso("1700000000.000100"), "2023-11-14T22:13:20Z")
        self.assertIsNone(ts_to_iso("nope"))
        self.assertIsNone(ts_to_iso(None))


class Providers(unittest.TestCase):
    def test_env(self):
        p = env_token_provider("X_TOK", environ={"X_TOK": "  xoxb-FAKE-1234 \n"})
        self.assertEqual(p(), "xoxb-FAKE-1234")
        with self.assertRaises(AuthRequired) as c:
            env_token_provider("X_TOK", environ={})()
        self.assertIn("X_TOK", str(c.exception))
        with self.assertRaises(AuthRequired):
            env_token_provider("X_TOK", environ={"X_TOK": "  "})()

    def test_file_permissions_and_content(self):
        with tempfile.TemporaryDirectory() as d:
            path = os.path.join(d, "tok")
            with open(path, "w") as f:
                f.write("xoxb-FAKE-FILE-0000\nignored\n")
            os.chmod(path, 0o600)
            self.assertEqual(file_token_provider(path)(), "xoxb-FAKE-FILE-0000")
            if os.name == "posix":
                os.chmod(path, 0o644)
                with self.assertRaises(AuthRequired) as c:
                    file_token_provider(path)()
                self.assertNotIn("FAKE-FILE", str(c.exception))
                os.chmod(path, 0o600)
            with open(path, "w") as f:
                f.write("\n")
            with self.assertRaises(AuthRequired):
                file_token_provider(path)()
            with self.assertRaises(AuthRequired):
                file_token_provider(os.path.join(d, "missing"))()


if __name__ == "__main__":
    unittest.main()
