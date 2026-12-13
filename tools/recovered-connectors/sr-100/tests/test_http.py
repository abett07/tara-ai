"""SlackHTTP: pagination-agnostic transport layer: 429 Retry-After, ok:false mapping, retries, secrets."""
import json
import unittest
import urllib.error
from unittest import mock

from helpers import *  # noqa: F401,F403
from tara_slack import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, MissingScope, NotFound,
                        NotInChannel, RateLimited, ServerError, SlackError, SlackHTTP, TransportError, UnsafeToken)
from tara_slack.http import JSON_CAP, parse_retry_after, urllib_transport


def mk(responses, provider=None, sleeps=None, **kw):
    tr = FakeTransport(responses)
    sleeps = [] if sleeps is None else sleeps
    kw.setdefault("rand", lambda: 0.0)
    return SlackHTTP(provider or Provider(), transport=tr, sleep=sleeps.append, **kw), tr, sleeps


class Basics(unittest.TestCase):
    def test_get_with_bearer_header_and_no_token_in_url(self):
        h, tr, _ = mk([ok({"team": "T"})])
        self.assertEqual(h.call("auth.test")["team"], "T")
        c = tr.calls[0]
        self.assertEqual(c["method"], "GET")
        self.assertEqual(c["url"], "https://slack.com/api/auth.test")
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertNotIn(TOKEN, c["url"])
        self.assertTrue(c["headers"]["User-Agent"].startswith("tara-slack-ro"))

    def test_params_cleaned(self):
        h, tr, _ = mk([ok()])
        h.call("conversations.history", {"channel": CH, "limit": 15, "inclusive": True, "oldest": None, "latest": "5.0"})
        self.assertEqual(tr.q(), {"channel": CH, "limit": "15", "inclusive": "true", "latest": "5.0"})
        h, tr, _ = mk([ok()])
        h.call("conversations.list", {"exclude_archived": False})
        self.assertEqual(tr.q(), {"exclude_archived": "false"})

    def test_provider_object_with_get_token(self):
        class P:
            def get_token(self, refresh=False):
                return TOKEN
        h, tr, _ = mk([ok()], provider=P())
        h.call("auth.test")
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], "Bearer " + TOKEN)
        with self.assertRaises(TypeError):
            SlackHTTP(42)

    def test_disallowed_never_touches_token_or_network(self):
        p = Provider()
        h, tr, _ = mk([ok()], provider=p)
        for name, params in (("chat.postMessage", {"channel": CH, "text": "x"}), ("users.info", {"user": "U1", "token": "x"}),
                             ("conversations.history", {"channel": CH, "text": "x"}), ("../auth.test", None)):
            with self.assertRaises(DisallowedRequest):
                h.call(name, params)
        self.assertEqual(tr.calls, [])
        self.assertEqual(p.calls, [])

    def test_urllib_transport_maps_network_errors(self):
        with mock.patch("urllib.request.OpenerDirector.open", side_effect=urllib.error.URLError("no route")):
            with self.assertRaises(TransportError) as c:
                urllib_transport("GET", "https://slack.com/api/auth.test", {}, 1, 10)
        self.assertNotIn("no route", str(c.exception))

    def test_parse_retry_after(self):
        self.assertEqual(parse_retry_after("30"), 30.0)
        self.assertEqual(parse_retry_after(3), 3.0)
        for bad in (None, "", "soon", "-4"):
            self.assertIsNone(parse_retry_after(bad))


