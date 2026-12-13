"""HTTP layer: auth refresh, 429/Retry-After, 5xx, uncertain writes, errors, redirects. All mocked."""
import json
import logging
import unittest

from tests.helpers import CONTENT, TOKEN, World, err, ok
from tara_box import (AccessDenied, AuthRequired, BadRequest, BoxError, BoxHTTP, Conflict, DisallowedRequest, NotFound,
                      NotReady, PreconditionFailed, RateLimited, ServerError, TransportError, UncertainWrite)


def mk(world, provider=None, **kw):
    sleeps = []
    h = BoxHTTP(provider or (lambda refresh=False: "tok-refreshed" if refresh else TOKEN), transport=world,
                sleep=sleeps.append, rand=lambda: 0.0, **kw)
    return h, sleeps


class Retry(unittest.TestCase):
    def test_bearer_header_and_no_secret_in_url(self):
        w = World()
        w.queue = [ok({"a": 1})]
        h, _ = mk(w)
        self.assertEqual(h.get_json("/2.0/search", {"query": "x"}), {"a": 1})
        c = w.calls[0]
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertNotIn(TOKEN, c["url"])

    def test_401_refreshes_once(self):
        w = World()
        w.queue = [err(401, "unauthorized", "expired"), ok({"a": 1})]
        h, _ = mk(w)
        self.assertEqual(h.get_json("/2.0/search"), {"a": 1})
        self.assertEqual(w.calls[1]["headers"]["Authorization"], "Bearer tok-refreshed")

    def test_second_401_is_auth_required(self):
        w = World()
        w.queue = [err(401), err(401)]
        h, _ = mk(w)
        with self.assertRaises(AuthRequired):
            h.get_json("/2.0/search")
        self.assertEqual(len(w.calls), 2)

    def test_provider_failure_does_not_leak(self):
        def bad(refresh=False):
            raise RuntimeError("secret " + TOKEN)
        h, _ = mk(World(), provider=bad)
        with self.assertRaises(AuthRequired) as cm:
            h.get_json("/2.0/search")
        self.assertNotIn(TOKEN, str(cm.exception))

    def test_429_honours_retry_after(self):
        w = World()
        w.queue = [err(429, headers={"Retry-After": "7"}), err(429, headers={"retry-after": "3"}), ok({"a": 1})]
        h, sl = mk(w)
        self.assertEqual(h.get_json("/2.0/search"), {"a": 1})
        self.assertEqual(len(w.calls), 3)
        self.assertGreaterEqual(sl[0], 7)
        self.assertGreaterEqual(sl[1], 3 + 0.0)

    def test_429_too_long_raises_with_retry_after(self):
        w = World()
        w.queue = [err(429, headers={"Retry-After": "900"})]
        h, sl = mk(w)
        with self.assertRaises(RateLimited) as cm:
            h.get_json("/2.0/search")
        self.assertEqual(cm.exception.retry_after, 900)
        self.assertEqual(sl, [])

    def test_429_exhausted(self):
        w = World()
        w.queue = [err(429)] * 4
        h, _ = mk(w, max_retries=3)
        with self.assertRaises(RateLimited):
            h.get_json("/2.0/search")
        self.assertEqual(len(w.calls), 4)

    def test_5xx_get_retries_then_server_error(self):
        w = World()
        w.queue = [err(503), err(502), ok({"a": 1})]
        h, _ = mk(w)
        self.assertEqual(h.get_json("/2.0/search"), {"a": 1})
        w2 = World()
        w2.queue = [err(500)] * 5
        h2, _ = mk(w2, max_retries=2)
        with self.assertRaises(ServerError):
            h2.get_json("/2.0/search")
        self.assertEqual(len(w2.calls), 3)

    def test_network_error_get_retried(self):
        w = World()
        w.queue = [TransportError("x"), ok({"a": 1})]
        h, _ = mk(w)
        self.assertEqual(h.get_json("/2.0/search"), {"a": 1})

    def test_202_not_ready(self):
        w = World()
        w.queue = [(202, {"Retry-After": "1"}, b"")] * 5
        h, _ = mk(w, max_retries=2)
        with self.assertRaises(NotReady):
            h.request("GET", "/2.0/files/1/content")


