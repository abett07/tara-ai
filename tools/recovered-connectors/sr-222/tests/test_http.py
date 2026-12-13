import json
import unittest
from unittest import mock

from tara_tasks import (AuthRequired, DisallowedRequest, RateLimited, ServerError, TasksConfig, TransportError)
from tara_tasks import asana, linear
from tara_tasks.http import MAX_WAIT, JsonHttp, urllib_transport
from tests.helpers import (ASANA_TOKEN, LINEAR_KEY, Clock, FakeTransport, Sleeper, asana_ok, ok)


def cfg(**kw):
    base = dict(enabled=True, token_providers={"asana": lambda: ASANA_TOKEN, "linear": lambda: LINEAR_KEY},
                base_delay=0, max_retries=2)
    base.update(kw)
    return TasksConfig(**base)


def asana_http(tr, c=None, sleeper=None, **kw):
    c = c or cfg()
    return asana.make_http(c, transport=tr, sleep=sleeper or Sleeper(), **kw)


class TestJsonHttp(unittest.TestCase):
    def test_get_sends_bearer_and_never_logs_token_in_url(self):
        tr = FakeTransport([asana_ok([])])
        asana_http(tr).request("GET", "/projects", params={"workspace": "1"})
        c = tr.calls[0]
        self.assertEqual(c["host"], "app.asana.com")
        self.assertEqual(c["path"], "/api/1.0/projects")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + ASANA_TOKEN)
        self.assertNotIn(ASANA_TOKEN, c["url"])

    def test_allow_list_and_write_flag(self):
        h = asana_http(FakeTransport())
        for m, p in (("DELETE", "/tasks/1"), ("GET", "/users"), ("GET", "/tasks/abc"), ("POST", "/projects"),
                     ("GET", "/tasks/1?x=1")):
            with self.assertRaises(DisallowedRequest):
                h.request(m, p)
        with self.assertRaises(DisallowedRequest):
            h.request("POST", "/tasks", body={}, write=False)       # write endpoint, read flag
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/tasks", write=True)                  # read endpoint, write flag

    def test_missing_or_failing_token(self):
        with self.assertRaises(AuthRequired):
            asana_http(FakeTransport(), cfg(token_providers={})).request("GET", "/users/me")
        def boom():
            raise RuntimeError("secret " + ASANA_TOKEN)
        with self.assertRaises(AuthRequired) as cm:
            asana_http(FakeTransport(), cfg(token_providers={"asana": boom})).request("GET", "/users/me")
        self.assertNotIn(ASANA_TOKEN, str(cm.exception))
        with self.assertRaises(AuthRequired):
            asana_http(FakeTransport(), cfg(token_providers={"asana": lambda: "  "})).request("GET", "/users/me")

    def test_429_retry_after_then_success(self):
        sl = Sleeper()
        tr = FakeTransport([(429, {"Retry-After": "7"}, {"errors": [{"message": "slow"}]}), asana_ok([1])])
        out = asana_http(tr, sleeper=sl).request("GET", "/projects")
        self.assertEqual(out["data"], [1])
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sl.calls, [7.0])

    def test_429_write_is_retried_because_not_processed(self):
        tr = FakeTransport([(429, {"retry-after": "1"}, {}), ok({"data": {"gid": "1"}})])
        asana_http(tr).request("POST", "/tasks", body={"data": {}}, write=True)
        self.assertEqual(len(tr.calls), 2)

    def test_429_retries_exhausted_and_long_wait(self):
        tr = FakeTransport([(429, {}, {})] * 3)
        with self.assertRaises(RateLimited):
            asana_http(tr).request("GET", "/projects")
        self.assertEqual(len(tr.calls), 3)
        sl = Sleeper()
        tr = FakeTransport([(429, {"Retry-After": "3600"}, {})])
        with self.assertRaises(RateLimited) as cm:
            asana_http(tr, sleeper=sl).request("GET", "/projects")
        self.assertEqual(cm.exception.retry_after, 3600.0)
        self.assertEqual(sl.calls, [])          # never sleeps longer than MAX_WAIT
        self.assertLessEqual(MAX_WAIT, 60)

    def test_5xx_read_retried_write_not(self):
        tr = FakeTransport([(503, {}, {}), asana_ok([])])
        asana_http(tr).request("GET", "/projects")
        self.assertEqual(len(tr.calls), 2)
        tr = FakeTransport([(500, {}, {"errors": [{"message": "x"}]})])
        with self.assertRaises(ServerError) as cm:
            asana_http(tr).request("POST", "/tasks", body={"data": {}}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_transport_error_read_retried_write_uncertain(self):
        tr = FakeTransport([TransportError("net"), asana_ok([])])
        asana_http(tr).request("GET", "/projects")
        tr = FakeTransport([TransportError("net")])
        with self.assertRaises(TransportError) as cm:
            asana_http(tr).request("PUT", "/tasks/5", body={"data": {}}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_error_message_redacted_and_mapped(self):
        body = {"errors": [{"message": "bad token %s for me@example.com" % ASANA_TOKEN}]}
        for status, name in ((401, "auth_required"), (403, "access_denied"), (402, "access_denied"),
                             (404, "not_found"), (400, "bad_request"), (422, "bad_request")):
            tr = FakeTransport([(status, {}, body)])
            with self.assertRaises(Exception) as cm:
                asana_http(tr).request("GET", "/projects")
            self.assertEqual(cm.exception.code, name)
            self.assertNotIn(ASANA_TOKEN, str(cm.exception))
            self.assertNotIn("me@example.com", str(cm.exception))

    def test_invalid_json_and_non_object(self):
        for raw in (b"<html>", b"[1,2]", b""):
            with self.assertRaises(ServerError):
                asana_http(FakeTransport([(200, {}, raw)])).request("GET", "/projects")

    def test_oversized_response_refused(self):
        c = cfg(max_response_bytes=1024)
        with self.assertRaises(ServerError):
            asana_http(FakeTransport([(200, {}, b'{"data": "' + b"x" * 2000 + b'"}')]), c).request("GET", "/projects")

    def test_linear_header_forms(self):
        tr = FakeTransport([ok({"data": {}})])
        linear.make_http(cfg(), transport=tr).request("POST", "/graphql", body={"query": "query A { a }"})
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], LINEAR_KEY)       # raw API key
        tr = FakeTransport([ok({"data": {}})])
        linear.make_http(cfg(linear_auth="oauth"), transport=tr).request("POST", "/graphql", body={"query": "query A { a }"})
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], "Bearer " + LINEAR_KEY)
        self.assertEqual(tr.calls[0]["host"], "api.linear.app")

    def test_linear_ratelimited_graphql_error_with_reset_header(self):
        clock, sl = Clock(), Sleeper()
        reset_ms = int((clock() + 5) * 1000)
        body = {"errors": [{"message": "rate", "extensions": {"code": "RATELIMITED"}}]}
        tr = FakeTransport([(400, {"X-RateLimit-Requests-Reset": str(reset_ms)}, body), ok({"data": {"ok": 1}})])
        h = linear.make_http(cfg(), transport=tr, sleep=sl, clock=clock)
        self.assertEqual(h.request("POST", "/graphql", body={"query": "query A { a }"})["data"], {"ok": 1})
        self.assertEqual(sl.calls, [5.0])
        # also when the server answers 200 with a RATELIMITED error
        tr = FakeTransport([(200, {}, body), ok({"data": {}})])
        h = linear.make_http(cfg(), transport=tr, sleep=Sleeper(), clock=clock)
        h.request("POST", "/graphql", body={"query": "query A { a }"})
        self.assertEqual(len(tr.calls), 2)

    def test_linear_only_graphql_path(self):
        h = linear.make_http(cfg(), transport=FakeTransport())
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/graphql")
        with self.assertRaises(DisallowedRequest):
            h.request("POST", "/other", body={})


