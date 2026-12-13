import unittest

from tara_push import PushConfig
from tara_push.errors import ConnectFailed, TimedOut, TlsFailed, TransportError
from tara_push.models import OutMessage
from tara_push.sender import Sender, parse_retry_after
from tests.helpers import FakeTransport, cfg_kwargs, new_clock

MSG = OutMessage("t", "b", 3)


def sender(script, **kw):
    clock = new_clock()
    tr = FakeTransport(script)
    return Sender(PushConfig(**cfg_kwargs(**kw)), tr, clock, clock.sleep, {}), tr, clock


class RetryAfterTests(unittest.TestCase):
    def test_parse(self):
        self.assertEqual(parse_retry_after({"Retry-After": "7"}), 7.0)
        self.assertEqual(parse_retry_after({"retry-after": "2.5"}), 2.5)
        for v in ("soon", "-1", "999999", "Wed, 21 Oct 2026 07:28:00 GMT"):
            self.assertIsNone(parse_retry_after({"Retry-After": v}))
        self.assertIsNone(parse_retry_after({}))
        self.assertIsNone(parse_retry_after(None))


class SenderTests(unittest.TestCase):
    def test_success_first_try(self):
        s, tr, c = sender([(200, {})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"], r["http_status"]), ("sent", 1, 200))
        self.assertEqual(len(tr.calls), 1)

    def test_retry_connect_failed_with_backoff(self):
        s, tr, c = sender([ConnectFailed("x"), ConnectFailed("x"), (200, {})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"]), ("sent", 3))
        self.assertEqual(c.slept, [1.0, 2.0])

    def test_connect_failed_exhausts_retries(self):
        s, tr, c = sender([ConnectFailed("x")])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"], r["error_code"]), ("failed", 3, "connect_failed"))

    def test_backoff_capped(self):
        s, tr, c = sender([ConnectFailed("x")], max_retries=4, backoff_base=10, backoff_max=15)
        s.send(MSG)
        self.assertEqual(c.slept, [10, 15, 15, 15])

    def test_429_retry_after_honored(self):
        s, tr, c = sender([(429, {"Retry-After": "5"}), (200, {})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"]), ("sent", 2))
        self.assertEqual(c.slept, [5.0])

    def test_429_long_retry_after_not_waited(self):
        s, tr, c = sender([(429, {"Retry-After": "600"})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["error_code"], r["retry_after"]), ("failed", "rate_limited", 600.0))
        self.assertEqual((len(tr.calls), c.slept), (1, []))

    def test_503_retried_then_gives_up(self):
        s, tr, c = sender([(503, {})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["error_code"], r["attempts"]), ("failed", "unavailable", 3))

    def test_timeout_is_uncertain_and_not_retried(self):
        s, tr, c = sender([TimedOut("x"), (200, {})])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["error_code"]), ("uncertain", "timed_out"))
        self.assertEqual(len(tr.calls), 1)

    def test_500_502_504_uncertain_not_retried(self):
        for code in (500, 502, 504):
            s, tr, c = sender([(code, {}), (200, {})])
            r = s.send(MSG)
            self.assertEqual((r["status"], r["http_status"]), ("uncertain", code))
            self.assertEqual(len(tr.calls), 1)

    def test_generic_transport_error_uncertain(self):
        s, tr, c = sender([TransportError("x")])
        self.assertEqual(s.send(MSG)["status"], "uncertain")

    def test_tls_failure_failed_not_retried(self):
        s, tr, c = sender([TlsFailed("x")])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"], len(tr.calls)), ("failed", 1, 1))

    def test_unknown_exception_uncertain_and_message_dropped(self):
        s, tr, c = sender([RuntimeError("secret https://h/topic")])
        r = s.send(MSG)
        self.assertEqual((r["status"], r["error_code"]), ("uncertain", "transport_exception"))
        self.assertNotIn("secret", repr(r))

    def test_auth_failure(self):
        for code in (401, 403):
            s, tr, c = sender([(code, {})])
            r = s.send(MSG)
            self.assertEqual((r["status"], r["error_code"]), ("failed", "auth_failed"))
            self.assertEqual(len(tr.calls), 1)

    def test_other_4xx_rejected(self):
        s, tr, c = sender([(400, {})])
        self.assertEqual(s.send(MSG)["error_code"], "rejected")

    def test_missing_gotify_token_fails_without_network(self):
        s, tr, c = sender([(200, {})], backend="gotify", topic=None)
        r = s.send(MSG)
        self.assertEqual((r["status"], r["attempts"], r["error_code"]), ("failed", 0, "secret_error"))
        self.assertEqual(tr.calls, [])

    def test_fcm_stub_fails_without_network(self):
        clock, tr = new_clock(), FakeTransport()
        s = Sender(PushConfig(backend="fcm", allow_cloud=True), tr, clock, clock.sleep, {})
        self.assertEqual(s.send(MSG)["error_code"], "backend_unavailable")
        self.assertEqual(tr.calls, [])

    def test_token_from_env_used(self):
        clock, tr = new_clock(), FakeTransport()
        s = Sender(PushConfig(**cfg_kwargs()), tr, clock, clock.sleep, {"TARA_PUSH_TOKEN": "tk_fake_env"})
        s.send(MSG)
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], "Bearer tk_fake_env")

    def test_bad_token_file_fails_closed(self):
        clock, tr = new_clock(), FakeTransport()
        s = Sender(PushConfig(**cfg_kwargs(token_file="/nonexistent/tok")), tr, clock, clock.sleep, {})
        r = s.send(MSG)
        self.assertEqual((r["status"], r["error_code"]), ("failed", "secret_error"))
        self.assertEqual(tr.calls, [])

    def test_transport_receives_limits(self):
        s, tr, c = sender([(200, {})], timeout=7, max_response_bytes=2048)
        s.send(MSG)
        self.assertEqual((tr.calls[0]["timeout"], tr.calls[0]["max_bytes"]), (7, 2048))


if __name__ == "__main__":
    unittest.main()
