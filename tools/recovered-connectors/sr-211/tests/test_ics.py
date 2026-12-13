import os
import tempfile
import unittest
from datetime import datetime, timezone

from tara_booking import BadRequest, FreeBusy


def dt(*a):
    return datetime(*a, tzinfo=timezone.utc)


def ev(*lines):
    return "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\n" + "\r\n".join(lines) + "\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"


class TestIcs(unittest.TestCase):
    def test_utc_event(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART:20261220T150000Z", "DTEND:20261220T160000Z", "SUMMARY:secret dentist"))
        self.assertEqual(fb.busy, [(dt(2026, 12, 20, 15), dt(2026, 12, 20, 16))])
        self.assertFalse(fb.is_free(dt(2026, 12, 20, 15, 30), dt(2026, 12, 20, 17)))
        self.assertTrue(fb.is_free(dt(2026, 12, 20, 16), dt(2026, 12, 20, 17)))     # touching is free
        self.assertNotIn("secret", repr(fb.__dict__))                               # no titles kept

    def test_tzid_and_floating(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART;TZID=America/Chicago:20261220T090000", "DURATION:PT1H30M"))
        self.assertEqual(fb.busy[0][0], dt(2026, 12, 20, 15))
        self.assertEqual(fb.busy[0][1], dt(2026, 12, 20, 16, 30))
        fl = FreeBusy.from_ics_text(ev("DTSTART:20261220T090000", "DTEND:20261220T100000"))
        self.assertIn("floating times treated as UTC", fl.warnings)
        bad = FreeBusy.from_ics_text(ev("DTSTART;TZID=Nowhere/Land:20261220T090000", "DTEND:20261220T100000Z"))
        self.assertIn("unknown TZID treated as UTC", bad.warnings)

    def test_all_day(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART;VALUE=DATE:20261220"))
        self.assertEqual(fb.busy, [(dt(2026, 12, 20), dt(2026, 12, 21))])

    def test_cancelled_and_transparent_skipped(self):
        self.assertEqual(FreeBusy.from_ics_text(ev("DTSTART:20261220T150000Z", "DTEND:20261220T160000Z", "STATUS:CANCELLED")).busy, [])
        self.assertEqual(FreeBusy.from_ics_text(ev("DTSTART:20261220T150000Z", "DTEND:20261220T160000Z", "TRANSP:TRANSPARENT")).busy, [])

    def test_recurring_warns(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART:20261220T150000Z", "DTEND:20261220T160000Z", "RRULE:FREQ=WEEKLY"))
        self.assertEqual(len(fb.busy), 1)
        self.assertTrue(any("recurring" in w for w in fb.warnings))

    def test_line_folding(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART:2026122", " 0T150000Z", "DTEND:20261220T160000Z"))
        self.assertEqual(len(fb.busy), 1)

    def test_vfreebusy(self):
        t = ("BEGIN:VFREEBUSY\nFREEBUSY;FBTYPE=BUSY:20261220T150000Z/20261220T160000Z,20261221T100000Z/PT2H\n"
             "FREEBUSY;FBTYPE=FREE:20261222T100000Z/PT2H\nEND:VFREEBUSY\n")
        fb = FreeBusy.from_ics_text(t)
        self.assertEqual(len(fb.busy), 2)
        self.assertEqual(fb.busy[1], (dt(2026, 12, 21, 10), dt(2026, 12, 21, 12)))

    def test_garbage_is_survivable(self):
        fb = FreeBusy.from_ics_text(ev("DTSTART:garbage", "DTEND:20261220T160000Z"))
        self.assertEqual(fb.busy, [])
        self.assertTrue(fb.warnings)
        self.assertEqual(FreeBusy.from_ics_text("not ics at all").busy, [])

    def test_size_cap_and_types(self):
        with self.assertRaises(BadRequest):
            FreeBusy.from_ics_text("x" * 2000, max_bytes=1000)
        with self.assertRaises(BadRequest):
            FreeBusy.from_ics_text(None)

    def test_from_file(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "c.ics")
            with open(p, "w") as f:
                f.write(ev("DTSTART:20261220T150000Z", "DTEND:20261220T160000Z"))
            self.assertEqual(len(FreeBusy.from_file(p).busy), 1)
            with self.assertRaises(BadRequest):
                FreeBusy.from_file(p, max_bytes=10)
            with self.assertRaises(BadRequest):
                FreeBusy.from_file(os.path.join(d, "missing.ics"))