class ErrorMapping(unittest.TestCase):
    def test_codes_map_to_classes(self):
        table = {"invalid_auth": AuthRequired, "not_authed": AuthRequired, "token_revoked": AuthRequired,
                 "account_inactive": AuthRequired, "missing_scope": MissingScope, "not_allowed_token_type": MissingScope,
                 "not_in_channel": NotInChannel, "channel_not_found": NotFound, "thread_not_found": NotFound,
                 "message_not_found": NotFound, "user_not_found": NotFound, "invalid_cursor": BadRequest,
                 "invalid_ts_oldest": BadRequest, "invalid_ts_latest": BadRequest, "invalid_limit": BadRequest,
                 "method_not_supported_for_channel_type": BadRequest, "no_permission": AccessDenied,
                 "ekm_access_denied": AccessDenied, "team_access_not_granted": AccessDenied,
                 "access_denied": AccessDenied}
        for code, cls in table.items():
            h, _, _ = mk([fail(code)])
            with self.assertRaises(cls, msg=code) as c:
                h.call("auth.test")
            self.assertEqual(c.exception.slack_error, code)
            self.assertIn(code, str(c.exception))

    def test_not_in_channel_hint_says_invite_and_never_join(self):
        h, _, _ = mk([fail("not_in_channel")])
        with self.assertRaises(NotInChannel) as c:
            h.call("auth.test")
        self.assertIn("invite", str(c.exception))
        self.assertIn("never joins", str(c.exception))

    def test_unknown_code_is_generic_and_sanitized(self):
        h, _, _ = mk([fail("brand_new_error"), fail("<script>alert(1) xoxb-LEAK-1234"), fail(None)])
        with self.assertRaises(SlackError) as c:
            h.call("auth.test")
        self.assertEqual(c.exception.slack_error, "brand_new_error")
        for _ in range(2):
            with self.assertRaises(SlackError) as c:
                h.call("auth.test")
            self.assertEqual(c.exception.slack_error, "unknown_error")
            self.assertNotIn("LEAK", str(c.exception))

    def test_missing_scope_reports_needed_and_provided(self):
        h, _, _ = mk([fail("missing_scope", needed="channels:history", provided="channels:read,users:read")])
        with self.assertRaises(MissingScope) as c:
            h.call("auth.test")
        self.assertEqual(c.exception.needed, ("channels:history",))
        self.assertEqual(c.exception.provided, ("channels:read", "users:read"))
        self.assertIn("channels:history", str(c.exception))

    def test_missing_scope_ignores_junk_scope_text(self):
        h, _, _ = mk([fail("missing_scope", needed="<b>x</b>,ok:scope", provided=7)])
        with self.assertRaises(MissingScope) as c:
            h.call("auth.test")
        self.assertEqual(c.exception.needed, ("ok:scope",))
        self.assertEqual(c.exception.provided, ())

    def test_non_json_and_http_status_fallbacks(self):
        for status, cls in ((401, AuthRequired), (403, AccessDenied), (404, NotFound), (418, SlackError), (200, SlackError)):
            h, _, _ = mk([raw(status, b"<html>nope</html>")])
            with self.assertRaises(cls, msg=status):
                h.call("auth.test")
        h, _, _ = mk([raw(200, b"[1,2]"), raw(200, b"\xff\xfe")])
        for _ in range(2):
            with self.assertRaises(SlackError):
                h.call("auth.test")

    def test_ok_true_with_error_status_is_not_success(self):
        h, _, _ = mk([(400, {}, json.dumps({"ok": True}).encode())])
        with self.assertRaises(SlackError):
            h.call("auth.test")

    def test_oversize_body_rejected(self):
        h, tr, _ = mk([raw(200, b"x" * (JSON_CAP + 1))])
        with self.assertRaises(SlackError):
            h.call("auth.test")
        self.assertEqual(tr.calls[0]["max_bytes"], JSON_CAP)


class RetryAfter(unittest.TestCase):
    def test_429_honors_retry_after_then_succeeds(self):
        h, tr, sl = mk([raw(429, b"", {"Retry-After": "7"}), ok({"x": 1})])
        self.assertEqual(h.call("auth.test")["x"], 1)
        self.assertEqual(sl, [7.0])
        self.assertEqual(len(tr.calls), 2)

    def test_header_name_case_insensitive_and_jitter_added(self):
        h, _, sl = mk([raw(429, b"", {"retry-after": "2"}), ok()], rand=lambda: 1.0, base_delay=0.5)
        h.call("auth.test")
        self.assertEqual(sl, [2.5])

    def test_ok_false_ratelimited_on_200_is_retried(self):
        h, _, sl = mk([fail("ratelimited", {"Retry-After": "3"}), ok()])
        h.call("auth.test")
        self.assertEqual(sl, [3.0])

    def test_exhausted_raises_rate_limited_with_retry_after(self):
        h, tr, sl = mk([raw(429, b"", {"Retry-After": "1"})] * 10, max_retries=3)
        with self.assertRaises(RateLimited) as c:
            h.call("auth.test")
        self.assertEqual(len(sl), 3)
        self.assertEqual(len(tr.calls), 4)
        self.assertEqual(c.exception.retry_after, 1.0)

    def test_retry_after_above_cap_raises_without_sleeping(self):
        h, tr, sl = mk([raw(429, b"", {"Retry-After": "300"}), ok()], max_retry_after=120)
        with self.assertRaises(RateLimited) as c:
            h.call("auth.test")
        self.assertEqual(sl, [])
        self.assertEqual(len(tr.calls), 1)
        self.assertEqual(c.exception.retry_after, 300.0)

    def test_missing_or_bad_retry_after_uses_exponential_backoff(self):
        h, _, sl = mk([raw(429), raw(429, b"", {"Retry-After": "soon"}), raw(429), ok()], base_delay=0.5)
        h.call("auth.test")
        self.assertEqual(sl, [0.5, 1.0, 2.0])

    def test_5xx_retried_then_server_error(self):
        h, _, sl = mk([raw(503), raw(500), ok()])
        h.call("auth.test")
        self.assertEqual(len(sl), 2)
        h, _, sl = mk([raw(502)] * 9, max_retries=2)
        with self.assertRaises(ServerError):
            h.call("auth.test")
        self.assertEqual(len(sl), 2)

    def test_retryable_ok_false_codes(self):
        for code in ("service_unavailable", "internal_error", "fatal_error", "request_timeout"):
            h, tr, sl = mk([fail(code), ok()])
            h.call("auth.test")
            self.assertEqual(len(sl), 1, code)
        h, _, _ = mk([fail("internal_error")] * 9, max_retries=1)
        with self.assertRaises(ServerError):
            h.call("auth.test")

    def test_non_retryable_errors_are_not_retried(self):
        for code in ("invalid_auth", "channel_not_found", "not_in_channel", "missing_scope"):
            h, tr, sl = mk([fail(code), ok()])
            with self.assertRaises(SlackError):
                h.call("auth.test")
            self.assertEqual((len(tr.calls), sl), (1, []), code)

    def test_transport_errors_retried_then_raised(self):
        h, _, sl = mk([TransportError("x"), ok()])
        h.call("auth.test")
        self.assertEqual(len(sl), 1)
        h, _, sl = mk([TransportError("x")] * 9, max_retries=2)
        with self.assertRaises(TransportError):
            h.call("auth.test")
        self.assertEqual(len(sl), 2)


