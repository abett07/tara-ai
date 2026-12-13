import unittest

from tests.helpers import ALICE, B, CONV, MID, TOKEN, TOKEN2, FakeTransport, TransportError, gerr, jr, make, msg
from tara_outlook import (AccessDenied, AuthRequired, BadRequest, DeltaResetRequired, DisallowedRequest, InvalidResponse,
                          NotFound, RateLimited, ResponseTooLarge, ScopeMissing, ServerError, WritesDisabled)
from tara_outlook.http import build_prefer, match_endpoint, url_for


class Allowlist(unittest.TestCase):
    def test_good_urls(self):
        for m, u in (("GET", B + "/me/messages?$top=5&$select=id"), ("GET", B + "/me/mailFolders/inbox/messages"),
                     ("GET", B + "/me/mailFolders('inbox')/messages/delta?$deltatoken=abc"),
                     ("GET", B + "/me/messages/" + MID), ("GET", B + "/me/calendarView?startDateTime=a&endDateTime=b"),
                     ("POST", B + "/me/calendar/getSchedule"), ("POST", B + "/me/sendMail"),
                     ("PATCH", B + "/me/events/abc"), ("GET", B + "/me/messages?$top=10&$skip=10")):
            with self.subTest(u=u):
                match_endpoint(m, u)

    def test_refused(self):
        bad = [("GET", "http://graph.microsoft.com/v1.0/me/messages"), ("GET", "https://evil.example/v1.0/me/messages"),
               ("GET", "https://graph.microsoft.com.evil.example/v1.0/me/messages"),
               ("GET", "https://user:pw@graph.microsoft.com/v1.0/me/messages"),
               ("GET", "https://graph.microsoft.com:444/v1.0/me/messages"),
               ("GET", "https://graph.microsoft.com/beta/me/messages"),
               ("GET", "https://graph.microsoft.com/v1.0/me/messages/../drive"),
               ("GET", "https://graph.microsoft.com/v1.0/me/messages/%2e%2e/x"),
               ("GET", "https://graph.microsoft.com/v1.0/users/x/messages"),
               ("GET", "https://graph.microsoft.com/v1.0/me/drive/root"),
               ("DELETE", B + "/me/messages/" + MID), ("PUT", B + "/me/messages/" + MID),
               ("POST", B + "/me/messages?$top=5"), ("GET", B + "/me/messages?$expand=attachments"),
               ("GET", B + "/me/messages?$top=1&$top=2"), ("GET", B + "/me/sendMail"),
               ("GET", B + "/me/messages#frag"), ("GET", B + "/me/messages/a%2Fb"),
               ("GET", "https://graph.microsoft.com/v1.0/me/messages/" + "a" * 600),
               ("POST", B + "/me/events/abc/cancel"), ("POST", B + "/me/messages/abc/send"),
               ("GET", B + "/me/mailFolders('in/box')/messages")]
        for m, u in bad:
            with self.subTest(m=m, u=u), self.assertRaises(DisallowedRequest):
                match_endpoint(m, u)

    def test_url_building_encodes(self):
        u = url_for("/me/messages", {"$filter": "subject eq 'a b'", "$search": '"x y"'})
        self.assertNotIn(" ", u)
        self.assertNotIn('"x', u)
        match_endpoint("GET", u)

    def test_nonlocal_path_not_reachable_through_get(self):
        o, tr, _ = make()
        with self.assertRaises(DisallowedRequest):
            o.http.get("/me/drive/root")
        self.assertEqual(tr.calls, [])


class Prefer(unittest.TestCase):
    def test_build(self):
        self.assertEqual(build_prefer({"outlook.timezone": "America/Chicago"}), 'outlook.timezone="Central Standard Time"')
        self.assertEqual(build_prefer({"outlook.body-content-type": "text", "odata.maxpagesize": 50}),
                         'outlook.body-content-type="text", odata.maxpagesize=50')
        self.assertIsNone(build_prefer(None))

    def test_refused(self):
        for bad in ({"x": "y"}, {"outlook.body-content-type": 'text"; evil'}, {"odata.maxpagesize": 0},
                    {"odata.maxpagesize": True}, {"outlook.timezone": "Mars/Base"}, {"odata.track-changes": True}):
            with self.subTest(bad=bad), self.assertRaises((DisallowedRequest, ValueError)):
                build_prefer(bad)

    def test_header_sent(self):
        o, tr, _ = make([jr({"value": []})])
        o.http.get("/me/messages", {"$top": "1"}, prefer={"outlook.timezone": "America/Chicago"})
        self.assertEqual(tr.last["headers"]["Prefer"], 'outlook.timezone="Central Standard Time"')


