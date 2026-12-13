"""Sending through Messages.app with NO string interpolation into AppleScript.

The script text is a fixed constant. The recipient and the message travel as separate osascript argv items (after a
two-character 'H:' / 'T:' tag so an argument can never look like an option) and are read inside AppleScript via
'item N of argv'. User text is therefore data, never code: there is nothing to escape and nothing to inject into.
escape_applescript_string() exists only to render a human-readable audit copy of the call for the approval screen;
it is never used to build the executed script.

ASSUMPTION / UNVERIFIED: the AppleScript below is from memory of the Messages scripting dictionary and was NEVER run
(no Mac, and tests never execute osascript). It may break with macOS updates. No SMS fallback is attempted: the
send uses the iMessage service only."""
import re
import subprocess
import sys

from .errors import PayloadError, ScriptError, Unsupported
from .sanitize import strip_invisible

SEND_SCRIPT_LINES = (
    "on run argv",
    "set theHandle to text 3 thru -1 of (item 1 of argv)",
    "set theText to text 3 thru -1 of (item 2 of argv)",
    'tell application "Messages"',
    "set theService to 1st service whose service type = iMessage",
    "set theBuddy to buddy theHandle of theService",
    "send theText to theBuddy",
    "end tell",
    "end run",
)
_CTRL = re.compile("[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f]")


def validate_text(text, max_chars):
    """Normalise and validate outgoing text; returns the exact string that will be sent."""
    if not isinstance(text, str):
        raise PayloadError("text must be a string")
    if _CTRL.search(text):
        raise PayloadError("text contains control characters")
    t = strip_invisible(text.replace("\r\n", "\n").replace("\r", "\n")).strip()
    if not t:
        raise PayloadError("text is empty")
    if len(t) > max_chars:
        raise PayloadError("text longer than %d characters" % max_chars)
    return t


def build_send_argv(handle, text, osascript="/usr/bin/osascript"):
    """argv list for subprocess (never a shell string). handle must already be normalised."""
    if not isinstance(handle, str) or not handle or len(handle) > 320 or _CTRL.search(handle) or "\n" in handle:
        raise PayloadError("invalid handle")
    if not isinstance(text, str) or not text or "\u0000" in text:
        raise PayloadError("invalid text")
    argv = [osascript]
    for line in SEND_SCRIPT_LINES:
        argv += ["-e", line]
    return argv + ["H:" + handle, "T:" + text]


def escape_applescript_string(s):
    """Quote s as an AppleScript string literal (audit rendering only). Rejects control characters."""
    if not isinstance(s, str) or _CTRL.search(s):
        raise PayloadError("cannot quote control characters")
    s = s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\r", "\\r").replace("\t", "\\t")
    return '"' + s + '"'


def render_audit(handle, text):
    """Human-readable description of exactly what the relay will do (shown to the approver)."""
    return ('Messages.app, iMessage service only: send %s to %s (no SMS fallback)'
            % (escape_applescript_string(text), escape_applescript_string(handle)))


class OsascriptRunner:
    """Real runner: subprocess without a shell, no stdin, minimal environment, hard timeout. macOS only.
    Tests inject a fake runner instead; nothing in the test-suite executes osascript."""

    def __init__(self, timeout=20):
        self.timeout = timeout

    def __call__(self, argv):
        if sys.platform != "darwin":
            raise Unsupported("osascript exists only on macOS")
        try:
            p = subprocess.run(argv, shell=False, stdin=subprocess.DEVNULL, capture_output=True, timeout=self.timeout,
                               env={"PATH": "/usr/bin:/bin", "LANG": "en_US.UTF-8"}, check=False)
        except subprocess.TimeoutExpired:
            e = ScriptError("osascript timed out; the message MAY have been sent")
            e.uncertain = True
            raise e from None
        except OSError as e:
            raise ScriptError("could not start osascript (%s)" % type(e).__name__) from None
        return p.returncode, p.stdout[:2000].decode("utf-8", "replace"), p.stderr[:2000].decode("utf-8", "replace")