class Tokens(unittest.TestCase):
    def test_token_expired_refreshes_once(self):
        p = Provider()
        h, tr, _ = mk([fail("token_expired"), ok()], provider=p)
        h.call("auth.test")
        self.assertEqual(p.calls, [False, True])
        self.assertEqual(tr.calls[1]["headers"]["Authorization"], "Bearer xoxb-FAKE-REFRESHED-1111")
        h, _, _ = mk([fail("token_expired"), fail("token_expired")], provider=Provider())
        with self.assertRaises(AuthRequired):
            h.call("auth.test")

    def test_invalid_auth_does_not_refresh(self):
        p = Provider()
        h, _, _ = mk([fail("invalid_auth")], provider=p)
        with self.assertRaises(AuthRequired):
            h.call("auth.test")
        self.assertEqual(p.calls, [False])

    def test_provider_without_refresh_param(self):
        calls = []
        def p():
            calls.append(1)
            return TOKEN
        h, _, _ = mk([fail("token_expired"), ok()], provider=p)
        with self.assertRaises(AuthRequired):
            h.call("auth.test")
        self.assertEqual(len(calls), 1)

    def test_provider_failure_message_dropped(self):
        def p(refresh=False):
            raise RuntimeError("boom xoxb-LEAKED-SECRET-9999")
        h, tr, _ = mk([ok()], provider=p)
        with self.assertRaises(AuthRequired) as c:
            h.call("auth.test")
        self.assertNotIn("LEAKED", str(c.exception))
        self.assertIn("RuntimeError", str(c.exception))
        self.assertEqual(tr.calls, [])

    def test_bad_tokens_rejected_before_network(self):
        for bad in ("", "   ", None, 12, "xox b-1", "xoxb-1\r\nX-Evil: 1", "xapp-1-A0-123-abcdef", "x" * 600):
            h, tr, _ = mk([ok()], provider=lambda refresh=False, b=bad: b)
            with self.assertRaises(AuthRequired, msg=repr(bad)):
                h.call("auth.test")
            self.assertEqual(tr.calls, [])


class Secrets(unittest.TestCase):
    def test_token_never_in_exceptions_or_logs(self):
        codes = ["invalid_auth", "not_in_channel", "missing_scope", "ratelimited", "weird"]
        with self.assertLogs("tara_slack", level="DEBUG") as logs:
            for code in codes:
                h, _, _ = mk([fail(code, needed="channels:history")] * 9, max_retries=1)
                try:
                    h.call("conversations.history", {"channel": CH})
                except SlackError as e:
                    self.assertNotIn(TOKEN, str(e))
                    self.assertNotIn("xoxb", str(e))
        text = "\n".join(logs.output)
        self.assertNotIn(TOKEN, text)
        self.assertNotIn("Bearer", text)
        self.assertIn("conversations.history", text)

    def test_http_failure_bodies_are_not_echoed(self):
        h, _, _ = mk([raw(500, b"internal: " + TOKEN.encode())] * 9, max_retries=0)
        with self.assertRaises(ServerError) as c:
            h.call("auth.test")
        self.assertNotIn("internal:", str(c.exception))
        self.assertNotIn(TOKEN, str(c.exception))


class ScopeHeader(unittest.TestCase):
    def test_scopes_header_recorded(self):
        h, _, _ = mk([ok(headers={"X-OAuth-Scopes": "channels:read, users:read,<bad>"})])
        h.call("auth.test")
        self.assertEqual(h.last_scopes, ["channels:read", "users:read"])

    def test_missing_header_leaves_unknown(self):
        h, _, _ = mk([ok()])
        h.call("auth.test")
        self.assertIsNone(h.last_scopes)

    def test_forbid_write_scopes(self):
        h, _, _ = mk([ok(headers={"x-oauth-scopes": "channels:history,chat:write"})], forbid_write_scopes=True)
        with self.assertRaises(UnsafeToken) as c:
            h.call("auth.test")
        self.assertIn("chat:write", str(c.exception))
        h, _, _ = mk([ok(headers={"x-oauth-scopes": READ_SCOPES})], forbid_write_scopes=True)
        h.call("auth.test")
        h, _, _ = mk([ok(headers={"x-oauth-scopes": "chat:write"})])      # off by default
        h.call("auth.test")


if __name__ == "__main__":
    unittest.main()