class Writes(unittest.TestCase):
    def test_write_requires_flag(self):
        h, _ = mk(World())
        with self.assertRaises(DisallowedRequest):
            h.request("POST", "/2.0/folders", body=b"{}")

    def test_write_500_is_uncertain_and_not_retried(self):
        w = World()
        w.queue = [err(500)]
        h, sl = mk(w)
        with self.assertRaises(UncertainWrite):
            h.write_json("POST", "/2.0/folders", {"name": "x"})
        self.assertEqual(len(w.calls), 1)
        self.assertEqual(sl, [])

    def test_write_network_error_is_uncertain_and_not_retried(self):
        w = World()
        w.queue = [TransportError("timeout")]
        h, _ = mk(w)
        with self.assertRaises(UncertainWrite):
            h.write_json("PUT", "/2.0/files/1", {"name": "y"}, etag="e1")
        self.assertEqual(len(w.calls), 1)

    def test_write_429_is_retried_because_not_processed(self):
        w = World()
        w.queue = [err(429, headers={"Retry-After": "2"}), ok({"id": "1"})]
        h, sl = mk(w)
        self.assertEqual(h.write_json("PUT", "/2.0/files/1", {"name": "y"}), {"id": "1"})
        self.assertEqual(len(w.calls), 2)
        self.assertGreaterEqual(sl[0], 2)

    def test_write_401_refresh_then_ok(self):
        w = World()
        w.queue = [err(401), ok({"id": "1"})]
        h, _ = mk(w)
        h.write_json("PUT", "/2.0/files/1", {"name": "y"})
        self.assertEqual(len(w.calls), 2)

    def test_if_match_and_json_headers(self):
        w = World()
        w.queue = [ok({"id": "1"})]
        h, _ = mk(w)
        h.write_json("PUT", "/2.0/files/1", {"name": "y"}, etag="e7")
        c = w.calls[0]
        self.assertEqual(c["headers"]["If-Match"], "e7")
        self.assertEqual(c["headers"]["Content-Type"], "application/json")
        self.assertEqual(json.loads(c["body"]), {"name": "y"})

    def test_204_delete(self):
        w = World()
        w.queue = [(204, {}, b"")]
        h, _ = mk(w)
        self.assertEqual(h.write_json("DELETE", "/2.0/files/1", etag="e1"), {})

    def test_upload_headers(self):
        w = World()
        w.queue = [ok({"entries": [{"id": "5"}]}, 201)]
        h, _ = mk(w)
        h.upload("/api/2.0/files/content", {"name": "a"}, b"DATA", "ab" * 20, etag=None)
        c = w.calls[0]
        self.assertEqual(c["host"], "upload.box.com")
        self.assertEqual(c["headers"]["Content-MD5"], "ab" * 20)
        self.assertTrue(c["headers"]["Content-Type"].startswith("multipart/form-data; boundary="))
        self.assertNotIn("If-Match", c["headers"])


class Errors(unittest.TestCase):
    def check(self, status, cls, code="item_name_in_use"):
        w = World()
        w.queue = [err(status, code, "msg Bearer " + TOKEN)]
        h, _ = mk(w)
        with self.assertRaises(cls) as cm:
            h.get_json("/2.0/search")
        self.assertNotIn(TOKEN, str(cm.exception))
        return str(cm.exception)

    def test_mapping(self):
        self.assertIn("item_name_in_use", self.check(409, Conflict))
        self.check(412, PreconditionFailed, "precondition_failed")
        self.check(404, NotFound)
        self.check(403, AccessDenied)
        self.check(400, BadRequest)
        self.check(418, BoxError)

    def test_error_message_is_cleaned_and_redacted(self):
        w = World()
        body = json.dumps({"code": "x", "message": "see https://app.box.com/s/leakedlink\u202e and\nmore"}).encode()
        w.queue = [(400, {}, body)]
        h, _ = mk(w)
        with self.assertRaises(BadRequest) as cm:
            h.get_json("/2.0/search")
        self.assertNotIn("leakedlink", str(cm.exception))
        self.assertNotIn("\u202e", str(cm.exception))

    def test_garbage_error_body(self):
        w = World()
        w.queue = [(400, {}, b"<html>not json</html>")]
        h, _ = mk(w)
        with self.assertRaises(BadRequest):
            h.get_json("/2.0/search")

    def test_invalid_json_success(self):
        w = World()
        w.queue = [(200, {}, b"not json")]
        h, _ = mk(w)
        with self.assertRaises(BoxError):
            h.get_json("/2.0/search")

    def test_no_token_in_debug_logs(self):
        w = World()
        w.queue = [err(401), ok({})]
        h, _ = mk(w)
        with self.assertLogs("tara_box", level="DEBUG") as cm:
            h.get_json("/2.0/search", {"query": "private words"})
        text = " ".join(cm.output)
        self.assertNotIn(TOKEN, text)
        self.assertNotIn("private words", text)
        self.assertNotIn("tok-refreshed", text)

    def test_disallowed_before_any_network(self):
        w = World()
        h, _ = mk(w)
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/2.0/users")
        self.assertEqual(w.calls, [])


class Download(unittest.TestCase):
    def test_redirect_fetched_without_authorization(self):
        w = World()
        h, _ = mk(w)
        _, body = h.download("100", 1000)
        self.assertEqual(body, CONTENT)
        self.assertIn("Authorization", w.calls[0]["headers"])
        self.assertEqual(w.calls[1]["host"], "dl.boxcloud.com")
        self.assertNotIn("Authorization", w.calls[1]["headers"])

    def test_redirect_to_other_host_refused(self):
        w = World()
        w.overrides.append(("GET", r"/content", (302, {"Location": "https://evil.example/steal"}, b"")))
        h, _ = mk(w)
        with self.assertRaises(DisallowedRequest):
            h.download("100", 1000)
        self.assertEqual(len(w.calls), 1)

    def test_no_location(self):
        w = World()
        w.overrides.append(("GET", r"/content", (302, {}, b"")))
        h, _ = mk(w)
        with self.assertRaises(BoxError):
            h.download("100", 1000)

    def test_download_429_retry_and_error(self):
        w = World()
        state = {"n": 0}

        def second(m, u, hd, b):
            state["n"] += 1
            return err(429, headers={"Retry-After": "1"}) if state["n"] == 1 else (200, {}, CONTENT)
        w.overrides.append(("GET", r"boxcloud", second))
        h, sl = mk(w)
        self.assertEqual(h.download("100", 1000)[1], CONTENT)
        self.assertEqual(len(sl), 1)
        w2 = World()
        w2.overrides.append(("GET", r"boxcloud", err(404)))
        with self.assertRaises(NotFound):
            mk(w2)[0].download("100", 1000)

    def test_max_bytes_passed_to_transport(self):
        w = World()
        h, _ = mk(w)
        h.download("100", 10)
        self.assertEqual(w.calls[1]["max_bytes"], 11)


if __name__ == "__main__":
    unittest.main()
