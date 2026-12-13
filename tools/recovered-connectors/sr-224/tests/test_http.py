import threading
import unittest
from unittest import mock

from tara_salesforce import (AccessDenied, ApiLimitReached, AuthRequired, BadRequest, Conflict, DisallowedRequest, NotFound,
                             RateLimited, SalesforceConfig, SalesforceHTTP, ServerError, TransportError, classify,
                             urllib_transport)
from tara_salesforce.http import http_date
from tests.helpers import (FAKE_TOKEN, FAKE_TOKEN2, INSTANCE, V, FakeTokenProvider, Clock, err, make, ok)

Q = V + "/query"


class TestClassify(unittest.TestCase):
    def test_allowed(self):
        self.assertEqual(classify("GET", V + "/query"), "read")
        self.assertEqual(classify("GET", V + "/query/01gAAAAAAAAAAAAAAA-2000"), "read")
        self.assertEqual(classify("GET", V + "/search"), "read")
        self.assertEqual(classify("GET", V + "/limits"), "read")
        self.assertEqual(classify("POST", V + "/sobjects/Task"), "write")
        self.assertEqual(classify("PATCH", V + "/sobjects/Opportunity/006000000000001AAA"), "write")
        self.assertEqual(classify("patch", V + "/sobjects/Opportunity/006000000000001"), "write")

    def test_refused(self):
        for m, p in [("GET", V + "/queryAll"), ("GET", V + "/composite"), ("POST", V + "/composite/batch"),
                     ("POST", V + "/composite/tree/Account"), ("GET", "/services/data/v60.0/jobs/ingest"),
                     ("POST", "/services/async/60.0/job"), ("GET", V + "/tooling/query"), ("POST", V + "/sobjects/User"),
                     ("POST", V + "/sobjects/Account/describe"), ("PATCH", V + "/sobjects/Account"),
                     ("PUT", V + "/sobjects/Account/001000000000001AAA"), ("GET", V + "/sobjects/Account/001000000000001AAA"),
                     ("POST", V + "/query"), ("GET", "/services/data/v59.0/query"), ("GET", V + "/query/../limits"),
                     ("POST", V + "/sobjects/Account/001000000000001AAA/undelete"), ("GET", V + "/limits/x"),
                     ("GET", "/services/apexrest/x"), ("GET", "/"), ("PATCH", V + "/sobjects/Account/bad id")]:
            with self.assertRaises(DisallowedRequest, msg="%s %s" % (m, p)):
                classify(m, p)

    def test_delete_only_when_enabled_and_only_single_record(self):
        p = V + "/sobjects/Opportunity/006000000000001AAA"
        with self.assertRaises(DisallowedRequest):
            classify("DELETE", p)
        self.assertEqual(classify("DELETE", p, allow_delete=True), "delete")
        for bad in (V + "/sobjects/Opportunity", V + "/sobjects/Opportunity/", V + "/composite/sobjects",
                    V + "/sobjects/User/005000000000001AAA", V + "/query"):
            with self.assertRaises(DisallowedRequest):
                classify("DELETE", bad, allow_delete=True)

    def test_version_follows_config(self):
        self.assertEqual(classify("GET", "/services/data/v61.0/limits", "61.0"), "read")
        with self.assertRaises(DisallowedRequest):
            classify("GET", V + "/limits", "61.0")


