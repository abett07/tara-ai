import subprocess
import sys
import unittest
from unittest import mock

from tara_imessage import (OsascriptRunner, PayloadError, ScriptError, SEND_SCRIPT_LINES, Unsupported, apple_time_to_unix,
                           build_send_argv, decode_attributed_body, escape_applescript_string, message_text,
                           render_audit, validate_text)
from tara_imessage import applescript

from .helpers import NOW, attr_blob, ns

INJECTIONS = ['hi" & (do shell script "touch /tmp/pwned") & "', '"\n end tell\ndo shell script "id"\ntell application "Finder"',
              "back\\slash \\\" ' ; | $(id) \x60 rm -rf ~", "-e 'do shell script \"id\"'", "--help", "tell application \"Terminal\" to quit",
              "\u202eevil", "line1\nline2\ttab"]


class DateTests(unittest.TestCase):
    def test_nanoseconds_and_seconds(self):
        self.assertEqual(apple_time_to_unix(ns(NOW)), NOW)
        self.assertEqual(apple_time_to_unix(NOW - 978307200), NOW)

    def test_empty_values(self):
        for v in (None, 0, "x", True, [], 0.0):
            self.assertIsNone(apple_time_to_unix(v), repr(v))


class AttributedBodyTests(unittest.TestCase):
    def test_short(self):
        self.assertEqual(decode_attributed_body(attr_blob("hello world")), "hello world")

    def test_unicode(self):
        self.assertEqual(decode_attributed_body(attr_blob("caf\u00e9 \u2615 \u65e5\u672c")), "caf\u00e9 \u2615 \u65e5\u672c")

    def test_medium_and_long_lengths(self):
        t = "x" * 300
        self.assertEqual(decode_attributed_body(attr_blob(t)), t)
        t = "y" * 70000
        self.assertEqual(decode_attributed_body(attr_blob(t), max_bytes=10 ** 6), t)

    def test_object_replacement_char_removed(self):
        self.assertEqual(decode_attributed_body(attr_blob("\ufffcphoto caption")), "photo caption")
        self.assertIsNone(decode_attributed_body(attr_blob("\ufffc")))

    def test_garbage_never_raises(self):
        good = attr_blob("hello world")
        cases = [None, b"", "str", 5, b"no marker here", good[:60], good[: good.index(b"NSString") + 14],
                 good.replace(b"\x01+", b"\x01-"), good.replace(b"hello world", b"\xff\xfe\xfd\xfc\xfb\xfa\xf9\xf8\xf7\xf6\xf5"),
                 b"NSString\x01+\x80", b"NSString\x01+\x81\x05", b"NSString\x01+\x82\xff\xff\xff\x7f", b"NSString\x01+\x00",
                 bytes(range(256)) * 4]
        for c in cases:
            self.assertIsNone(decode_attributed_body(c), repr(c)[:40])

    def test_size_cap(self):
        self.assertIsNone(decode_attributed_body(attr_blob("z" * 5000), max_bytes=1000))

    def test_message_text_prefers_text(self):
        self.assertEqual(message_text("plain", attr_blob("other")), ("plain", "text"))
        self.assertEqual(message_text(None, attr_blob("only blob")), ("only blob", "attributedBody"))
        self.assertEqual(message_text("  ", attr_blob("blob")), ("blob", "attributedBody"))
        self.assertEqual(message_text(None, None), ("", "none"))
        self.assertEqual(message_text("", b"junk"), ("", "none"))


class SendScriptTests(unittest.TestCase):
    def test_script_is_constant_and_tiny(self):
        argv = build_send_argv("+15551230001", "hello")
        self.assertEqual(argv[0], "/usr/bin/osascript")
        scripts = [argv[i + 1] for i, a in enumerate(argv) if a == "-e"]
        self.assertEqual(tuple(scripts), SEND_SCRIPT_LINES)
        self.assertEqual(argv[-2:], ["H:+15551230001", "T:hello"])
        self.assertNotIn("do shell script", "\n".join(SEND_SCRIPT_LINES))

    def test_injection_payloads_stay_in_argv_tail(self):
        for text in INJECTIONS:
            argv = build_send_argv("+15551230001", text)
            n_e = argv.count("-e")
            self.assertEqual(n_e, len(SEND_SCRIPT_LINES))
            self.assertEqual(len(argv), 1 + 2 * n_e + 2)
            self.assertEqual(argv[-1], "T:" + text)
            for part in argv[: 1 + 2 * n_e]:
                self.assertNotIn(text, part)
            self.assertTrue(argv[-1].startswith("T:"))     # an argument can never look like an option

    def test_leading_dash_text_is_tagged(self):
        self.assertEqual(build_send_argv("+15551230001", "-e foo")[-1], "T:-e foo")

    def test_rejects_bad_inputs(self):
        for h, t in (("", "x"), (None, "x"), ("+1\n555", "x"), ("a" * 400, "x"), ("+15551230001", ""),
                     ("+15551230001", None), ("+15551230001", "a\u0000b"), ("+15551230001\u0000", "x")):
            with self.assertRaises(PayloadError, msg=repr((h, t))):
                build_send_argv(h, t)

    def test_script_reads_args_by_position(self):
        joined = "\n".join(SEND_SCRIPT_LINES)
        self.assertIn("item 1 of argv", joined)
        self.assertIn("item 2 of argv", joined)
        self.assertIn("service type = iMessage", joined)


