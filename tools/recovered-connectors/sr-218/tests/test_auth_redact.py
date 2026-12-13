import os
import stat
import tempfile
import unittest

from tara_sheets import (EnvTokenProvider, FileTokenProvider, SHEETS_READONLY_SCOPE, SHEETS_SCOPE, AuthRequired,
                         redact)
from tests.helpers import RTOK


class TestRedact(unittest.TestCase):
    def test_bearer(self):
        self.assertNotIn("abc123", redact("Authorization: Bearer abc123.def"))

    def test_google_token(self):
        self.assertNotIn("ya29", redact("token ya29.A0ARrdaM-fake"))

    def test_api_key(self):
        self.assertNotIn("AIzaSyFAKEFAKEFAKEFAKEFAKEFAKE1234", redact("key AIzaSyFAKEFAKEFAKEFAKEFAKEFAKE1234 x"))

    def test_query_style(self):
        out = redact("https://x/?access_token=SECRETVALUE&a=1")
        self.assertNotIn("SECRETVALUE", out)
        self.assertIn("a=1", out)

    def test_json_style(self):
        self.assertNotIn("SECRETVALUE", redact('{"refresh_token": "SECRETVALUE"}'))

    def test_known_secrets(self):
        self.assertNotIn("my-fake-secret", redact("oops my-fake-secret here", ["my-fake-secret"]))

    def test_short_secrets_ignored(self):
        self.assertEqual(redact("abc", ["a"]), "abc")

    def test_approval_tokens(self):
        self.assertNotIn("appr_abcdefghijkl", redact("got appr_abcdefghijkl"))

    def test_none(self):
        self.assertEqual(redact(None), "")


class TestProviders(unittest.TestCase):
    def test_scopes_are_least_privilege_pair(self):
        self.assertTrue(SHEETS_READONLY_SCOPE.endswith("spreadsheets.readonly"))
        self.assertTrue(SHEETS_SCOPE.endswith("/spreadsheets"))

    def test_env(self):
        self.assertEqual(EnvTokenProvider("X", {"X": " " + RTOK + "\n"})(), RTOK)

    def test_env_missing(self):
        with self.assertRaises(AuthRequired):
            EnvTokenProvider("X", {})()
        with self.assertRaises(AuthRequired):
            EnvTokenProvider("X", {"X": "  "})()
        with self.assertRaises(ValueError):
            EnvTokenProvider("")

    def _file(self, mode=0o600, content=RTOK + "\n"):
        d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(d, ignore_errors=True))
        p = os.path.join(d, "tok")
        with open(p, "w") as f:
            f.write(content)
        os.chmod(p, mode)
        return p

    def test_file_ok(self):
        self.assertEqual(FileTokenProvider(self._file())(refresh=True), RTOK)

    def test_file_rotation_is_picked_up(self):
        p = self._file()
        prov = FileTokenProvider(p)
        self.assertEqual(prov(), RTOK)
        with open(p, "w") as f:
            f.write("ya29.FAKE-NEW")
        self.assertEqual(prov(), "ya29.FAKE-NEW")

    def test_file_open_permissions_refused(self):
        for mode in (0o644, 0o640, 0o604, 0o660):
            with self.assertRaises(AuthRequired):
                FileTokenProvider(self._file(mode))()

    def test_file_symlink_refused(self):
        p = self._file()
        link = p + ".lnk"
        os.symlink(p, link)
        with self.assertRaises(AuthRequired):
            FileTokenProvider(link)()

    def test_file_missing_empty_directory(self):
        with self.assertRaises(AuthRequired):
            FileTokenProvider("/nonexistent/path/tok")()
        with self.assertRaises(AuthRequired):
            FileTokenProvider(self._file(content=" \n"))()
        with self.assertRaises(AuthRequired):
            FileTokenProvider(os.path.dirname(self._file()))()

    def test_errors_do_not_leak_token(self):
        p = self._file(0o644)
        try:
            FileTokenProvider(p)()
        except AuthRequired as e:
            self.assertNotIn(RTOK, str(e))
            self.assertNotIn(p, str(e))


if __name__ == "__main__":
    unittest.main()
