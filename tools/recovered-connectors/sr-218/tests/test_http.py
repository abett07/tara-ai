import json
import unittest

from tara_sheets import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, NotFound, RateLimited,
                         RateLimiter, ServerError, SheetsError, SheetsHTTP, TransportError, check_request)
from tests.helpers import RTOK, SID, WTOK, err

B = "https://sheets.googleapis.com/v4/spreadsheets/" + SID


class Script:
    def __init__(self, items):
        self.items, self.calls = list(items), []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        self.calls.append((method, url, dict(headers), body, max_bytes))
        it = self.items.pop(0)
        if isinstance(it, Exception):
            raise it
        return it


def ok(obj=None):
    return 200, {}, json.dumps(obj or {}).encode()


def mk(items, **kw):
    s = Script(items)
    sleeps = []
    h = SheetsHTTP(lambda: RTOK, kw.pop("write", lambda: WTOK), transport=s, sleep=sleeps.append, rand=lambda: 0.0, **kw)
    return h, s, sleeps


class TestCheckRequest(unittest.TestCase):
    def test_read_endpoints(self):
        for u in (B, B + "/values/Data%21A1%3AB2", B + "/values:batchGet?ranges=A1",
                  B + "/values/Data?valueRenderOption=FORMULA&majorDimension=ROWS"):
            self.assertEqual(check_request("GET", u), "read")

    def test_write_endpoints(self):
        raw = "?valueInputOption=RAW"
        self.assertEqual(check_request("POST", B + "/values/Data%21A1:append" .replace(":", "%3A") if False else B + "/values/Data%21A1:append" + raw + "&insertDataOption=INSERT_ROWS", b"{}"), "write")
        self.assertEqual(check_request("PUT", B + "/values/Data%21A1" + raw, b"{}"), "write")
        self.assertEqual(check_request("POST", B + "/values/Data%21A1%3AB2:clear", b"{}"), "write")
        body = json.dumps({"requests": [{"addSheet": {"properties": {"title": "x"}}}]}).encode()
        self.assertEqual(check_request("POST", B + ":batchUpdate", body), "write")

    def test_refused_hosts(self):
        for u in ("http://sheets.googleapis.com/v4/spreadsheets/" + SID, "https://evil.example/v4/spreadsheets/" + SID,
                  "https://sheets.googleapis.com.evil.example/v4/spreadsheets/" + SID,
                  "https://user:pw@sheets.googleapis.com/v4/spreadsheets/" + SID, B + "#frag",
                  "https://www.googleapis.com/v4/spreadsheets/" + SID):
            with self.assertRaises(DisallowedRequest, msg=u):
                check_request("GET", u)

    def test_refused_read_paths(self):
        for u in ("https://sheets.googleapis.com/v4/spreadsheets", B + "/developerMetadata/1", B + ":getByDataFilter",
                  B + "/sheets/1:copyTo", B + "/values/A1/extra", "https://sheets.googleapis.com/v4/spreadsheets/short",
                  B + "/values/A1:append", B + "/values/A1:clear", B + "/values:batchUpdate",
                  B + "/values:batchGetByDataFilter", B + "/values:batchClear"):
            with self.assertRaises(DisallowedRequest, msg=u):
                check_request("GET", u)

    def test_refused_methods(self):
        for m in ("DELETE", "PATCH", "HEAD", "OPTIONS", "TRACE"):
            with self.assertRaises(DisallowedRequest):
                check_request(m, B, b"{}")
        with self.assertRaises(DisallowedRequest):
            check_request("POST", B, b"{}")                      # spreadsheets.create is not allowed
        with self.assertRaises(DisallowedRequest):
            check_request("POST", B + "/values:batchUpdate?valueInputOption=RAW", b"{}")
        with self.assertRaises(DisallowedRequest):
            check_request("POST", B + "/values:batchClear", b"{}")

    def test_refused_query(self):
        for m, u, b in (("GET", B + "?access_token=x", None), ("GET", B + "?key=abc", None),
                        ("PUT", B + "/values/A1?valueInputOption=USER_ENTERED", b"{}"),
                        ("PUT", B + "/values/A1", b"{}"),
                        ("POST", B + "/values/A1:append?valueInputOption=RAW&insertDataOption=OVERWRITE", b"{}"),
                        ("PUT", B + "/values/A1?valueInputOption=RAW&includeValuesInResponse=true", b"{}"),
                        ("POST", B + "/values/A1:clear?valueInputOption=RAW", b"{}")):
            with self.assertRaises(DisallowedRequest, msg=u):
                check_request(m, u, b)

    def test_batch_update_limited_to_add_sheet(self):
        for doc in ({"requests": [{"deleteSheet": {"sheetId": 1}}]}, {"requests": []},
                    {"requests": [{"addSheet": {}}, {"addSheet": {}}]}, {"requests": [{"addSheet": {}, "deleteSheet": {}}]},
                    {"requests": [{"addSheet": {}}], "includeSpreadsheetInResponse": True}, [], {"requests": "x"}):
            with self.assertRaises(DisallowedRequest, msg=str(doc)):
                check_request("POST", B + ":batchUpdate", json.dumps(doc).encode())

    def test_write_body_must_be_json_and_get_bodyless(self):
        with self.assertRaises(DisallowedRequest):
            check_request("PUT", B + "/values/A1?valueInputOption=RAW", b"not json")
        with self.assertRaises(DisallowedRequest):
            check_request("PUT", B + "/values/A1?valueInputOption=RAW", None)
        with self.assertRaises(DisallowedRequest):
            check_request("GET", B, b"{}")