class Retries(unittest.TestCase):
    def test_429_honours_retry_after(self):
        o, tr, sleeps = make([gerr(429, "slow down", "TooManyRequests", headers={"Retry-After": "7"}), jr({"value": []})])
        o.http.get("/me/messages")
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sleeps, [7.0])

    def test_retry_after_http_date(self):
        from email.utils import formatdate
        o, tr, sleeps = make([gerr(429, headers={"Retry-After": formatdate(1_000_000 + 12)}), jr({})])
        o.http.get("/me/messages")
        self.assertAlmostEqual(sleeps[0], 12, delta=1.5)

    def test_retry_after_too_long_surfaces(self):
        o, tr, sleeps = make([gerr(429, "x", "TooManyRequests", rid="r-1", headers={"Retry-After": "3600"})])
        with self.assertRaises(RateLimited) as cm:
            o.http.get("/me/messages")
        self.assertEqual(cm.exception.retry_after, 3600.0)
        self.assertEqual(cm.exception.request_id, "r-1")
        self.assertEqual(sleeps, [])

    def test_gives_up_after_max_retries(self):
        o, tr, sleeps = make([gerr(429, headers={"Retry-After": "1"})] * 4)
        with self.assertRaises(RateLimited):
            o.http.get("/me/messages")
        self.assertEqual(len(tr.calls), 4)
        self.assertEqual(len(sleeps), 3)

    def test_read_retries_5xx_and_transport(self):
        o, tr, sleeps = make([gerr(503), TransportError("net"), jr({"value": []})])
        self.assertEqual(o.http.get("/me/messages"), {"value": []})
        self.assertEqual(len(sleeps), 2)
        self.assertGreater(sleeps[1], sleeps[0])        # exponential backoff

    def test_read_transport_gives_up(self):
        o, tr, _ = make([TransportError("net")] * 4)
        with self.assertRaises(Exception) as cm:
            o.http.get("/me/messages")
        self.assertTrue(cm.exception.retryable)

    def test_401_refreshes_once(self):
        toks = iter([TOKEN, TOKEN2])
        calls = []

        def prov(refresh=False):
            calls.append(refresh)
            return next(toks)
        o, tr, _ = make([gerr(401), jr({"value": []})], token=prov)
        o.http.get("/me/messages")
        self.assertEqual(calls, [False, True])
        self.assertEqual(tr.calls[1]["headers"]["Authorization"], "Bearer " + TOKEN2)

    def test_401_twice_is_auth_required(self):
        o, tr, _ = make([gerr(401), gerr(401)])
        with self.assertRaises(AuthRequired):
            o.http.get("/me/messages")

    def test_no_token_provider(self):
        o, tr, _ = make(token=None)
        with self.assertRaises(AuthRequired):
            o.http.get("/me/messages")
        o, tr, _ = make(token=lambda refresh=False: "")
        with self.assertRaises(AuthRequired):
            o.http.get("/me/messages")

    def test_provider_error_text_not_leaked(self):
        def prov(refresh=False):
            raise RuntimeError("client_secret=TOPSECRET")
        o, tr, _ = make(token=prov)
        with self.assertRaises(AuthRequired) as cm:
            o.http.get("/me/messages")
        self.assertNotIn("TOPSECRET", str(cm.exception))


