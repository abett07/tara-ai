import json
import unittest

from tara_canva import (AccessDenied, AuthRequired, BadRequest, CanvaConfig, CanvaHTTP, DisallowedRequest,
                        ExportError, NotFound, RateLimited, ServerError, TransportError, classify, valid_id)
from tests.helpers import EXP_URL, FAKE_TOKEN, FakeTransport, err, ok


def mk(script, **cfg):
    kw = dict(enabled=True, token_provider=lambda: FAKE_TOKEN, base_delay=0.0)
    kw.update(cfg)
    c = CanvaConfig(**kw)
    tr, sleeps = FakeTransport(script), []
    return CanvaHTTP(c, transport=tr, sleep=sleeps.append, rand=lambda: 0.0), tr, sleeps


class TestClassify(unittest.TestCase):
    def test_kinds(self):
        self.assertEqual(classify("GET", "/v1/designs"), "read")
        self.assertEqual(classify("GET", "/v1/folders/abc/items"), "read")
        self.assertEqual(classify("POST", "/v1/exports"), "job")
        for p in ("/v1/designs", "/v1/autofills", "/v1/asset-uploads", "/v1/folders", "/v1/folders/move"):
            self.assertEqual(classify("POST", p), "write")

    def test_everything_else_refused(self):
        for m, p in (("DELETE", "/v1/designs/abc"), ("PATCH", "/v1/designs/abc"), ("PUT", "/v1/folders/abc"),
                     ("GET", "/v1/users/me"), ("GET", "/v1/designs/a/b"), ("GET", "/v1/designs/../x"),
                     ("POST", "/v1/designs/abc"), ("GET", "/v2/designs"), ("GET", "/v1/designs/" + "a" * 51),
                     ("GET", "/v1/oauth/token"), ("POST", "/v1/exports/abc")):
            with self.assertRaises(DisallowedRequest, msg=m + p):
                classify(m, p)

    def test_valid_id(self):
        self.assertEqual(valid_id("abc_DEF-123"), "abc_DEF-123")
        for bad in ("", "a/b", "a b", "a" * 51, None, 5, "a.b"):
            with self.assertRaises(ValueError):
                valid_id(bad)