class TestReads(unittest.TestCase):
    def test_get_json_sends_bearer_and_no_body(self):
        h, s, _ = mk([ok({"a": 1})])
        self.assertEqual(h.get_json("/v4/spreadsheets/" + SID), {"a": 1})
        m, url, hdrs, body, _ = s.calls[0]
        self.assertEqual((m, body), ("GET", None))
        self.assertEqual(hdrs["Authorization"], "Bearer " + RTOK)

    def test_read_never_uses_write_token(self):
        h, s, _ = mk([ok()])
        h.get_json("/v4/spreadsheets/" + SID)
        self.assertNotIn(WTOK, s.calls[0][2]["Authorization"])

    def test_disallowed_path_never_hits_transport(self):
        h, s, _ = mk([])
        with self.assertRaises(DisallowedRequest):
            h.get_json("/v4/spreadsheets")
        self.assertEqual(s.calls, [])

    def test_429_backoff_with_retry_after(self):
        h, s, sl = mk([err(429, "slow", "RESOURCE_EXHAUSTED", {"Retry-After": "7"}), ok({"a": 1})])
        self.assertEqual(h.get_json("/v4/spreadsheets/" + SID), {"a": 1})
        self.assertEqual(len(s.calls), 2)
        self.assertGreaterEqual(sl[0], 7)

    def test_retry_after_capped(self):
        h, s, sl = mk([err(429, "x", None, {"retry-after": "9999"}), ok()])
        h.get_json("/v4/spreadsheets/" + SID)
        self.assertLessEqual(max(sl), 61)

    def test_exponential_backoff(self):
        h, s, sl = mk([err(503), err(503), err(503), ok()], base_delay=1.0)
        h.get_json("/v4/spreadsheets/" + SID)
        self.assertEqual(sl[:3], [1.0, 2.0, 4.0])

    def test_gives_up_after_max_retries(self):
        h, s, _ = mk([err(429)] * 4, max_retries=3)
        with self.assertRaises(RateLimited):
            h.get_json("/v4/spreadsheets/" + SID)
        self.assertEqual(len(s.calls), 4)
        h, s, _ = mk([err(500)] * 2, max_retries=1)
        with self.assertRaises(ServerError):
            h.get_json("/v4/spreadsheets/" + SID)

    def test_403_rate_reason_retried_but_plain_403_not(self):
        h, s, _ = mk([err(403, "q", "rateLimitExceeded"), ok()])
        h.get_json("/v4/spreadsheets/" + SID)
        h, s, _ = mk([err(403, "nope", "forbidden")])
        with self.assertRaises(AccessDenied):
            h.get_json("/v4/spreadsheets/" + SID)
        self.assertEqual(len(s.calls), 1)

    def test_status_mapping(self):
        for st, cls in ((404, NotFound), (400, BadRequest), (418, SheetsError)):
            h, _s, _ = mk([err(st)])
            with self.assertRaises(cls):
                h.get_json("/v4/spreadsheets/" + SID)

    def test_transport_error_retried_for_reads(self):
        h, s, _ = mk([TransportError("x"), ok()])
        h.get_json("/v4/spreadsheets/" + SID)
        self.assertEqual(len(s.calls), 2)
        h, s, _ = mk([TransportError("x")] * 5, max_retries=2)
        with self.assertRaises(TransportError):
            h.get_json("/v4/spreadsheets/" + SID)

    def test_401_refreshes_once(self):
        calls = []

        def prov(refresh=False):
            calls.append(refresh)
            return RTOK + ("-new" if refresh else "")
        s = Script([err(401), ok({"a": 1})])
        h = SheetsHTTP(prov, transport=s, sleep=lambda x: None)
        self.assertEqual(h.get_json("/v4/spreadsheets/" + SID), {"a": 1})
        self.assertEqual(calls, [False, True])
        self.assertTrue(s.calls[1][2]["Authorization"].endswith("-new"))
        h = SheetsHTTP(prov, transport=Script([err(401), err(401)]), sleep=lambda x: None)
        with self.assertRaises(AuthRequired):
            h.get_json("/v4/spreadsheets/" + SID)

    def test_provider_failure_does_not_leak(self):
        def bad():
            raise RuntimeError("secret " + RTOK)
        h = SheetsHTTP(bad, transport=Script([]))
        with self.assertRaises(AuthRequired) as cm:
            h.get_json("/v4/spreadsheets/" + SID)
        self.assertNotIn(RTOK, str(cm.exception))
        h = SheetsHTTP(lambda: "  ", transport=Script([]))
        with self.assertRaises(AuthRequired):
            h.get_json("/v4/spreadsheets/" + SID)

    def test_error_message_redacts_token(self):
        h, _s, _ = mk([err(400, "bad " + RTOK + " here")])
        with self.assertRaises(BadRequest) as cm:
            h.get_json("/v4/spreadsheets/" + SID)
        self.assertNotIn(RTOK, str(cm.exception))

    def test_invalid_json_and_oversize(self):
        h, _s, _ = mk([(200, {}, b"<html>")])
        with self.assertRaises(SheetsError):
            h.get_json("/v4/spreadsheets/" + SID)
        h, _s, _ = mk([(200, {}, b"x" * (5 * 1024 * 1024 + 2))])
        with self.assertRaises(SheetsError):
            h.get_json("/v4/spreadsheets/" + SID)

    def test_constructor_validation(self):
        with self.assertRaises(TypeError):
            SheetsHTTP(None)
        with self.assertRaises(TypeError):
            SheetsHTTP("notcallable")
        with self.assertRaises(TypeError):
            SheetsHTTP(lambda: "x", write_token_provider=5)


