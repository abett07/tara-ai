import unittest

from tara_outlook.tz import (DEFAULT_TZ, fmt_local, local_naive, resolve_tz, to_utc_z, tz_payload, tzdata_available)

HAVE = tzdata_available()


class Resolve(unittest.TestCase):
    def test_default(self):
        self.assertEqual(DEFAULT_TZ, "America/Chicago")
        self.assertEqual(resolve_tz("America/Chicago"), ("America/Chicago", "Central Standard Time"))

    def test_windows_name_accepted(self):
        self.assertEqual(resolve_tz("Pacific Standard Time"), ("America/Los_Angeles", "Pacific Standard Time"))

    def test_unknown_refused(self):
        for bad in ("Mars/Base", "", None, 5, "central", "America/Chicago; rm"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                resolve_tz(bad)

    def test_payload(self):
        from datetime import datetime
        self.assertEqual(tz_payload(datetime(2026, 12, 14, 9, 0), "America/Chicago"),
                         {"dateTime": "2026-12-14T09:00:00", "timeZone": "Central Standard Time"})


class Convert(unittest.TestCase):
    def test_explicit_offsets_need_no_tzdata(self):
        self.assertEqual(to_utc_z("2026-12-14T09:00:00-06:00", "America/Chicago"), "2026-12-14T15:00:00Z")
        self.assertEqual(to_utc_z("2026-12-14T09:00:00Z", "UTC"), "2026-12-14T09:00:00Z")
        self.assertEqual(to_utc_z("2026-12-14T09:00:00.1234567+05:30", "UTC"), "2026-12-14T03:30:00Z")

    def test_invalid(self):
        for bad in ("2026-12-14", "2026-12-14 09:00", "2026-13-14T09:00:00Z", "2026-12-14T25:00:00Z", "x", None,
                    "2026-12-14T09:00:00+99:00"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                to_utc_z(bad, "UTC")

    @unittest.skipUnless(HAVE, "no tz database on this machine")
    def test_winter_and_summer_offsets(self):
        self.assertEqual(to_utc_z("2026-12-14T09:00:00", "America/Chicago"), "2026-12-14T15:00:00Z")   # CST = UTC-6
        self.assertEqual(to_utc_z("2026-07-01T09:00:00", "America/Chicago"), "2026-07-01T14:00:00Z")   # CDT = UTC-5

    @unittest.skipUnless(HAVE, "no tz database on this machine")
    def test_dst_gap_refused(self):
        with self.assertRaises(ValueError) as cm:
            local_naive("2026-03-08T02:30:00", "America/Chicago")
        self.assertIn("does not exist", str(cm.exception))

    @unittest.skipUnless(HAVE, "no tz database on this machine")
    def test_dst_overlap_refused_but_explicit_offset_ok(self):
        with self.assertRaises(ValueError) as cm:
            local_naive("2026-11-01T01:30:00", "America/Chicago")
        self.assertIn("ambiguous", str(cm.exception))
        self.assertEqual(fmt_local(local_naive("2026-11-01T01:30:00-05:00", "America/Chicago")), "2026-11-01T01:30:00")
        self.assertEqual(fmt_local(local_naive("2026-11-01T01:30:00-06:00", "America/Chicago")), "2026-11-01T01:30:00")

    @unittest.skipUnless(HAVE, "no tz database on this machine")
    def test_aware_converted_into_zone(self):
        self.assertEqual(fmt_local(local_naive("2026-12-14T15:00:00Z", "America/Chicago")), "2026-12-14T09:00:00")

    def test_utc_zone_naive_ok(self):
        self.assertEqual(fmt_local(local_naive("2026-12-14T09:00", "UTC")), "2026-12-14T09:00:00")


if __name__ == "__main__":
    unittest.main()
