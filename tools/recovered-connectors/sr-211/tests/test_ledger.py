import os
import stat
import tempfile
import unittest

from tara_booking import BadRequest, CapExceeded, Ledger
from tests.helpers import Clock, NOW


def res(led, key="k1", sha="s1", spend=100, cap=1000, bid="bkg_000000000001", target="t"):
    return led.reserve(key, "drf_1", sha, "book", "fake", target, bid, spend, cap)


class TestLedger(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.led = Ledger(clock=self.clock)
        self.addCleanup(self.led.close)

    def test_new_then_blocked_then_replay(self):
        self.assertEqual(res(self.led)[0], "new")
        self.assertEqual(res(self.led)[0], "blocked")          # still sending
        self.led.finish("k1", "unknown", detail="x")
        self.assertEqual(res(self.led)[0], "blocked")          # unknown is never retried
        self.led.finish("k1", "done")
        st, row = res(self.led)
        self.assertEqual((st, row["state"]), ("replay", "done"))

    def test_failed_can_be_reserved_again_and_spend_released(self):
        res(self.led)
        self.assertEqual(self.led.spent_today(), 100)
        self.led.finish("k1", "failed", detail="boom")
        self.assertEqual(self.led.spent_today(), 0)
        self.assertEqual(res(self.led)[0], "new")
        self.assertEqual(self.led.spent_today(), 100)

    def test_unknown_and_sending_count_as_spend(self):
        res(self.led, "a", spend=300)
        res(self.led, "b", spend=200)
        self.led.finish("b", "unknown")
        self.assertEqual(self.led.spent_today(), 500)

    def test_daily_cap(self):
        res(self.led, "a", spend=600, cap=1000)
        with self.assertRaises(CapExceeded) as cm:
            res(self.led, "b", spend=401, cap=1000)
        self.assertEqual(cm.exception.details["spent_today_minor"], 600)
        self.assertEqual(res(self.led, "c", spend=400, cap=1000)[0], "new")
        self.assertIsNone(self.led.get_op("b"))                  # rolled back

    def test_zero_spend_ignores_cap(self):
        self.assertEqual(res(self.led, spend=0, cap=0)[0], "new")

    def test_key_reuse_for_other_content_refused(self):
        res(self.led)
        with self.assertRaises(BadRequest):
            res(self.led, sha="other")

    def test_day_rollover_and_offset(self):
        res(self.led, "a", spend=900)
        self.clock.t += 86400
        self.assertEqual(self.led.spent_today(), 0)
        self.assertEqual(res(self.led, "b", spend=900)[0], "new")
        led2 = Ledger(clock=self.clock, utc_offset_minutes=-360)
        self.addCleanup(led2.close)
        self.assertRegex(led2.day_key(), r"^\d{4}-\d{2}-\d{2}$")

    def test_pending_lookup(self):
        res(self.led, "a", target="p|o|s", bid="bkg_00000000000a")
        self.assertEqual(len(self.led.pending(target="p|o|s")), 1)
        self.assertEqual(len(self.led.pending(booking_id="bkg_00000000000a")), 1)
        self.assertEqual(self.led.pending(), [])
        self.led.finish("a", "done")
        self.assertEqual(self.led.pending(target="p|o|s"), [])

    def test_bookings_roundtrip(self):
        b = {"booking_id": "bkg_0000000000aa", "provider": "fake", "provider_ref": "P1", "category": "hotel", "title": "T",
             "start": "2026-12-20T15:00:00Z", "end": "2026-12-20T16:00:00Z", "currency": "USD", "total_minor": 5,
             "status": "confirmed", "offer": {"offer_id": "o1"}, "hold_expires": None}
        self.led.put_booking(b)
        got = self.led.get_booking(b["booking_id"])
        self.assertEqual((got["title"], got["offer"]), ("T", {"offer_id": "o1"}))
        self.clock.t += 10
        self.led.put_booking(dict(b, status="cancelled"))
        self.assertEqual(self.led.get_booking(b["booking_id"])["created"], NOW)
        self.assertEqual(self.led.list_bookings("cancelled")[0]["status"], "cancelled")
        self.assertEqual(self.led.list_bookings("confirmed"), [])
        self.assertEqual(self.led.active_for("fake", "o1"), [])
        self.assertIsNone(self.led.get_booking("nope"))

    def test_file_is_owner_only(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "l.db")
            led = Ledger(p)
            led.close()
            self.assertEqual(stat.S_IMODE(os.stat(p).st_mode) & 0o077, 0)
