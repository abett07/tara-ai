import json
import unittest

from tara_push.errors import ConnectFailed, FeatureDisabled, InvalidNotification, TimedOut
from tests.helpers import Base, HOUR, T0, TOPIC

UI = "https://pi.tail1234.ts.net/approvals"


class NotifyTests(Base):
    def test_disabled_by_default_variants(self):
        for kw in ({"enabled": False}, {"writes_enabled": False}):
            self.build(**kw)
            with self.assertRaises(FeatureDisabled):
                self.notifier.notify("approval")
            with self.assertRaises(FeatureDisabled):
                self.notifier.flush_digest()
            self.assertEqual(self.transport.calls, [])

    def test_minimal_message_content(self):
        self.build()
        r = self.notifier.notify("approval", "high", ref="apr_1")
        self.assertEqual((r["status"], r["mode"]), ("sent", "minimal"))
        d = self.transport.docs()[0]
        self.assertEqual(d["title"], "T.A.R.A. - approval needed")
        self.assertEqual(d["message"], "Open T.A.R.A. for details.")
        self.assertEqual(d["priority"], 4)
        self.assertEqual(d["topic"], TOPIC)

    def test_no_click_without_ui_base(self):
        self.build()
        self.notifier.notify("approval", ref="apr_1")
        self.assertNotIn("click", self.transport.docs()[0])

    def test_click_links_to_local_ui_only(self):
        self.build(approval_ui_base=UI)
        self.notifier.notify("approval", ref="apr_1")
        d = self.transport.docs()[0]
        self.assertEqual(d["click"], UI + "/apr_1")
        self.assertEqual([a["action"] for a in d["actions"]], ["view"])

    def test_no_free_text_parameters(self):
        self.build()
        with self.assertRaises(TypeError):
            self.notifier.notify("approval", body="secret stuff")

    def test_bad_inputs(self):
        self.build()
        for kw in ({"category": "nope"}, {"category": "Bad Slug"}, {"category": "approval", "priority": "max"},
                   {"category": "approval", "ref": "a/b"}, {"category": "approval", "dedup_key": "has space"}):
            with self.assertRaises(InvalidNotification, msg=str(kw)):
                self.notifier.notify(**kw)
        self.assertEqual(self.transport.calls, [])

    def test_allowed_categories_restricts(self):
        self.build(allowed_categories=["approval"])
        with self.assertRaises(InvalidNotification):
            self.notifier.notify("routine")
        self.assertEqual(self.notifier.notify("approval")["status"], "sent")

    def test_dedup_suppresses(self):
        self.build()
        self.assertEqual(self.notifier.notify("approval", dedup_key="k1")["status"], "sent")
        self.assertEqual(self.notifier.notify("approval", dedup_key="k1")["status"], "suppressed_duplicate")
        self.assertEqual(len(self.transport.calls), 1)
        self.assertEqual(self.notifier.notify("approval", dedup_key="k2")["status"], "sent")

    def test_dedup_expires(self):
        self.build(dedup_window_s=100)
        self.notifier.notify("approval", dedup_key="k")
        self.clock.t += 101
        self.assertEqual(self.notifier.notify("approval", dedup_key="k")["status"], "sent")

    def test_dedup_disabled_with_zero_window(self):
        self.build(dedup_window_s=0)
        self.notifier.notify("approval", dedup_key="k")
        self.assertEqual(self.notifier.notify("approval", dedup_key="k")["status"], "sent")

    def test_failed_send_is_not_deduped(self):
        self.build([ConnectFailed("x")], max_retries=0)
        self.assertEqual(self.notifier.notify("approval", dedup_key="k")["status"], "failed")
        self.transport.script = [(200, {})]
        self.assertEqual(self.notifier.notify("approval", dedup_key="k")["status"], "sent")

    def test_dedup_by_ref(self):
        self.build()
        self.notifier.notify("approval", ref="a1")
        self.assertEqual(self.notifier.notify("approval", ref="a1")["status"], "suppressed_duplicate")
        self.assertEqual(self.notifier.notify("approval", ref="a2")["status"], "sent")

    def test_low_priority_goes_to_digest(self):
        self.build()
        r = self.notifier.notify("routine", "low")
        self.assertEqual((r["status"], r["queued"]), ("queued_digest", True))
        self.assertEqual(self.transport.calls, [])
        self.assertEqual(self.log.pending_count(), 1)

    def test_digest_disabled_sends_low_priority(self):
        self.build(digest_enabled=False)
        self.assertEqual(self.notifier.notify("routine", "min")["status"], "sent")

    def test_quiet_hours_defer(self):
        self.build(quiet_hours=("22:00", "07:00"), t=T0 + 15 * HOUR)   # 23:00 UTC
        r = self.notifier.notify("approval", "high")
        self.assertEqual(r["status"], "deferred_quiet")
        self.assertEqual(self.transport.calls, [])

    def test_urgent_bypasses_quiet_hours(self):
        self.build(quiet_hours=("22:00", "07:00"), t=T0 + 15 * HOUR)
        self.assertEqual(self.notifier.notify("security", "urgent")["status"], "sent")

    def test_not_quiet_sends(self):
        self.build(quiet_hours=("22:00", "07:00"))
        self.assertEqual(self.notifier.notify("approval", "high")["status"], "sent")

    def test_quiet_bypass_can_be_disabled(self):
        self.build(quiet_hours=("22:00", "07:00"), t=T0 + 15 * HOUR, quiet_bypass_priority=6)
        self.assertEqual(self.notifier.notify("security", "urgent")["status"], "deferred_quiet")

    def test_hourly_rate_limit_queues(self):
        self.build(max_per_hour=2)
        for i in range(2):
            self.assertEqual(self.notifier.notify("approval", ref="r%d" % i)["status"], "sent")
        r = self.notifier.notify("approval", ref="r9")
        self.assertEqual((r["status"], r["queued"]), ("rate_queued", True))
        self.assertEqual(len(self.transport.calls), 2)

    def test_rate_limit_window_slides(self):
        self.build(max_per_hour=1)
        self.notifier.notify("approval", ref="a")
        self.clock.t += HOUR + 1
        self.assertEqual(self.notifier.notify("approval", ref="b")["status"], "sent")

    def test_urgent_ignores_hourly_but_not_daily_cap(self):
        self.build(max_per_hour=1, max_per_day=3)
        for i in range(3):
            self.assertEqual(self.notifier.notify("security", "urgent", ref="u%d" % i)["status"], "sent")
        self.assertEqual(self.notifier.notify("security", "urgent", ref="u9")["status"], "rate_queued")

    def test_uncertain_counts_toward_rate_limit(self):
        self.build([TimedOut("x")], max_per_hour=1)
        self.assertEqual(self.notifier.notify("approval", ref="a")["status"], "uncertain")
        self.assertEqual(self.notifier.notify("approval", ref="b")["status"], "rate_queued")

    def test_pending_cap_suppresses(self):
        self.build(max_pending=2)
        for i in range(2):
            self.assertTrue(self.notifier.notify("routine", "low", ref="x%d" % i)["queued"])
        r = self.notifier.notify("routine", "low", ref="x9")
        self.assertEqual((r["status"], r["queued"]), ("suppressed_rate_limit", False))

    def test_uncertain_not_retried(self):
        self.build([TimedOut("x"), (200, {})])
        self.assertEqual(self.notifier.notify("approval")["status"], "uncertain")
        self.assertEqual(len(self.transport.calls), 1)

    def test_events_logged_without_text(self):
        self.build()
        self.notifier.notify("approval", ref="apr_1")
        ev = self.log.recent()[0]
        self.assertEqual((ev["category"], ev["status"], ev["mode"], ev["backend"]), ("approval", "sent", "minimal", "ntfy"))
        self.assertNotIn(TOPIC, json.dumps(self.log.recent()))
        self.assertNotIn("Open T.A.R.A.", json.dumps(self.log.recent()))


