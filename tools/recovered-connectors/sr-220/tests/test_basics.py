"""Allow-list, redaction, sanitising, validation, config and auth providers."""
import os
import stat
import unittest

from tests.helpers import TOKEN, tmpdir
from tara_box import (BoxConfig, DisallowedRequest, EnvTokenProvider, FileTokenProvider, build_multipart,
                      check_download_url, check_request, redact)
from tara_box.sanitize import clean_text, safe_local_name, wrap
from tara_box.validate import (check_id, check_iso8601, check_limit, check_name, check_stream_position)

A = "https://api.box.com"


class AllowList(unittest.TestCase):
    def test_reads_allowed(self):
        for p in ("/2.0/folders/0", "/2.0/folders/0/items", "/2.0/files/12", "/2.0/files/12/comments",
                  "/2.0/files/12/content", "/2.0/search", "/2.0/events"):
            check_request("GET", A + p + "?limit=5")

    def test_writes_need_flag(self):
        for m, p in (("POST", "/2.0/folders"), ("PUT", "/2.0/files/1"), ("DELETE", "/2.0/files/1"),
                     ("DELETE", "/2.0/folders/1"), ("POST", "/2.0/files/1/copy"), ("POST", "/2.0/folders/1/copy")):
            with self.assertRaises(DisallowedRequest):
                check_request(m, A + p)
            check_request(m, A + p, allow_write=True)
        for p in ("/api/2.0/files/content", "/api/2.0/files/9/content"):
            with self.assertRaises(DisallowedRequest):
                check_request("POST", "https://upload.box.com" + p)
            check_request("POST", "https://upload.box.com" + p, allow_write=True)

    def test_dangerous_endpoints_never_allowed(self):
        bad = [("DELETE", "/2.0/files/1/trash"), ("DELETE", "/2.0/folders/1/trash"), ("POST", "/2.0/collaborations"),
               ("GET", "/2.0/users"), ("GET", "/2.0/users/me"), ("POST", "/2.0/files/1/restore"), ("DELETE", "/2.0/trash"),
               ("PUT", "/2.0/files/abc"), ("GET", "/2.0/files/1/../2"), ("POST", "/2.0/webhooks"),
               ("GET", "/2.0/folders/1/collaborations"), ("PATCH", "/2.0/files/1"), ("POST", "/2.0/files/1/content")]
        for m, p in bad:
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                check_request(m, A + p, allow_write=True)

    def test_url_shape(self):
        for u in ("http://api.box.com/2.0/search", "https://evil.example/2.0/search", "https://api.box.com:8443/2.0/search",
                  "https://user:pw@api.box.com/2.0/search", "https://api.box.com/2.0/search#x",
                  "https://api.box.com.evil.example/2.0/search", "https://upload.box.com/2.0/search"):
            with self.assertRaises(DisallowedRequest, msg=u):
                check_request("GET", u)

    def test_query_keys(self):
        with self.assertRaises(DisallowedRequest):
            check_request("DELETE", A + "/2.0/folders/1?recursive=true", allow_write=True)
        with self.assertRaises(DisallowedRequest):
            check_request("DELETE", A + "/2.0/files/1?fields=id", allow_write=True)
        with self.assertRaises(DisallowedRequest):
            check_request("PUT", A + "/2.0/files/1?notify=true", allow_write=True)
        with self.assertRaises(DisallowedRequest):
            check_request("GET", A + "/2.0/search?trash_content=only")
        check_request("PUT", A + "/2.0/files/1?fields=id,etag", allow_write=True)

    def test_download_redirect_hosts(self):
        check_download_url("https://dl.boxcloud.com/d/1/abc")
        check_download_url("https://public.boxcloud.com/x")
        for u in ("http://dl.boxcloud.com/x", "https://boxcloud.com.evil.example/x", "https://evil.example/x",
                  "https://u:p@dl.boxcloud.com/x", "https://dl.boxcloud.com:99/x", "", None, "https://xboxcloud.com/x"):
            with self.assertRaises(DisallowedRequest, msg=u):
                check_download_url(u)


class Redaction(unittest.TestCase):
    def test_patterns(self):
        s = redact("Authorization: Bearer abc.DEF-123 access_token=zzz1234 {\"refresh_token\": \"r-1\"} "
                   "see https://app.box.com/s/abcdef123 and https://dl.boxcloud.com/d/1/AAA?x=1 pw=1 client_secret=hunter22")
        for leak in ("abc.DEF-123", "zzz1234", "r-1", "abcdef123", "AAA", "hunter22"):
            self.assertNotIn(leak, s)

    def test_known_secret_and_none(self):
        self.assertNotIn(TOKEN, redact("oops " + TOKEN, [TOKEN]))
        self.assertEqual(redact(None), "")

    def test_providers_repr_hides_tokens(self):
        p = EnvTokenProvider(environ={"TARA_BOX_ACCESS_TOKEN": TOKEN})
        self.assertNotIn(TOKEN, repr(p))
        self.assertEqual(p(), TOKEN)