class TestWrites(unittest.TestCase):
    P = "/v4/spreadsheets/%s/values/Data%%21A1" % SID
    Q = {"valueInputOption": "RAW"}

    def test_write_uses_write_token_and_json_body(self):
        h, s, _ = mk([ok({"updatedCells": 1})])
        self.assertEqual(h.send_write("PUT", self.P, self.Q, {"values": [["a"]]}), {"updatedCells": 1})
        m, url, hdrs, body, _ = s.calls[0]
        self.assertEqual(hdrs["Authorization"], "Bearer " + WTOK)
        self.assertEqual(json.loads(body)["values"], [["a"]])
        self.assertIn("application/json", hdrs["Content-Type"])

    def test_no_write_provider_means_no_write(self):
        h, s, _ = mk([], write=None)
        self.assertFalse(h.can_write)
        with self.assertRaises(AuthRequired):
            h.send_write("PUT", self.P, self.Q, {"values": [["a"]]})
        self.assertEqual(s.calls, [])

    def test_get_via_send_write_is_refused(self):
        h, s, _ = mk([])
        with self.assertRaises(DisallowedRequest):
            h.send_write("GET", "/v4/spreadsheets/" + SID, None, None)
        self.assertEqual(s.calls, [])

    def test_5xx_is_uncertain_and_not_retried(self):
        h, s, _ = mk([err(503), ok()])
        with self.assertRaises(ServerError) as cm:
            h.send_write("PUT", self.P, self.Q, {"values": [["a"]]})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(s.calls), 1)

    def test_transport_error_is_uncertain_and_not_retried(self):
        h, s, _ = mk([TransportError("timeout"), ok()])
        with self.assertRaises(TransportError) as cm:
            h.send_write("PUT", self.P, self.Q, {"values": [["a"]]})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(s.calls), 1)

    def test_429_on_write_is_retried(self):
        h, s, sl = mk([err(429, "q", None, {"Retry-After": "3"}), ok({"updatedCells": 1})])
        h.send_write("PUT", self.P, self.Q, {"values": [["a"]]})
        self.assertEqual(len(s.calls), 2)
        self.assertGreaterEqual(sl[0], 3)

    def test_4xx_on_write_is_certain_failure(self):
        h, s, _ = mk([err(400, "bad")])
        with self.assertRaises(BadRequest) as cm:
            h.send_write("PUT", self.P, self.Q, {"values": [["a"]]})
        self.assertFalse(cm.exception.uncertain)

    def test_body_size_cap(self):
        h, s, _ = mk([])
        with self.assertRaises(BadRequest):
            h.send_write("PUT", self.P, self.Q, {"values": [["x" * (2 * 1024 * 1024)]]})

    def test_empty_response_body(self):
        h, _s, _ = mk([(200, {}, b"")])
        self.assertEqual(h.send_write("PUT", self.P, self.Q, {"values": [["a"]]}), {})


class TestRateLimiter(unittest.TestCase):
    def test_throttles_after_budget(self):
        now, slept = [0.0], []

        def sleep(d):
            slept.append(d)
            now[0] += d
        rl = RateLimiter(max_calls=3, per_seconds=60, clock=lambda: now[0], sleep=sleep)
        for _ in range(3):
            rl.wait()
        self.assertEqual(slept, [])
        rl.wait()
        self.assertEqual(slept, [60])

    def test_window_slides(self):
        now, slept = [0.0], []
        rl = RateLimiter(max_calls=2, per_seconds=10, clock=lambda: now[0], sleep=slept.append)
        rl.wait()
        now[0] = 11
        rl.wait()
        rl.wait()
        self.assertEqual(slept, [])

    def test_http_uses_limiter(self):
        waits = []

        class L:
            def wait(self):
                waits.append(1)
        s = Script([ok(), ok()])
        h = SheetsHTTP(lambda: RTOK, transport=s, limiter=L())
        h.get_json("/v4/spreadsheets/" + SID)
        h.get_json("/v4/spreadsheets/" + SID)
        self.assertEqual(len(waits), 2)


if __name__ == "__main__":
    unittest.main()
