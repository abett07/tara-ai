import io
import logging
import unittest
from unittest import mock

from helpers import (B, CHAN, CHAT, MSG, TEAM, TEAM2, TOKEN, TOKEN2, Clock, FakeTransport, Provider, gerr, jr, make)
from tara_teams import (AccessDenied, AuthRequired, BadRequest, Conflict, DisallowedRequest, InvalidResponse,
                        NotFound, RateLimited, ResponseTooLarge, ScopeMissing, ServerError, TeamsError,
                        TransportError, WritesDisabled, match_endpoint)
from tara_teams import http as H
from tara_teams.http import url_for


class MatchEndpoint(unittest.TestCase):
    def ok(self, method, url, name):
        self.assertEqual(match_endpoint(method, url)[0].name, name)

    def test_allowed_shapes(self):
        self.ok("GET", B + "/me/joinedTeams", "joined_teams")
        self.ok("GET", B + "/teams/%s/channels" % TEAM, "channels")
        self.ok("GET", B + "/teams/%s/channels/%s/messages?$top=20" % (TEAM, CHAN), "channel_messages")
        self.ok("GET", B + "/teams/%s/channels/%s/messages/%s" % (TEAM, CHAN, MSG), "channel_message")
        self.ok("GET", B + "/teams/%s/channels/%s/messages/%s/replies?$top=5" % (TEAM, CHAN, MSG), "channel_replies")
        self.ok("GET", B + "/me/chats?$top=5&$filter=chatType eq 'group'", "chats")
        self.ok("GET", B + "/chats/%s/messages?$orderby=lastModifiedDateTime desc" % CHAT, "chat_messages")
        self.ok("POST", B + "/teams/%s/channels/%s/messages" % (TEAM, CHAN), "channel_post")
        self.ok("POST", B + "/teams/%s/channels/%s/messages/%s/replies" % (TEAM, CHAN, MSG), "channel_reply_post")
        self.ok("POST", B + "/chats/%s/messages" % CHAT, "chat_post")

    def test_percent_encoded_ids_in_next_links_are_accepted_once(self):
        self.ok("GET", B + "/chats/19%3afake_chat_0001%40thread.v2/messages", "chat_messages")

    def test_rejects(self):
        bad = [("GET", "http://graph.microsoft.com/v1.0/me/joinedTeams"),
               ("GET", "https://graph.microsoft.us/v1.0/me/joinedTeams"),
               ("GET", "https://evil.example.com/v1.0/me/joinedTeams"),
               ("GET", "https://graph.microsoft.com:8443/v1.0/me/joinedTeams"),
               ("GET", "https://user:pw@graph.microsoft.com/v1.0/me/joinedTeams"),
               ("GET", "https://graph.microsoft.com.evil.example/v1.0/me/joinedTeams"),
               ("GET", "https://graph.microsoft.com/beta/me/joinedTeams"),
               ("GET", "https://graph.microsoft.com/v1.0/me/joinedTeams#frag"),
               ("GET", "https://graph.microsoft.com/v1.0/me/messages"),
               ("GET", "https://graph.microsoft.com/v1.0/me/chats?$expand=members"),
               ("GET", "https://graph.microsoft.com/v1.0/me/chats?$top=1&$top=2"),
               ("GET", "https://graph.microsoft.com/v1.0/teams/%s/channels/../messages" % TEAM),
               ("GET", "https://graph.microsoft.com/v1.0/chats/a%252Fb/messages"),
               ("GET", "https://graph.microsoft.com/v1.0/chats/a%2Fb/messages"),
               ("POST", "https://graph.microsoft.com/v1.0/me/chats"),
               ("DELETE", "https://graph.microsoft.com/v1.0/chats/%s/messages" % CHAT),
               ("PATCH", "https://graph.microsoft.com/v1.0/chats/%s/messages/%s" % (CHAT, MSG)),
               ("GET", "https://graph.microsoft.com/v1.0/chats/%s/messages/%s/softDelete" % (CHAT, MSG)),
               ("GET", "https://graph.microsoft.com/v1.0/me/joinedTeams/" + "x" * 5000)]
        for m, u in bad:
            with self.subTest(u=u, m=m):
                with self.assertRaises(DisallowedRequest):
                    match_endpoint(m, u)

    def test_url_for_keeps_ids_and_encodes_filter(self):
        u = url_for("/chats/%s/messages" % CHAT, {"$top": "5", "$filter": "lastModifiedDateTime gt 2026-12-01T00:00:00Z"})
        self.assertIn("/chats/" + CHAT + "/messages?", u)
        self.assertIn("$top=5", u)
        self.assertIn("%20gt%20", u)
        self.assertEqual(match_endpoint("GET", u)[0].name, "chat_messages")


