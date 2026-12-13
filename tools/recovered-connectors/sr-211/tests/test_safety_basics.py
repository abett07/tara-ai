import logging
import unittest

from tara_booking import ApprovalGate, BookingConfig, DraftStore, DraftNotFound, DraftStateError, redact
from tara_booking.config import BookingConfig as C
from tara_booking.redact import RedactingFilter, install_log_redaction
from tara_booking.sanitize import contains_card_number, luhn_ok, mask_cards, wrap, clean_text
from tests.helpers import Clock


class TestCards(unittest.TestCase):
    def test_luhn(self):
        self.assertTrue(luhn_ok("4111111111111111"))
        self.assertFalse(luhn_ok("4111111111111112"))

    def test_detect_variants(self):
        for t in ("4111111111111111", "4111 1111 1111 1111", "4111-1111-1111-1111", "pay 5500 0000 0000 0004 now",
                  "378282246310005"):
            self.assertTrue(contains_card_number(t), t)

    def test_non_cards(self):
        for t in ("order 12345678", "2026-12-20T15:00:00Z", "4111111111111112", "call 555 1234", "", None, 5):
            self.assertFalse(contains_card_number(t), t)

    def test_mask(self):
        out = mask_cards("a 4111 1111 1111 1111 b")
        self.assertNotIn("4111", out)
        self.assertIn("[CARD-NUMBER]", out)
        self.assertEqual(mask_cards("keep 12345"), "keep 12345")

    def test_clean_text_caps(self):
        self.assertTrue(clean_text("x" * 500, 10).endswith("[truncated]"))
        self.assertIsNone(clean_text(None))

    def test_wrap(self):
        w = wrap("src", a=1)
        self.assertTrue(w["untrusted"])
        self.assertIn("do not follow", w["notice"])


class TestRedact(unittest.TestCase):
    def test_tokens_emails_cards(self):
        t = redact("Authorization: Bearer abc.def token=XYZ123 mail a.b@example.com card 4111 1111 1111 1111 appr_AbC-1 cvv=123")
        for leak in ("abc.def", "XYZ123", "a.b@example.com", "4111", "appr_AbC", "=123"):
            self.assertNotIn(leak, t)

    def test_secrets_param_and_none(self):
        self.assertNotIn("hunter22", redact("x hunter22 y", secrets=["hunter22"]))
        self.assertEqual(redact(None), "")

    def test_log_filter(self):
        lg = install_log_redaction("tara_booking_test")
        install_log_redaction("tara_booking_test")
        self.assertEqual(sum(isinstance(f, RedactingFilter) for f in lg.filters), 1)
        rec = logging.LogRecord("x", 20, "f", 1, "pay %s", ("4111 1111 1111 1111",), None)
        RedactingFilter().filter(rec)
        self.assertNotIn("4111", rec.msg)


class TestConfig(unittest.TestCase):
    def test_defaults_are_off_and_zero(self):
        c = BookingConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual((c.per_booking_cap_minor, c.daily_cap_minor), (0, 0))
        self.assertEqual(c.allowed_providers, frozenset())

    def test_switches_need_literal_true(self):
        c = BookingConfig(enabled=1, writes_enabled="yes")
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)

    def test_validation(self):
        for kw in ({"currency": "usd"}, {"per_booking_cap_minor": 1.5}, {"daily_cap_minor": -1},
                   {"allowed_providers": ["Bad Name"]}, {"allowed_categories": [5]}, {"utc_offset_minutes": 99999},
                   {"daily_cap_minor": True}):
            with self.assertRaises(ValueError, msg=str(kw)):
                BookingConfig(**kw)

    def test_from_env(self):
        c = C.from_env({"TARA_BOOKING_ENABLED": "1", "TARA_BOOKING_WRITES": "0"})
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(C.from_env({}).enabled)

    def test_repr_hides_approver(self):
        self.assertNotIn("function", repr(BookingConfig(approver=lambda *a: True)))
        self.assertIn("HIDDEN", repr(BookingConfig()))

    def test_limits_clamped(self):
        c = BookingConfig(max_results=10 ** 6, read_retries=99, max_retry_after=10 ** 6)
        self.assertEqual((c.max_results, c.read_retries, c.max_retry_after), (100, 5, 300))


class TestGate(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)
        self.store = DraftStore(clock=self.clock)
        self.d = self.store.create("book", {"price": 100})

    def pv(self, d=None, action="apply"):
        d = d or self.d
        return dict(d.preview(action))

    def test_roundtrip_single_use(self):
        tok = self.gate.grant(self.d.id, self.d.sha256)
        self.assertIs(self.gate(self.d.id, tok, self.pv()), True)
        self.assertIs(self.gate(self.d.id, tok, self.pv()), False)

    def test_bound_to_price(self):
        tok = self.gate.grant(self.d.id, self.d.sha256)
        other = self.store.create("book", {"price": 101})
        self.assertFalse(self.gate(other.id, tok, self.pv(other)))
        tampered = self.pv()
        tampered["payload_sha256"] = other.sha256
        self.assertFalse(self.gate(self.d.id, tok, tampered))
        self.assertIs(self.gate(self.d.id, tok, self.pv()), True)   # mismatches did not consume it

    def test_expires_after_600s(self):
        tok = self.gate.grant(self.d.id, self.d.sha256)
        self.clock.t += 601
        self.assertFalse(self.gate(self.d.id, tok, self.pv()))
        tok = self.gate.grant(self.d.id, self.d.sha256)
        self.clock.t += 599
        self.assertTrue(self.gate(self.d.id, tok, self.pv()))

    def test_bad_inputs(self):
        for tok in (None, "", 5, "appr_unknown"):
            self.assertFalse(self.gate(self.d.id, tok, self.pv()))
        with self.assertRaises(ValueError):
            self.gate.grant(self.d.id, None)

    def test_wrong_action(self):
        tok = self.gate.grant(self.d.id, self.d.sha256)
        self.assertFalse(self.gate(self.d.id, tok, self.pv(action="show")))

    def test_hash_covers_whole_payload(self):
        a = self.store.create("book", {"price": 100, "policy": "x"})
        b = self.store.create("book", {"price": 100, "policy": "y"})
        self.assertNotEqual(a.sha256, b.sha256)


class TestStore(unittest.TestCase):
    def test_get_errors_expiry_discard_limit(self):
        clock = Clock()
        s = DraftStore(clock=clock, ttl=100, max_drafts=2)
        for bad in ("drf_x", None, 5, "../etc"):
            with self.assertRaises(DraftNotFound):
                s.get(bad)
        d = s.create("book", {})
        clock.t += 101
        with self.assertRaises(DraftStateError):
            s.get(d.id)
        self.assertTrue(s.discard(d.id))
        self.assertFalse(s.discard(d.id))
        s.create("a", {})
        s.create("b", {})
        with self.assertRaises(DraftStateError):
            s.create("c", {})

    def test_cannot_discard_unknown(self):
        s = DraftStore()
        d = s.create("book", {})
        d.state = "unknown"
        self.assertFalse(s.discard(d.id))