class Errors(unittest.TestCase):
    def test_mapping(self):
        cases = [(400, BadRequest), (403, AccessDenied), (404, NotFound), (410, NotFound), (500, ServerError)]
        for status, cls in cases:
            with self.subTest(status=status):
                o, tr, _ = make([gerr(status)] * (4 if status == 500 else 1))
                with self.assertRaises(cls):
                    o.http.get("/me/messages")

    def test_delta_gone(self):
        o, tr, _ = make([gerr(410, "state gone", "SyncStateNotFound")])
        with self.assertRaises(DeltaResetRequired):
            o.http.get("/me/mailFolders/inbox/messages/delta")

    def test_error_message_redacted(self):
        o, tr, _ = make([gerr(400, "bad for %s with %s" % (ALICE, TOKEN), "Bad")])
        with self.assertRaises(BadRequest) as cm:
            o.http.get("/me/messages")
        self.assertNotIn(ALICE, str(cm.exception))
        self.assertNotIn(TOKEN, str(cm.exception))

    def test_non_json_error_body(self):
        o, tr, _ = make([(400, {}, b"<html>oops</html>")])
        with self.assertRaises(BadRequest) as cm:
            o.http.get("/me/messages")
        self.assertIn("request failed", str(cm.exception))

    def test_response_too_large(self):
        o, tr, _ = make([(200, {}, b"x" * 5000)], max_response_bytes=1024)
        with self.assertRaises(ResponseTooLarge):
            o.http.get("/me/messages")

    def test_invalid_json(self):
        for body in (b"{not json", b"[1,2]", b"\xff\xfe"):
            o, tr, _ = make([(200, {}, body)])
            with self.subTest(body=body), self.assertRaises(InvalidResponse):
                o.http.get("/me/messages")

    def test_empty_body_ok(self):
        o, tr, _ = make([(200, {}, b"  ")])
        self.assertEqual(o.http.get("/me/messages"), {})


class Guards(unittest.TestCase):
    def test_scope_checked_before_request(self):
        o, tr, _ = make(scopes=["Calendars.Read"])
        with self.assertRaises(ScopeMissing):
            o.http.get("/me/messages")
        self.assertEqual(tr.calls, [])

    def test_get_cannot_reach_write_endpoint_and_vice_versa(self):
        o, tr, _ = make(writes=True)
        with self.assertRaises(DisallowedRequest):
            o.http.get("/me/sendMail")
        with self.assertRaises(DisallowedRequest):
            o.http.post("/me/calendar/getSchedule", {})
        with self.assertRaises(DisallowedRequest):
            o.http.post_read("/me/sendMail", {})
        self.assertEqual(tr.calls, [])

    def test_write_refused_when_writes_disabled(self):
        o, tr, _ = make(writes=False)
        with self.assertRaises(WritesDisabled):
            o.http.post("/me/messages", {})
        self.assertEqual(tr.calls, [])

    def test_next_link_pinned(self):
        o, tr, _ = make()
        exp = o.http.expected("/me/messages")
        with self.assertRaises(DisallowedRequest):
            o.http.get_next(B + "/me/mailFolders/inbox/messages?$skiptoken=x", exp)
        with self.assertRaises(DisallowedRequest):
            o.http.get_next("https://evil.example/v1.0/me/messages?$skiptoken=x", exp)
        self.assertEqual(tr.calls, [])

    def test_loose_pin_allows_folder_id_swap_only(self):
        o, tr, _ = make([jr({"value": []})])
        exp = o.http.expected("/me/mailFolders/inbox/messages", loose=True)
        o.http.get_next(B + "/me/mailFolders('AAMkREALID=')/messages?$skiptoken=x", exp)
        with self.assertRaises(DisallowedRequest):
            o.http.get_next(B + "/me/messages?$skiptoken=x", exp)


class Writes(unittest.TestCase):
    def test_write_not_retried_on_5xx(self):
        o, tr, _ = make([gerr(503)], writes=True)
        with self.assertRaises(ServerError) as cm:
            o.http.post("/me/messages", {"subject": "x"})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_not_retried_on_transport_error(self):
        o, tr, _ = make([TransportError("reset")], writes=True)
        with self.assertRaises(TransportError) as cm:
            o.http.post("/me/messages", {})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_retried_on_429_only(self):
        o, tr, sleeps = make([gerr(429, headers={"Retry-After": "2"}), (202, {}, b"")], writes=True)
        self.assertEqual(o.http.post("/me/messages", {}), {})
        self.assertEqual((len(tr.calls), sleeps), (2, [2.0]))

    def test_write_body_is_json(self):
        o, tr, _ = make([jr({"id": "x"})], writes=True)
        o.http.post("/me/messages", {"subject": "h\u00e9llo"})
        self.assertEqual(tr.last["body"], {"subject": "h\u00e9llo"})
        self.assertIn("application/json", tr.last["headers"]["Content-Type"])


if __name__ == "__main__":
    unittest.main()