class ReadPath(unittest.TestCase):
    def test_bearer_header_and_no_body(self):
        t, tr, _s, _p = make([jr({"value": []})])
        t.http.get("/me/joinedTeams")
        self.assertEqual(tr.last["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertEqual(tr.last["method"], "GET")
        self.assertIsNone(tr.last["body"])
        self.assertEqual(tr.last["url"], B + "/me/joinedTeams")

    def test_missing_scope_blocks_before_token_or_network(self):
        t, tr, _s, prov = make([], scopes=["Chat.Read"])
        with self.assertRaises(ScopeMissing):
            t.http.get("/me/joinedTeams")
        self.assertEqual(prov.calls, [])
        self.assertEqual(tr.calls, [])

    def test_scope_names_are_case_insensitive_and_accept_uri_form(self):
        t, tr, _s, _p = make([jr({"value": []})], scopes=["HTTPS://graph.microsoft.com/team.readbasic.all"])
        t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 1)

    def test_higher_privileged_scope_also_satisfies(self):
        t, tr, _s, _p = make([jr({"value": []})], scopes=["Group.Read.All"])
        t.http.get("/teams/%s/channels" % TEAM)
        self.assertEqual(len(tr.calls), 1)

    def test_401_refreshes_once_then_succeeds(self):
        t, tr, _s, prov = make([gerr(401, "expired", "InvalidAuthenticationToken"), jr({"value": []})])
        t.http.get("/me/joinedTeams")
        self.assertEqual(prov.calls, [False, True])
        self.assertEqual(tr.calls[1]["headers"]["Authorization"], "Bearer " + TOKEN2)

    def test_401_twice_is_auth_required(self):
        t, tr, _s, _p = make([gerr(401), gerr(401)])
        with self.assertRaises(AuthRequired):
            t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 2)

    def test_provider_failure_does_not_leak_message(self):
        def boom(refresh=False):
            raise RuntimeError("secret " + TOKEN)
        t, _tr, _s, _p = make([], provider=boom)
        with self.assertRaises(AuthRequired) as cm:
            t.http.get("/me/joinedTeams")
        self.assertNotIn(TOKEN, str(cm.exception))

    def test_empty_token_is_auth_required(self):
        t, _tr, _s, _p = make([], provider=lambda refresh=False: "  ")
        with self.assertRaises(AuthRequired):
            t.http.get("/me/joinedTeams")


class Retries(unittest.TestCase):
    def test_429_retry_after_seconds(self):
        t, tr, sleeps, _p = make([gerr(429, "slow", "TooManyRequests", headers={"Retry-After": "7"}), jr({"value": []})])
        t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 2)
        self.assertGreaterEqual(sleeps[0], 7)

    def test_503_retries_with_backoff_then_gives_up(self):
        t, tr, sleeps, _p = make([gerr(503)] * 4)
        with self.assertRaises(ServerError) as cm:
            t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 4)
        self.assertEqual(sleeps, [0.5, 1.0, 2.0])
        self.assertTrue(cm.exception.retryable)

    def test_retry_after_longer_than_cap_is_returned_not_slept(self):
        t, tr, sleeps, _p = make([gerr(429, "slow", headers={"Retry-After": "600"})])
        with self.assertRaises(RateLimited) as cm:
            t.http.get("/me/joinedTeams")
        self.assertEqual(sleeps, [])
        self.assertEqual(cm.exception.retry_after, 600.0)
        self.assertEqual(len(tr.calls), 1)

    def test_retry_after_http_date(self):
        clock = Clock(1_800_000_000.0)
        import email.utils
        date = email.utils.formatdate(1_800_000_000.0 + 12, usegmt=True)
        tr = FakeTransport([gerr(429, headers={"Retry-After": date}), jr({"value": []})])
        sleeps = []
        from tara_teams import TeamsConfig, create_teams
        cfg = TeamsConfig(enabled=True, token_provider=Provider(), granted_scopes=["Team.ReadBasic.All"])
        create_teams(cfg, transport=tr, sleep=sleeps.append, rand=lambda: 0.0, clock=clock).http.get("/me/joinedTeams")
        self.assertAlmostEqual(sleeps[0], 12, delta=1.01)

    def test_garbage_retry_after_is_ignored(self):
        t, _tr, sleeps, _p = make([gerr(503, headers={"Retry-After": "soon-ish"}), jr({"value": []})])
        t.http.get("/me/joinedTeams")
        self.assertEqual(sleeps, [0.5])

    def test_transport_error_retries_then_raises(self):
        t, tr, sleeps, _p = make([TransportError("x")] * 4)
        with self.assertRaises(TransportError):
            t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 4)

    def test_transport_error_then_success(self):
        t, tr, _s, _p = make([TransportError("x"), jr({"value": []})])
        t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 2)

    def test_non_retryable_status_is_not_retried(self):
        t, tr, _s, _p = make([gerr(404, "gone")])
        with self.assertRaises(NotFound):
            t.http.get("/me/joinedTeams")
        self.assertEqual(len(tr.calls), 1)


