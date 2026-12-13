import unittest
from urllib.parse import unquote, urlsplit

from tests.helpers import ALICE, B, BOB, EID, ME, ApprovalGate, Clock, gerr, jr, make, event, empty
from tara_outlook import DraftStateError, RecipientNotAllowed, ScopeMissing, SendingDisabled, WritesDisabled
from tara_outlook.tz import tzdata_available

HAVE = tzdata_available()


class Base(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)

    def mk(self, responses=(), **kw):
        kw.setdefault("writes", True)
        kw.setdefault("sending", False)
        kw.setdefault("approver", self.gate)
        return make(responses, clock=self.clock, **kw)

    def apply(self, o, d):
        return o.drafts.outlook_apply_draft(d["draft_id"], self.gate.grant(d["draft_id"], d["payload_sha256"], d["action"]))


class Create(Base):
    def test_no_attendees_is_silent(self):
        o, tr, _ = self.mk([jr({"id": "newevt"})], scopes=["Calendars.ReadWrite"])
        d = o.calendar.calendar_draft_event("Focus time", "2026-12-14T09:00:00", "2026-12-14T10:00:00", body="deep work", location="Home")
        self.assertEqual((d["action"], d["notifies_other_people"]), ("create_event", False))
        self.assertEqual(tr.calls, [])
        r = self.apply(o, d)
        self.assertFalse(r["invitations_sent"])
        c = tr.last
        self.assertEqual((c["method"], c["url"]), ("POST", B + "/me/events"))
        self.assertEqual(c["body"], {"subject": "Focus time", "start": {"dateTime": "2026-12-14T09:00:00", "timeZone": "Central Standard Time"},
                                     "end": {"dateTime": "2026-12-14T10:00:00", "timeZone": "Central Standard Time"},
                                     "body": {"contentType": "text", "content": "deep work"}, "location": {"displayName": "Home"}})
        self.assertNotIn("attendees", c["body"])

    def test_attendees_require_explicit_notify_flag(self):
        o, tr, _ = self.mk()
        with self.assertRaises(ValueError) as cm:
            o.calendar.calendar_draft_event("Sync", "2026-12-14T09:00:00", "2026-12-14T10:00:00", attendees=[BOB])
        self.assertIn("notify_attendees", str(cm.exception))
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event("Sync", "2026-12-14T09:00:00", "2026-12-14T10:00:00", notify_attendees=True)
        self.assertEqual(tr.calls, [])

    def test_notify_needs_sending_enabled(self):
        o, tr, _ = self.mk(sending=False)
        d = o.calendar.calendar_draft_event("Sync", "2026-12-14T09:00:00", "2026-12-14T10:00:00", attendees=[BOB], notify_attendees=True)
        self.assertEqual((d["action"], d["notifies_other_people"]), ("create_event_notify", True))
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"], d["action"])
        with self.assertRaises(SendingDisabled):
            o.drafts.outlook_apply_draft(d["draft_id"], tok)
        self.assertEqual(tr.calls, [])
        o.cfg.sending_enabled = True
        tr.responses.append(jr({"id": "e1"}))
        r = o.drafts.outlook_apply_draft(d["draft_id"], tok)
        self.assertTrue(r["invitations_sent"])
        self.assertEqual(tr.last["body"]["attendees"], [{"emailAddress": {"address": BOB}, "type": "required"}])

    def test_attendee_allow_list(self):
        o, tr, _ = self.mk(sending=True, allowed_recipients=["@example.test"])
        with self.assertRaises(RecipientNotAllowed):
            o.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00", attendees=["x@evil.test"], notify_attendees=True)
        o.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00", attendees=[BOB], notify_attendees=True)

    def test_allow_list_rechecked_at_apply(self):
        o, tr, _ = self.mk(sending=True)
        d = o.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00", attendees=[BOB], notify_attendees=True)
        o.cfg.allowed_recipients = frozenset(["someone@else.test"])
        with self.assertRaises(RecipientNotAllowed):
            self.apply(o, d)
        self.assertEqual(tr.calls, [])

    def test_time_validation(self):
        o, tr, _ = self.mk()
        for s, e in (("2026-12-14T10:00:00", "2026-12-14T09:00:00"), ("2026-12-14T10:00:00", "2026-12-14T10:00:00"),
                     ("2026-12-14T10:00:00", "2026-12-30T10:00:00"), ("tomorrow", "later"), ("2026-12-14", "2026-12-15")):
            with self.subTest(s=s), self.assertRaises(ValueError):
                o.calendar.calendar_draft_event("S", s, e)
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00", timezone="Mars/Base")
        for kw in (dict(subject=""), dict(subject="a\nb"), dict(location="a\nb"), dict(location="x" * 300), dict(body="a\u202eb")):
            a = dict(subject="S", start="2026-12-14T09:00:00", end="2026-12-14T10:00:00")
            a.update(kw)
            with self.subTest(kw=kw), self.assertRaises(ValueError):
                o.calendar.calendar_draft_event(**a)
        self.assertEqual(tr.calls, [])

    @unittest.skipUnless(HAVE, "no tz database")
    def test_dst_gap_and_overlap_refused(self):
        o, tr, _ = self.mk()
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event("S", "2026-03-08T02:30:00", "2026-03-08T03:30:00")
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event("S", "2026-11-01T01:30:00", "2026-11-01T02:30:00")
        d = o.calendar.calendar_draft_event("S", "2026-11-01T01:30:00-05:00", "2026-11-01T02:30:00-06:00")
        self.assertEqual(d["payload"]["start"]["dateTime"], "2026-11-01T01:30:00")

    @unittest.skipUnless(HAVE, "no tz database")
    def test_utc_input_converted_to_default_zone(self):
        o, tr, _ = self.mk()
        d = o.calendar.calendar_draft_event("S", "2026-12-14T15:00:00Z", "2026-12-14T16:00:00Z")
        self.assertEqual(d["payload"]["start"], {"dateTime": "2026-12-14T09:00:00", "timeZone": "Central Standard Time"})
        self.assertEqual(d["payload"]["timezone"], "America/Chicago")

    def test_writes_and_scope_gates(self):
        o, tr, _ = self.mk(writes=False)
        d = o.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00")
        with self.assertRaises(WritesDisabled):
            self.apply(o, d)
        o2, tr2, _ = self.mk(scopes=["Calendars.Read"])
        d2 = o2.calendar.calendar_draft_event("S", "2026-12-14T09:00:00", "2026-12-14T10:00:00")
        with self.assertRaises(ScopeMissing):
            self.apply(o2, d2)
        self.assertEqual(tr.calls + tr2.calls, [])