class TestRequest(unittest.TestCase):
    def test_headers_and_url(self):
        h, tr, _ = mk([ok({"items": []})])
        self.assertEqual(h.request("GET", "/v1/designs", params={"limit": 5}), {"items": []})
        c = tr.calls[0]
        self.assertEqual(c["url"], "https://api.canva.com/rest/v1/designs?limit=5")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)
        self.assertNotIn("Content-Type", c["headers"])

    def test_json_body_content_type(self):
        h, tr, _ = mk([ok({})])
        h.request("POST", "/v1/folders", body={"name": "x"}, kind="write")
        self.assertEqual(tr.calls[0]["headers"]["Content-Type"], "application/json")
        self.assertEqual(tr.calls[0]["body"], {"name": "x"})

    def test_raw_body_and_extra_headers_cannot_override_auth(self):
        h, tr, _ = mk([ok({})])
        h.request("POST", "/v1/asset-uploads", raw_body=b"abc", kind="write",
                  extra_headers={"Asset-Upload-Metadata": "m", "Authorization": "Bearer EVIL", "Host": "evil"})
        c = tr.calls[0]
        self.assertEqual(c["raw"], b"abc")
        self.assertEqual(c["headers"]["Content-Type"], "application/octet-stream")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)
        self.assertNotIn("Host", c["headers"])
        self.assertEqual(c["headers"]["Asset-Upload-Metadata"], "m")

    def test_kind_must_match_endpoint(self):
        h, tr, _ = mk([])
        with self.assertRaises(DisallowedRequest):
            h.request("POST", "/v1/folders", body={}, kind="read")
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/v1/designs", kind="write")
        self.assertEqual(tr.calls, [])

    def test_query_in_path_refused(self):
        h, tr, _ = mk([])
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/v1/designs?x=1")
        self.assertEqual(tr.calls, [])

    def test_429_retry_after_honoured_even_for_writes(self):
        h, tr, sleeps = mk([err(429, headers={"Retry-After": "7"}), ok({"folder": {}})])
        h.request("POST", "/v1/folders", body={"name": "x"}, kind="write")
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sleeps, [7.0])

    def test_retry_after_capped_at_60(self):
        h, _, sleeps = mk([err(429, headers={"Retry-After": "9999"}), ok({})])
        h.request("GET", "/v1/designs")
        self.assertEqual(sleeps, [60.0])

    def test_429_exhausted(self):
        h, tr, _ = mk([err(429)] * 3, max_retries=2)
        with self.assertRaises(RateLimited):
            h.request("GET", "/v1/designs")
        self.assertEqual(len(tr.calls), 3)

    def test_5xx_retried_for_reads_only(self):
        h, tr, _ = mk([err(503), ok({})])
        h.request("GET", "/v1/designs")
        self.assertEqual(len(tr.calls), 2)
        h, tr, _ = mk([err(503)])
        with self.assertRaises(ServerError) as cm:
            h.request("POST", "/v1/folders", body={"name": "x"}, kind="write")
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_export_job_post_not_retried_on_5xx(self):
        h, tr, _ = mk([err(500)])
        with self.assertRaises(ServerError) as cm:
            h.request("POST", "/v1/exports", body={}, kind="job")
        self.assertFalse(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_transport_error_read_retries_write_does_not(self):
        h, tr, _ = mk([TransportError("a"), ok({})])
        h.request("GET", "/v1/designs")
        self.assertEqual(len(tr.calls), 2)
        h, tr, _ = mk([TransportError("a")])
        with self.assertRaises(TransportError) as cm:
            h.request("POST", "/v1/folders/move", body={}, kind="write")
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_read_transport_error_exhausts(self):
        h, tr, _ = mk([TransportError("a")] * 2, max_retries=1)
        with self.assertRaises(TransportError):
            h.request("GET", "/v1/designs")
        self.assertEqual(len(tr.calls), 2)

    def test_status_mapping(self):
        for status, exc in ((401, AuthRequired), (403, AccessDenied), (404, NotFound), (400, BadRequest),
                            (409, BadRequest), (422, BadRequest)):
            h, _, _ = mk([err(status)])
            with self.assertRaises(exc):
                h.request("GET", "/v1/designs")

    def test_403_on_brand_templates_adds_plan_hint(self):
        h, _, _ = mk([err(403, message="no")])
        with self.assertRaises(AccessDenied) as cm:
            h.request("GET", "/v1/brand-templates")
        self.assertIn("paid Canva plan", str(cm.exception))
        h, _, _ = mk([err(403, message="no")])
        with self.assertRaises(AccessDenied) as cm:
            h.request("GET", "/v1/designs")
        self.assertNotIn("paid", str(cm.exception))

    def test_error_text_redacts_token_and_email(self):
        h, _, _ = mk([err(400, message="bad %s for a@b.com Bearer abc.def" % FAKE_TOKEN)])
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", "/v1/designs")
        s = str(cm.exception)
        self.assertNotIn(FAKE_TOKEN, s)
        self.assertNotIn("a@b.com", s)
        self.assertNotIn("abc.def", s)

    def test_unparseable_error_body(self):
        h, _, _ = mk([(400, {}, b"<html>")])
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", "/v1/designs")
        self.assertIn("request failed", str(cm.exception))

    def test_token_provider_failures(self):
        for prov in (None, lambda: "", lambda: "  ", lambda: 5):
            h, tr, _ = mk([], token_provider=prov)
            with self.assertRaises(AuthRequired):
                h.request("GET", "/v1/designs")
            self.assertEqual(tr.calls, [])

    def test_token_provider_exception_message_not_leaked(self):
        def boom():
            raise RuntimeError("secret-" + FAKE_TOKEN)
        h, _, _ = mk([], token_provider=boom)
        with self.assertRaises(AuthRequired) as cm:
            h.request("GET", "/v1/designs")
        self.assertNotIn(FAKE_TOKEN, str(cm.exception))
        self.assertIn("RuntimeError", str(cm.exception))

    def test_bad_json_and_non_dict(self):
        for body in (b"nope", b"[1]"):
            h, _, _ = mk([(200, {}, body)])
            with self.assertRaises(ServerError):
                h.request("GET", "/v1/designs")

    def test_unreadable_2xx_on_write_is_uncertain(self):
        h, _, _ = mk([(200, {}, b"nope")])
        with self.assertRaises(ServerError) as cm:
            h.request("POST", "/v1/folders", body={}, kind="write")
        self.assertTrue(cm.exception.uncertain)
        h, _, _ = mk([(200, {}, b"nope")])
        with self.assertRaises(ServerError) as cm:
            h.request("GET", "/v1/designs")
        self.assertFalse(cm.exception.uncertain)

    def test_response_too_large(self):
        h, _, _ = mk([(200, {}, json.dumps({"a": "x" * 5000}).encode())], max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            h.request("GET", "/v1/designs")

    def test_max_bytes_passed_to_transport(self):
        h, tr, _ = mk([ok({})], max_response_bytes=4096)
        h.request("GET", "/v1/designs")
        self.assertEqual(tr.calls[0]["max_bytes"], 4096)


class TestDownload(unittest.TestCase):
    def test_ok_sends_no_credentials(self):
        h, tr, _ = mk([(200, {}, b"%PDF-data")])
        self.assertEqual(h.download(EXP_URL, 1000), b"%PDF-data")
        self.assertNotIn("Authorization", tr.calls[0]["headers"])
        self.assertEqual(tr.calls[0]["max_bytes"], 1000)

    def test_url_checks(self):
        h, tr, _ = mk([])
        for bad in ("http://export-download.canva.com/x", "https://evil.example/x", "https://canva.com/x",
                    "https://notcanva.com/x", "https://u:p@a.canva.com/x", "https://a.canva.com:8443/x",
                    "https://a.canva.com:99999999/x", "ftp://a.canva.com/x", "", None, 5, "https://a.canva.com.evil.io/x"):
            with self.assertRaises(ExportError, msg=str(bad)):
                h.download(bad, 100)
        self.assertEqual(tr.calls, [])

    def test_custom_suffix(self):
        h, _, _ = mk([(200, {}, b"x")], download_host_suffixes=(".files.example",))
        self.assertEqual(h.download("https://a.files.example/x", 10), b"x")

    def test_size_cap(self):
        h, _, _ = mk([(200, {}, b"x" * 11)])
        with self.assertRaises(ExportError):
            h.download(EXP_URL, 10)

    def test_retries_5xx(self):
        h, tr, _ = mk([err(502), (200, {}, b"ok")])
        self.assertEqual(h.download(EXP_URL, 10), b"ok")
        self.assertEqual(len(tr.calls), 2)

    def test_404_maps(self):
        h, _, _ = mk([err(404)])
        with self.assertRaises(NotFound):
            h.download(EXP_URL, 10)


if __name__ == "__main__":
    unittest.main()