class ErrorMapping(unittest.TestCase):
    def check(self, status, cls, code=None):
        t, _tr, _s, _p = make([gerr(status, "msg " + TOKEN, code, rid="req-1234")] * 1)
        with self.assertRaises(cls) as cm:
            t.http.get("/me/joinedTeams")
        self.assertNotIn(TOKEN, str(cm.exception))
        self.assertEqual(cm.exception.request_id, "req-1234")
        return cm.exception

    def test_mapping(self):
        e = self.check(403, AccessDenied, "Forbidden")
        self.assertIn("consent", str(e))
        self.check(400, BadRequest, "BadRequest")
        self.check(404, NotFound, "ResourceNotFound")
        self.check(410, NotFound)
        self.check(409, Conflict)
        self.check(423, Conflict)
        self.check(413, BadRequest)
        self.check(418, TeamsError)

    def test_error_code_in_message(self):
        e = self.check(404, NotFound, "ResourceNotFound")
        self.assertIn("ResourceNotFound", str(e))

    def test_non_json_error_body(self):
        t, _tr, _s, _p = make([(400, {}, b"<html>nope</html>")])
        with self.assertRaises(BadRequest) as cm:
            t.http.get("/me/joinedTeams")
        self.assertIn("request failed", str(cm.exception))

    def test_string_error_and_bad_inner(self):
        t, _tr, _s, _p = make([jr({"error": "plain"}, 400), jr({"error": {"message": "m", "innerError": "x", "code": 5}}, 400)])
        with self.assertRaises(BadRequest):
            t.http.get("/me/joinedTeams")
        with self.assertRaises(BadRequest) as cm:
            t.http.get("/me/joinedTeams")
        self.assertIsNone(cm.exception.request_id)

    def test_email_in_error_is_masked(self):
        t, _tr, _s, _p = make([gerr(403, "user alice@contoso.com lacks access")])
        with self.assertRaises(AccessDenied) as cm:
            t.http.get("/me/joinedTeams")
        self.assertNotIn("alice@contoso.com", str(cm.exception))


class ResponseHandling(unittest.TestCase):
    def test_invalid_json(self):
        t, _tr, _s, _p = make([(200, {}, b"{nope")])
        with self.assertRaises(InvalidResponse):
            t.http.get("/me/joinedTeams")

    def test_non_object_json(self):
        t, _tr, _s, _p = make([(200, {}, b"[1,2]")])
        with self.assertRaises(InvalidResponse):
            t.http.get("/me/joinedTeams")

    def test_empty_body_is_empty_dict(self):
        t, _tr, _s, _p = make([(200, {}, b"")])
        self.assertEqual(t.http.get("/me/joinedTeams"), {})

    def test_too_large(self):
        t, _tr, _s, _p = make([(200, {}, b"x" * 2048)], max_response_bytes=1024)
        with self.assertRaises(ResponseTooLarge):
            t.http.get("/me/joinedTeams")

    def test_max_bytes_passed_to_transport(self):
        t, tr, _s, _p = make([jr({})], max_response_bytes=5000)
        t.http.get("/me/joinedTeams")
        self.assertEqual(tr.last["max_bytes"], 5000)


class NextLinks(unittest.TestCase):
    def setUp(self):
        self.t, self.tr, _s, _p = make([jr({"value": []})] * 3)
        self.path = "/teams/%s/channels/%s/messages" % (TEAM, CHAN)
        self.expect = self.t.http.expected(self.path)

    def test_same_endpoint_same_ids_ok(self):
        self.t.http.get_next(B + self.path + "?$top=2&$skiptoken=abc", self.expect)
        self.assertEqual(len(self.tr.calls), 1)

    def test_other_team_rejected(self):
        with self.assertRaises(DisallowedRequest):
            self.t.http.get_next(B + "/teams/%s/channels/%s/messages?$top=2" % (TEAM2, CHAN), self.expect)
        self.assertEqual(self.tr.calls, [])

    def test_other_endpoint_rejected(self):
        with self.assertRaises(DisallowedRequest):
            self.t.http.get_next(B + "/me/chats?$top=2", self.expect)

    def test_other_host_rejected_token_not_sent(self):
        with self.assertRaises(DisallowedRequest):
            self.t.http.get_next("https://evil.example.com" + "/v1.0" + self.path, self.expect)
        self.assertEqual(self.tr.calls, [])

    def test_unknown_query_param_rejected(self):
        with self.assertRaises(DisallowedRequest):
            self.t.http.get_next(B + self.path + "?$expand=replies", self.expect)