class Update(Base):
    def test_update_without_attendees(self):
        o, tr, _ = self.mk([jr(event("1")), jr(event("1")), jr({"id": "evt1"})])
        d = o.calendar.calendar_draft_event_update(EID, subject="New title", start="2026-12-14T10:00:00", end="2026-12-14T10:30:00")
        self.assertEqual((d["action"], d["notifies_other_people"]), ("update_event", False))
        self.assertEqual(len(tr.calls), 1)                       # only the read of the event
        r = self.apply(o, d)
        self.assertFalse(r["attendees_notified"])
        c = tr.last
        self.assertEqual((c["method"], unquote(urlsplit(c["url"]).path)), ("PATCH", "/v1.0/me/events/" + EID))
        self.assertEqual(c["body"], {"subject": "New title", "start": {"dateTime": "2026-12-14T10:00:00", "timeZone": "Central Standard Time"},
                                     "end": {"dateTime": "2026-12-14T10:30:00", "timeZone": "Central Standard Time"}})

    def test_update_with_attendees_is_a_notify_action(self):
        att = event("1", attendees=[BOB, ALICE])
        o, tr, _ = self.mk([jr(att)], sending=False)
        d = o.calendar.calendar_draft_event_update(EID, subject="Moved")
        self.assertEqual((d["action"], d["notifies_other_people"]), ("update_event_notify", True))
        self.assertEqual(d["payload"]["attendees_at_draft"], sorted([ALICE, BOB]))
        with self.assertRaises(SendingDisabled):
            self.apply(o, d)
        self.assertEqual(len(tr.calls), 1)

    def test_update_notify_applies_with_sending(self):
        att = event("1", attendees=[BOB])
        o, tr, _ = self.mk([jr(att), jr(att), jr({})], sending=True)
        d = o.calendar.calendar_draft_event_update(EID, location="Room 2")
        r = self.apply(o, d)
        self.assertTrue(r["attendees_notified"])
        self.assertEqual(tr.last["body"], {"location": {"displayName": "Room 2"}})

    def test_attendee_list_changed_since_draft(self):
        o, tr, _ = self.mk([jr(event("1", attendees=[BOB])), jr(event("1", attendees=[BOB, ALICE]))], sending=True)
        d = o.calendar.calendar_draft_event_update(EID, subject="x")
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"], d["action"])
        with self.assertRaises(DraftStateError):
            o.drafts.outlook_apply_draft(d["draft_id"], tok)
        self.assertEqual([c["method"] for c in tr.calls], ["GET", "GET"])      # no PATCH
        self.assertTrue(self.gate._grants)                                       # token unspent

    def test_event_cancelled_or_ownership_lost_since_draft(self):
        o, tr, _ = self.mk([jr(event("1")), jr(event("1", isCancelled=True))])
        d = o.calendar.calendar_draft_event_update(EID, subject="x")
        with self.assertRaises(DraftStateError):
            self.apply(o, d)

    def test_only_own_single_events(self):
        for kw in (dict(organizer=False), dict(isCancelled=True), dict(type="seriesMaster"), dict(type="occurrence")):
            o, tr, _ = self.mk([jr(event("1", **kw))])
            with self.subTest(kw=kw), self.assertRaises(ValueError):
                o.calendar.calendar_draft_event_update(EID, subject="x")

    def test_validation(self):
        o, tr, _ = self.mk([jr(event("1")), jr(event("1")), jr(event("1"))])
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event_update(EID)                                   # nothing to change
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event_update(EID, start="2026-12-14T10:00:00")    # start without end
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event_update(EID, start="2026-12-14T11:00:00", end="2026-12-14T10:00:00")
        with self.assertRaises(ValueError):
            o.calendar.calendar_draft_event_update("../x", subject="s")