class TestRequests(unittest.TestCase):
    def test_bearer_header_and_url(self):
        e = make([ok({"x": 1})])
        data, _ = e.http.request("GET", Q, params={"q": "SELECT Id FROM Account"})
        self.assertEqual(data, {"x": 1})
        c = e.tr.calls[0]
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)
        self.assertTrue(c["url"].startswith(INSTANCE + Q + "?q="))
        self.assertNotIn(FAKE_TOKEN, c["url"])
        self.assertEqual(c["query"]["q"], "SELECT Id FROM Account")

    def test_write_flag_must_match(self):
        e = make([])
        with self.assertRaises(DisallowedRequest):
            e.http.request("GET", Q, write=True)
        with self.assertRaises(DisallowedRequest):
            e.http.request("POST", V + "/sobjects/Task", body={}, write=False)
        self.assertEqual(e.tr.calls, [])

    def test_query_string_in_path_refused(self):
        e = make([])
        with self.assertRaises(DisallowedRequest):
            e.http.request("GET", Q + "?q=x")
        self.assertEqual(e.tr.calls, [])

    def test_instance_required(self):
        e = make([], instance_url=None)
        with self.assertRaises(DisallowedRequest):
            e.http.request("GET", Q)

    def test_token_for_other_instance_never_sent(self):
        e = make([ok({})])
        e.tp.instance_url = "https://other.my.salesforce.com"
        with self.assertRaises(DisallowedRequest):
            e.http.request("GET", Q)
        self.assertEqual(e.tr.calls, [])

    def test_token_provider_problems(self):
        for tp, exc in ((None, AuthRequired), (lambda: "", AuthRequired), (lambda: "a b", AuthRequired),
                        (lambda: "caf\u00e9", AuthRequired), (lambda: 5, AuthRequired), (lambda: "x\r\nEvil: 1", AuthRequired)):
            e = make([ok({})], token_provider=tp)
            with self.assertRaises(exc):
                e.http.request("GET", Q)
            self.assertEqual(e.tr.calls, [])

    def test_token_provider_exception_text_not_leaked(self):
        def boom():
            raise RuntimeError("secret FAKESECRETVALUE")
        e = make([], token_provider=boom)
        with self.assertRaises(AuthRequired) as cm:
            e.http.request("GET", Q)
        self.assertNotIn("FAKESECRETVALUE", str(cm.exception))

    def test_response_too_large_and_bad_json(self):
        e = make([(200, {}, b"x" * 2000)], max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            e.http.request("GET", Q)
        e = make([(200, {}, b"not json")])
        with self.assertRaises(ServerError):
            e.http.request("GET", Q)

    def test_empty_body_ok(self):
        e = make([ok(None, status=204)])
        self.assertEqual(e.http.request("PATCH", V + "/sobjects/Opportunity/006000000000001AAA", body={"a": 1}, write=True)[0], {})


class TestAuthRefresh(unittest.TestCase):
    def test_401_refreshes_once_and_retries(self):
        e = make([err(401, "INVALID_SESSION_ID"), ok({"ok": 1})])
        self.assertEqual(e.http.request("GET", Q)[0], {"ok": 1})
        self.assertEqual(e.tp.refreshes, 1)
        self.assertEqual([c["headers"]["Authorization"] for c in e.tr.calls], ["Bearer " + FAKE_TOKEN, "Bearer " + FAKE_TOKEN2])

    def test_two_401s_give_up(self):
        e = make([err(401), err(401)])
        with self.assertRaises(AuthRequired):
            e.http.request("GET", Q)
        self.assertEqual((len(e.tr.calls), e.tp.refreshes), (2, 1))

    def test_401_without_refresh_support(self):
        e = make([err(401)], token_provider=lambda: FAKE_TOKEN)
        with self.assertRaises(AuthRequired) as cm:
            e.http.request("GET", Q)
        self.assertIn("sign in again", str(cm.exception))
        self.assertEqual(len(e.tr.calls), 1)

    def test_401_on_write_is_retried_once_and_not_uncertain(self):
        e = make([err(401), ok({"id": "00T000000000001AAA", "success": True}, 201)])
        d, _ = e.http.request("POST", V + "/sobjects/Task", body={"Subject": "x"}, write=True)
        self.assertEqual(d["id"], "00T000000000001AAA")
        self.assertEqual(len(e.tr.calls), 2)
        e = make([err(401), err(401)])
        with self.assertRaises(AuthRequired) as cm:
            e.http.request("POST", V + "/sobjects/Task", body={"Subject": "x"}, write=True)
        self.assertFalse(cm.exception.uncertain)

    def test_refresh_failure_reports_type_only(self):
        class P(FakeTokenProvider):
            def refresh(self):
                raise RuntimeError("leak FAKESECRETVALUE")
        e = make([err(401)], token_provider=P())
        with self.assertRaises(AuthRequired) as cm:
            e.http.request("GET", Q)
        self.assertNotIn("FAKESECRETVALUE", str(cm.exception))


class TestRetriesAndErrors(unittest.TestCase):
    def test_429_retry_after_honoured_for_reads(self):
        e = make([(429, {"Retry-After": "7"}, b""), ok({"a": 1})])
        e.http.request("GET", Q)
        self.assertEqual(len(e.tr.calls), 2)
        self.assertEqual(e.sleeps, [7.0])

    def test_retry_after_capped(self):
        e = make([(503, {"retry-after": "9999"}, b""), ok({})])
        e.http.request("GET", Q)
        self.assertEqual(e.sleeps, [60.0])

    def test_reads_give_up_after_max_retries(self):
        e = make([(503, {}, b"")] * 5, max_retries=2)
        with self.assertRaises(ServerError):
            e.http.request("GET", Q)
        self.assertEqual(len(e.tr.calls), 3)
        e = make([(429, {}, b"")] * 5, max_retries=1)
        with self.assertRaises(RateLimited):
            e.http.request("GET", Q)

    def test_transport_errors_retry_for_reads(self):
        e = make([TransportError("net"), ok({"a": 1})])
        self.assertEqual(e.http.request("GET", Q)[0], {"a": 1})
        e = make([TransportError("net")] * 5, max_retries=1)
        with self.assertRaises(TransportError):
            e.http.request("GET", Q)

    def test_writes_never_auto_retried(self):
        body = {"Subject": "x"}
        e = make([TransportError("net"), ok({"id": "x", "success": True})])
        with self.assertRaises(TransportError) as cm:
            e.http.request("POST", V + "/sobjects/Task", body=body, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(e.tr.calls), 1)
        for status in (500, 502, 503, 504):
            e = make([err(status), ok({})])
            with self.assertRaises(ServerError) as cm:
                e.http.request("POST", V + "/sobjects/Task", body=body, write=True)
            self.assertTrue(cm.exception.uncertain)
            self.assertEqual(len(e.tr.calls), 1)
        e = make([(429, {}, b""), ok({})])
        with self.assertRaises(RateLimited) as cm:
            e.http.request("POST", V + "/sobjects/Task", body=body, write=True)
        self.assertFalse(cm.exception.uncertain)
        self.assertEqual(len(e.tr.calls), 1)

    def test_status_mapping(self):
        cases = [(400, BadRequest), (404, NotFound), (403, AccessDenied), (412, Conflict), (409, BadRequest),
                 (500, ServerError), (418, ServerError)]
        for status, exc in cases:
            e = make([err(status)])
            with self.assertRaises(exc, msg=str(status)):
                e.http.request("GET", Q)
        e = make([err(403, "REQUEST_LIMIT_EXCEEDED", "TotalRequests Limit exceeded.")])
        with self.assertRaises(ApiLimitReached):
            e.http.request("GET", Q)

    def test_error_text_is_redacted_and_short(self):
        msg = "bad token " + FAKE_TOKEN + " for bob@example.com " + "x" * 500
        e = make([err(400, "MALFORMED_QUERY", msg)])
        with self.assertRaises(BadRequest) as cm:
            e.http.request("GET", Q)
        t = str(cm.exception)
        self.assertNotIn(FAKE_TOKEN, t)
        self.assertNotIn("bob@example.com", t)
        self.assertIn("MALFORMED_QUERY", t)
        self.assertLess(len(t), 400)

    def test_non_list_error_body(self):
        e = make([(400, {}, {"error": "x"})])
        with self.assertRaises(BadRequest):
            e.http.request("GET", Q)
        e = make([(400, {}, b"<html>")])
        with self.assertRaises(BadRequest):
            e.http.request("GET", Q)


class TestApiLimits(unittest.TestCase):
    def hdr(self, used, total=15000):
        return {"Sforce-Limit-Info": "api-usage=%d/%d" % (used, total)}

    def test_header_parsed(self):
        e = make([ok({}, headers=self.hdr(25))])
        e.http.request("GET", Q)
        self.assertEqual((e.http.used, e.http.total, e.http.remaining), (25, 15000, 14975))

    def test_header_case_insensitive_and_garbage_ignored(self):
        e = make([ok({}, headers={"sforce-limit-info": "api-usage=1/10"}), ok({}, headers={"Sforce-Limit-Info": "garbage"})],
                 min_api_remaining=0)
        e.http.request("GET", Q)
        e.http.request("GET", Q)
        self.assertEqual(e.http.remaining, 9)

    def test_refuses_when_allowance_nearly_used_up(self):
        e = make([ok({}, headers=self.hdr(14900)), ok({})], min_api_remaining=200)
        e.http.request("GET", Q)
        self.assertEqual(e.http.remaining, 100)
        with self.assertRaises(ApiLimitReached):
            e.http.request("GET", Q)
        self.assertEqual(len(e.tr.calls), 1)
        with self.assertRaises(ApiLimitReached):
            e.http.request("POST", V + "/sobjects/Task", body={}, write=True)

    def test_limits_endpoint_still_allowed_when_low(self):
        e = make([ok({}, headers=self.hdr(14900)), ok({"DailyApiRequests": {"Max": 15000, "Remaining": 14000}})])
        e.http.request("GET", Q)
        d, _ = e.http.request("GET", V + "/limits")
        e.http.note_limits_payload(d)
        self.assertEqual(e.http.remaining, 14000)

    def test_stale_reading_is_ignored(self):
        e = make([ok({}, headers=self.hdr(14900)), ok({})])
        e.http.request("GET", Q)
        e.clock.t += 901
        self.assertIsNone(e.http.remaining)
        e.http.request("GET", Q)

    def test_limit_payload_validation(self):
        e = make([])
        for bad in (None, {}, {"DailyApiRequests": 5}, {"DailyApiRequests": {"Max": "x", "Remaining": 1}}):
            e.http.note_limits_payload(bad)
        self.assertIsNone(e.http.total)

    def test_rejected_request_does_not_count_after_guard(self):
        e = make([ok({}, headers=self.hdr(14950))], min_api_remaining=100)
        e.http.request("GET", Q)
        with self.assertRaises(ApiLimitReached):
            e.http.request("GET", Q)


class TestHelpers(unittest.TestCase):
    def test_http_date(self):
        self.assertEqual(http_date("2026-02-01T10:00:00.000+0000"), "Sun, 01 Feb 2026 10:00:00 GMT")
        self.assertEqual(http_date("2026-02-01T10:00:00Z"), "Sun, 01 Feb 2026 10:00:00 GMT")
        for bad in (None, "", "yesterday", "2026-13-01T10:00:00Z", "2026-02-01T10:00:00+0500", 5):
            self.assertIsNone(http_date(bad))

    def test_urllib_transport_disables_redirects(self):
        seen = {}

        class FakeResp:
            status = 200
            headers = {}

            def read(self, n=None):
                return b"{}"

            def close(self):
                pass

        class FakeOpener:
            def open(self, req, timeout=None):
                seen["req"] = req
                return FakeResp()

        def build(*handlers):
            seen["handlers"] = handlers
            return FakeOpener()
        with mock.patch("urllib.request.build_opener", build):
            self.assertEqual(urllib_transport("GET", INSTANCE + Q, {}, None, 5, 100)[0], 200)
        h = seen["handlers"][0]()
        self.assertIsNone(h.redirect_request(None, None, 302, "", {}, "https://evil.example.com"))

    def test_concurrent_reads_are_independent(self):
        e = make([ok({"n": i}) for i in range(8)])
        out = []
        ts = [threading.Thread(target=lambda: out.append(e.http.request("GET", Q)[0])) for _ in range(8)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(len(out), 8)


if __name__ == "__main__":
    unittest.main()