class Writes(unittest.TestCase):
    def post(self, t):
        return t.http.post("/chats/%s/messages" % CHAT, {"body": {"content": "x"}})

    def test_writes_disabled_before_token(self):
        t, tr, _s, prov = make([], writes=False)
        with self.assertRaises(WritesDisabled):
            self.post(t)
        self.assertEqual((prov.calls, tr.calls), ([], []))

    def test_429_is_retried_for_writes(self):
        t, tr, sleeps, _p = make([gerr(429, headers={"Retry-After": "2"}), jr({"id": "1"}, 201)], writes=True)
        self.assertEqual(self.post(t)["id"], "1")
        self.assertEqual(len(tr.calls), 2)
        self.assertGreaterEqual(sleeps[0], 2)
        self.assertEqual(tr.last["headers"]["Content-Type"], "application/json; charset=utf-8")

    def test_503_not_retried_and_marked_uncertain(self):
        t, tr, _s, _p = make([gerr(503)], writes=True)
        with self.assertRaises(ServerError) as cm:
            self.post(t)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_network_error_during_write_is_uncertain_not_retried(self):
        t, tr, _s, _p = make([TransportError("x")], writes=True)
        with self.assertRaises(TransportError) as cm:
            self.post(t)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_403_on_write_is_not_uncertain(self):
        t, _tr, _s, _p = make([gerr(403)], writes=True)
        with self.assertRaises(AccessDenied) as cm:
            self.post(t)
        self.assertFalse(cm.exception.uncertain)

    def test_post_cannot_target_a_read_endpoint(self):
        t, tr, _s, _p = make([], writes=True)
        with self.assertRaises(DisallowedRequest):
            t.http.post("/me/joinedTeams", {})
        self.assertEqual(tr.calls, [])

    def test_get_cannot_target_a_write_only_endpoint(self):
        t, tr, _s, _p = make([], writes=True)
        with self.assertRaises(DisallowedRequest):
            t.http.get("/me/messages")
        self.assertEqual(tr.calls, [])


class Logging(unittest.TestCase):
    def test_debug_log_has_endpoint_name_only(self):
        buf = io.StringIO()
        h = logging.StreamHandler(buf)
        lg = logging.getLogger("tara_teams")
        lg.addHandler(h)
        lg.setLevel(logging.DEBUG)
        try:
            t, _tr, _s, _p = make([jr({"value": []})])
            t.http.get("/teams/%s/channels" % TEAM)
        finally:
            lg.removeHandler(h)
            lg.setLevel(logging.NOTSET)
        out = buf.getvalue()
        self.assertIn("channels", out)
        for secret in (TOKEN, TEAM, "graph.microsoft.com"):
            self.assertNotIn(secret, out)


class DefaultTransport(unittest.TestCase):
    def test_redirects_disabled_and_no_network(self):
        seen = {}

        class Resp:
            status = 200
            headers = {"X": "y"}

            def read(self, n):
                seen["n"] = n
                return b"{}"

            def close(self):
                pass

        class Opener:
            def open(self, req, timeout=None):
                seen["req"], seen["timeout"] = req, timeout
                return Resp()

        def fake_build(*handlers):
            seen["handlers"] = handlers
            return Opener()
        with mock.patch("urllib.request.build_opener", fake_build):
            st, hd, body = H.urllib_transport("GET", B + "/me/joinedTeams", {"Authorization": "Bearer x"}, 9, 100)
        self.assertEqual((st, body, seen["n"], seen["timeout"]), (200, b"{}", 101, 9))
        redirect = seen["handlers"][0]()
        self.assertIsNone(redirect.redirect_request(None, None, 302, "Found", {}, "https://evil.example.com/"))

    def test_urlerror_becomes_transport_error_without_details(self):
        import urllib.error

        class Opener:
            def open(self, *a, **k):
                raise urllib.error.URLError("dns failure for " + TOKEN)
        with mock.patch("urllib.request.build_opener", lambda *h: Opener()):
            with self.assertRaises(TransportError) as cm:
                H.urllib_transport("GET", B + "/me/joinedTeams", {}, 1, 10)
        self.assertNotIn(TOKEN, str(cm.exception))


if __name__ == "__main__":
    unittest.main()