class TestUrllibTransport(unittest.TestCase):
    def test_http_error_returns_status_and_body(self):
        import io
        import urllib.error
        err = urllib.error.HTTPError("https://x", 429, "x", {"Retry-After": "3"}, io.BytesIO(b'{"a":1}'))
        opener = mock.Mock()
        opener.open.side_effect = err
        with mock.patch("urllib.request.build_opener", return_value=opener):
            st, hd, body = urllib_transport("GET", "https://x", {}, None, 5, 100)
        self.assertEqual((st, hd["Retry-After"], body), (429, "3", b'{"a":1}'))

    def test_url_error_becomes_transport_error_without_details(self):
        import urllib.error
        opener = mock.Mock()
        opener.open.side_effect = urllib.error.URLError("host secret.example refused")
        with mock.patch("urllib.request.build_opener", return_value=opener):
            with self.assertRaises(TransportError) as cm:
                urllib_transport("GET", "https://x", {}, None, 5, 100)
        self.assertNotIn("secret.example", str(cm.exception))

    def test_redirects_disabled(self):
        import urllib.request
        captured = {}

        def fake_build(*handlers):
            captured["h"] = handlers
            raise RuntimeError("stop")
        with mock.patch("urllib.request.build_opener", side_effect=fake_build):
            with self.assertRaises(RuntimeError):
                urllib_transport("GET", "https://x", {}, None, 5, 100)
        self.assertIsNone(captured["h"][0](). redirect_request(None, None, 302, "", {}, "https://evil.example"))


if __name__ == "__main__":
    unittest.main()