class ValidateTextTests(unittest.TestCase):
    def test_ok_and_normalised(self):
        self.assertEqual(validate_text("  hi\r\nthere \u200b ", 100), "hi\nthere")
        self.assertEqual(validate_text("tab\there", 100), "tab\there")

    def test_rejects(self):
        for bad in ("", "   ", "\u200b\u200b", "a\u0000b", "x\u001by", 5, None, "x" * 101):
            with self.assertRaises(PayloadError, msg=repr(bad)):
                validate_text(bad, 100)


class EscapeTests(unittest.TestCase):
    def test_escape(self):
        self.assertEqual(escape_applescript_string('a"b\\c\nd'), '"a\\"b\\\\c\\nd"')
        self.assertEqual(escape_applescript_string("x\ty\rz"), '"x\\ty\\rz"')

    def test_escape_roundtrip_never_breaks_out(self):
        for t in INJECTIONS:
            try:
                lit = escape_applescript_string(t)
            except PayloadError:
                continue
            body = lit[1:-1]
            i = 0
            while i < len(body):        # every quote inside is preceded by an escaping backslash
                if body[i] == "\\":
                    i += 2
                    continue
                self.assertNotEqual(body[i], '"')
                self.assertNotEqual(body[i], "\n")
                i += 1

    def test_escape_rejects_controls(self):
        for bad in ("a\u0000", "\u001b[0m", 5):
            with self.assertRaises(PayloadError):
                escape_applescript_string(bad)

    def test_render_audit_shows_exact_values(self):
        a = render_audit("+15551230001", 'say "hi"')
        self.assertIn('"say \\"hi\\""', a)
        self.assertIn('"+15551230001"', a)
        self.assertIn("no SMS fallback", a)


class RunnerTests(unittest.TestCase):
    """subprocess is mocked: osascript is NEVER executed by the test-suite."""

    def test_non_mac_refused_without_spawning(self):
        with mock.patch.object(applescript.subprocess, "run") as run, mock.patch.object(applescript.sys, "platform", "linux"):
            with self.assertRaises(Unsupported):
                OsascriptRunner()(["/usr/bin/osascript"])
            run.assert_not_called()

    def test_runs_without_shell(self):
        cp = subprocess.CompletedProcess(["x"], 0, b"ok", b"")
        with mock.patch.object(applescript.subprocess, "run", return_value=cp) as run, \
                mock.patch.object(applescript.sys, "platform", "darwin"):
            self.assertEqual(OsascriptRunner(7)(["/usr/bin/osascript", "T:x"]), (0, "ok", ""))
        kw = run.call_args.kwargs
        self.assertIs(kw["shell"], False)
        self.assertEqual(kw["timeout"], 7)
        self.assertEqual(kw["stdin"], subprocess.DEVNULL)
        self.assertEqual(kw["env"]["PATH"], "/usr/bin:/bin")
        self.assertIsInstance(run.call_args.args[0], list)

    def test_timeout_is_uncertain(self):
        with mock.patch.object(applescript.subprocess, "run", side_effect=subprocess.TimeoutExpired("x", 1)), \
                mock.patch.object(applescript.sys, "platform", "darwin"):
            with self.assertRaises(ScriptError) as cm:
                OsascriptRunner()(["x"])
        self.assertTrue(cm.exception.uncertain)

    def test_start_failure(self):
        with mock.patch.object(applescript.subprocess, "run", side_effect=FileNotFoundError("/secret/path")), \
                mock.patch.object(applescript.sys, "platform", "darwin"):
            with self.assertRaises(ScriptError) as cm:
                OsascriptRunner()(["x"])
        self.assertNotIn("/secret", str(cm.exception))
        self.assertFalse(cm.exception.uncertain)