class DigestTests(Base):
    def test_empty(self):
        self.build()
        self.assertEqual(self.notifier.flush_digest()["status"], "empty")
        self.assertEqual(self.transport.calls, [])

    def test_flush_sends_one_summary_and_clears(self):
        self.build()
        for i, c in enumerate(("routine", "routine", "message")):
            self.notifier.notify(c, "low", ref="r%d" % i)
        r = self.notifier.flush_digest()
        self.assertEqual((r["status"], r["items"], r["pending"], r["mode"]), ("sent", 3, 0, "digest"))
        self.assertEqual(len(self.transport.calls), 1)
        d = self.transport.docs()[0]
        self.assertEqual(d["title"], "T.A.R.A. - 3 updates")
        self.assertEqual(d["message"], "message x1, routine x2. Open T.A.R.A. for details.")
        self.assertEqual(d["priority"], 2)

    def test_singular_title_and_no_counts(self):
        self.build(digest_show_counts=False)
        self.notifier.notify("routine", "low")
        self.notifier.flush_digest()
        d = self.transport.docs()[0]
        self.assertEqual((d["title"], d["message"]), ("T.A.R.A. - 1 update", "Open T.A.R.A. for details."))

    def test_digest_priority_is_max_capped_high(self):
        self.build(quiet_hours=("22:00", "07:00"), t=T0 + 15 * HOUR)
        self.notifier.notify("approval", "high")
        self.notifier.notify("routine", "low")
        self.clock.t += 9 * HOUR    # 08:00 next day
        self.notifier.flush_digest()
        self.assertEqual(self.transport.docs()[0]["priority"], 4)

    def test_flush_waits_for_quiet_hours_to_end(self):
        self.build(quiet_hours=("22:00", "07:00"), t=T0 + 15 * HOUR)
        self.notifier.notify("approval", "high")
        r = self.notifier.flush_digest()
        self.assertEqual((r["status"], r["pending"]), ("quiet_hours", 1))
        self.assertEqual(self.transport.calls, [])
        self.clock.t += 9 * HOUR
        self.assertEqual(self.notifier.flush_digest()["status"], "sent")

    def test_flush_rate_limited_keeps_items(self):
        self.build(max_per_hour=1)
        self.notifier.notify("approval", ref="a")
        self.notifier.notify("routine", "low")
        r = self.notifier.flush_digest()
        self.assertEqual((r["status"], r["pending"]), ("rate_limited", 1))
        self.clock.t += HOUR + 1
        self.assertEqual(self.notifier.flush_digest()["status"], "sent")

    def test_failed_flush_keeps_items(self):
        self.build([ConnectFailed("x")], max_retries=0)
        self.notifier.notify("routine", "low")
        r = self.notifier.flush_digest()
        self.assertEqual((r["status"], r["pending"]), ("failed", 1))

    def test_uncertain_flush_drops_items_not_retried(self):
        self.build([TimedOut("x")])
        self.notifier.notify("routine", "low")
        r = self.notifier.flush_digest()
        self.assertEqual((r["status"], r["pending"], r["items"]), ("uncertain", 0, 1))
        self.assertEqual(len(self.transport.calls), 1)

    def test_digest_max_items(self):
        self.build(digest_max_items=2)
        for i in range(5):
            self.notifier.notify("routine", "low", ref="r%d" % i)
        r = self.notifier.flush_digest()
        self.assertEqual((r["items"], r["pending"]), (2, 3))

    def test_digest_click_is_ui_base(self):
        self.build(approval_ui_base=UI)
        self.notifier.notify("routine", "low")
        self.notifier.flush_digest()
        self.assertEqual(self.transport.docs()[0]["click"], UI)


if __name__ == "__main__":
    unittest.main()