class Rsvp(Base):
    def test_default_never_notifies_and_says_so_explicitly(self):
        o, tr, _ = self.mk([jr(event("1", organizer=False)), empty()])
        d = o.calendar.calendar_draft_rsvp(EID, "accept", comment="See you")
        self.assertEqual((d["action"], d["notifies_other_people"]), ("rsvp", False))
        self.apply(o, d)
        c = tr.last
        self.assertEqual(unquote(urlsplit(c["url"]).path), "/v1.0/me/events/" + EID + "/accept")
        self.assertEqual(c["body"], {"comment": "See you", "sendResponse": False})     # Graph's own default would be true

    def test_endpoints_per_response(self):
        for resp, seg in (("accept", "accept"), ("tentative", "tentativelyAccept"), ("decline", "decline")):
            o, tr, _ = self.mk([jr(event("1", organizer=False)), empty()])
            d = o.calendar.calendar_draft_rsvp(EID, resp)
            self.apply(o, d)
            with self.subTest(resp=resp):
                self.assertTrue(unquote(tr.last["url"]).endswith("/" + seg))
                self.assertEqual(tr.last["body"], {"comment": "", "sendResponse": False})

    def test_send_response_is_a_notify_action(self):
        o, tr, _ = self.mk([jr(event("1", organizer=False)), empty()], sending=False)
        d = o.calendar.calendar_draft_rsvp(EID, "decline", send_response=True)
        self.assertEqual((d["action"], d["payload"]["organizer"]), ("rsvp_notify", ALICE))
        with self.assertRaises(SendingDisabled):
            self.apply(o, d)
        o.cfg.sending_enabled = True
        self.apply(o, d)
        self.assertEqual(tr.last["body"]["sendResponse"], True)

    def test_organizer_allow_list(self):
        o, tr, _ = self.mk([jr(event("1", organizer=False))], sending=True, allowed_recipients=["@corp.test"])
        with self.assertRaises(RecipientNotAllowed):
            o.calendar.calendar_draft_rsvp(EID, "accept", send_response=True)

    def test_silent_rsvp_ignores_recipient_allow_list(self):
        o, tr, _ = self.mk([jr(event("1", organizer=False))], allowed_recipients=["@corp.test"])
        self.assertEqual(o.calendar.calendar_draft_rsvp(EID, "accept")["action"], "rsvp")

    def test_refused_cases(self):
        o, tr, _ = self.mk([jr(event("1", organizer=True)), jr(event("1", organizer=False, isCancelled=True))])
        for _ in range(2):
            with self.assertRaises(ValueError):
                o.calendar.calendar_draft_rsvp(EID, "accept")
        for kw in (dict(response="maybe"), dict(response="accept", send_response="yes"), dict(response="accept", comment="a\u202eb")):
            with self.subTest(kw=kw), self.assertRaises(ValueError):
                o.calendar.calendar_draft_rsvp(EID, **kw)

    def test_token_for_silent_rsvp_cannot_send_response(self):
        o, tr, _ = self.mk([jr(event("1", organizer=False))], sending=True)
        d = o.calendar.calendar_draft_rsvp(EID, "accept", send_response=True)
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"], "rsvp")
        from tara_outlook import ApprovalRequired
        with self.assertRaises(ApprovalRequired):
            o.drafts.outlook_apply_draft(d["draft_id"], tok)


if __name__ == "__main__":
    unittest.main()