class Sanitize(unittest.TestCase):
    def test_clean_text(self):
        self.assertEqual(clean_text("a\u202eb\x00c\n\n d "), "abc d")
        self.assertEqual(len(clean_text("x" * 500, 50)), 50 + len("...[truncated]"))
        self.assertIsNone(clean_text(None))
        self.assertIsNone(clean_text({"a": 1}))
        self.assertIsNone(clean_text("   "))

    def test_wrap_marks_untrusted(self):
        w = wrap(x=1)
        self.assertTrue(w["untrusted"] and w["source"] == "box" and "untrusted" in w["notice"])

    def test_safe_local_name(self):
        for raw in ("../../etc/passwd", "/abs/path", "..", ".hidden", "a/b\\c", "", None, "x\x00y"):
            n = safe_local_name(raw)
            self.assertNotIn("/", n)
            self.assertNotIn("\\", n)
            self.assertFalse(n.startswith("."))
            self.assertTrue(n)
        self.assertEqual(safe_local_name("report 1.txt"), "report 1.txt")


class Validation(unittest.TestCase):
    def test_ids(self):
        self.assertEqual(check_id("123"), "123")
        for bad in ("", "abc", "1/2", "12 ", "-1", 5, None, "1" * 21, "1\n"):
            with self.assertRaises(ValueError):
                check_id(bad)

    def test_names(self):
        check_name("ok name.txt")
        for bad in ("", ".", "..", "a/b", "a\\b", " lead", "trail ", "a\nb", "x\u202ey", "n" * 256, None, 5):
            with self.assertRaises(ValueError, msg=repr(bad)):
                check_name(bad)

    def test_limits_positions_dates(self):
        self.assertEqual(check_limit(None, 5, 10), 5)
        self.assertEqual(check_limit(999, 5, 10), 10)
        self.assertEqual(check_limit(0, 5, 10), 1)
        with self.assertRaises(ValueError):
            check_limit("3", 5, 10)
        with self.assertRaises(ValueError):
            check_limit(True, 5, 10)
        self.assertEqual(check_stream_position(None), "now")
        self.assertEqual(check_stream_position(0), "0")
        with self.assertRaises(ValueError):
            check_stream_position("1; drop")
        check_iso8601("2030-01-31T12:00:00Z")
        with self.assertRaises(ValueError):
            check_iso8601("tomorrow")


class Config(unittest.TestCase):
    def test_defaults_off(self):
        c = BoxConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.allowed_folder_ids, ())
        self.assertFalse(c.allow_company_links)
        self.assertIsNone(c.upload_dir)

    def test_literal_switches_and_ids(self):
        for kw in ({"enabled": 1}, {"writes_enabled": "yes"}, {"allow_company_links": None},
                   {"allowed_folder_ids": ("abc",)}, {"allowed_folder_ids": (5,)}):
            with self.assertRaises(ValueError, msg=kw):
                BoxConfig(**kw)

    def test_caps_are_clamped(self):
        c = BoxConfig(max_download_bytes=10 ** 12, max_upload_bytes=10 ** 12, approval_ttl=99999)
        self.assertEqual(c.max_download_bytes, 50 * 1024 * 1024)
        self.assertEqual(c.max_upload_bytes, 50 * 1024 * 1024)
        self.assertEqual(c.approval_ttl, 600)

    def test_summary_has_no_paths_or_secrets(self):
        s = BoxConfig(enabled=True, upload_dir=tmpdir()).summary()
        self.assertTrue(s["uploads_possible"])
        self.assertNotIn("tara_box_test", str(s))


class Providers(unittest.TestCase):
    def test_env_missing(self):
        with self.assertRaises(RuntimeError):
            EnvTokenProvider(environ={})()

    def test_file_provider_mode_600(self):
        d = tmpdir()
        p = os.path.join(d, "tok")
        with open(p, "w") as fh:
            fh.write(TOKEN + "\n")
        os.chmod(p, 0o644)
        with self.assertRaises(RuntimeError):
            FileTokenProvider(p)()
        os.chmod(p, 0o600)
        self.assertEqual(FileTokenProvider(p)(), TOKEN)
        link = os.path.join(d, "lnk")
        os.symlink(p, link)
        with self.assertRaises(RuntimeError):
            FileTokenProvider(link)()
        self.assertTrue(stat.S_IMODE(os.stat(p).st_mode) == 0o600)

    def test_multipart(self):
        ctype, body = build_multipart({"name": "a.txt", "parent": {"id": "10"}}, b"DATA", boundary="BND")
        self.assertEqual(ctype, "multipart/form-data; boundary=BND")
        self.assertTrue(body.startswith(b"--BND\r\n"))
        self.assertLess(body.index(b'name="attributes"'), body.index(b'name="file"'))
        self.assertTrue(body.endswith(b"DATA\r\n--BND--\r\n"))
        _, b2 = build_multipart({"name": "x"}, b"has BND inside", boundary="BND")
        self.assertNotIn(b"--BND\r\n", b2.split(b"has BND inside")[1])


if __name__ == "__main__":
    unittest.main()
