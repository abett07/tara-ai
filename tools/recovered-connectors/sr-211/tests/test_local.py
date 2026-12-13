import unittest

from tara_booking import FreeBusy, LocalRequestsProvider, NotFound, Unavailable, ExternalApiStub, stub_adapters, FeatureDisabled
from tara_booking import calendar_event_draft
from tests.helpers import NOW, Clock, offer, read_src


def slot(oid, start, end, **kw):
    return offer(oid, base=0, taxes=0, fees=0, mode="none", cat="appointment", start=start, end=end, **kw)


class TestLocal(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.slots = [slot("s1", "2026-12-20T15:00:00Z", "2026-12-20T16:00:00Z", title="Dentist check-up"),
                      slot("s2", "2026-12-21T15:00:00Z", "2026-12-21T16:00:00Z", title="Haircut", capacity=2),
                      slot("old", "2026-12-01T15:00:00Z", "2026-12-01T16:00:00Z")]
        self.p = LocalRequestsProvider(self.slots, clock=self.clock)
        self.addCleanup(self.p.close)

    def search(self, **kw):
        a = dict(category="appointment", start="2026-12-13T00:00:00Z", end="2026-12-31T00:00:00Z", query=None, party_size=1, limit=10)
        a.update(kw)
        return self.p.search(**a)

    def test_search_filters(self):
        self.assertEqual([o["offer_id"] for o in self.search()], ["s1", "s2"])      # past slot excluded
        self.assertEqual([o["offer_id"] for o in self.search(query="hair")], ["s2"])
        self.assertEqual(self.search(category="hotel"), [])
        self.assertEqual(len(self.search(limit=1)), 1)
        self.assertEqual(self.search(end="2026-12-20T20:00:00Z")[0]["offer_id"], "s1")

    def test_busy_times_remove_slots(self):
        fb = FreeBusy.from_ics_text("BEGIN:VEVENT\nDTSTART:20261220T153000Z\nDTEND:20261220T163000Z\nEND:VEVENT\n")
        p = LocalRequestsProvider(self.slots, freebusy=fb, clock=self.clock)
        self.addCleanup(p.close)
        self.assertEqual([o["offer_id"] for o in p.search("appointment", "2026-12-13T00:00:00Z", "2026-12-31T00:00:00Z", None, 1, 10)], ["s2"])
        with self.assertRaises(Unavailable):
            p.quote("s1", 1)

    def test_quote(self):
        self.assertEqual(self.p.quote("s1", 3)["party_size"], 3)
        for oid in ("nope", "old"):
            with self.assertRaises(Unavailable):
                self.p.quote(oid, 1)

    def test_book_is_a_local_request_and_idempotent(self):
        o = self.p.quote("s1", 1)
        r1 = self.p.book(o, "key-0001", 1)
        r2 = self.p.book(o, "key-0001", 1)
        self.assertEqual(r1, r2)
        self.assertEqual(r1["status"], "requested")
        with self.assertRaises(Unavailable):                  # capacity 1 now used
            self.p.quote("s1", 1)
        self.assertEqual(self.p.lookup("key-0001"), (r1, True))
        self.assertEqual(self.p.lookup("other"), (None, True))

    def test_capacity_two(self):
        o = self.p.quote("s2", 1)
        self.p.book(o, "key-0001", 1)
        self.p.book(o, "key-0002", 1)
        with self.assertRaises(Unavailable):
            self.p.book(o, "key-0003", 1)

    def test_hold_then_book(self):
        o = self.p.quote("s1", 1)
        h = self.p.hold(o, "hold-0001", 1)
        self.assertEqual(self.p.hold(o, "hold-0001", 1), h)
        with self.assertRaises(Unavailable):
            self.p.quote("s1", 1)                              # held
        r = self.p.book(o, "key-0001", 1, hold_ref=h["hold_ref"])
        self.assertEqual(r["status"], "requested")
        with self.assertRaises(Unavailable):
            self.p.book(o, "key-0002", 1, hold_ref=h["hold_ref"])   # hold already used

    def test_hold_expires(self):
        o = self.p.quote("s1", 1)
        h = self.p.hold(o, "hold-0001", 1)
        self.clock.t += 901
        with self.assertRaises(Unavailable):
            self.p.book(o, "key-0001", 1, hold_ref=h["hold_ref"])
        self.assertEqual(self.p.quote("s1", 1)["offer_id"], "s1")   # hold lapsed, slot is free again

    def test_modify_and_cancel(self):
        o = self.p.quote("s1", 1)
        r = self.p.book(o, "key-0001", 1)
        b = {"provider_ref": r["provider_ref"], "total_minor": 0, "offer": o, "start": o["start"]}
        q = self.p.quote_modify(b, "s2")
        self.assertEqual((q["charge_minor"], q["refund_minor"]), (0, 0))
        self.p.modify(b, q["offer"], "mod-00001")
        with self.assertRaises(NotFound):
            self.p.modify(dict(b, provider_ref="req_missing"), q["offer"], "mod-00002")
        self.assertEqual(self.p.quote_cancel(b)["fee_minor"], 0)
        self.assertEqual(self.p.cancel(b, "can-00001"), {"status": "cancelled"})
        self.assertEqual(self.p.cancel(b, "can-00001"), {"status": "cancelled"})

    def test_cancel_quote_follows_policy(self):
        o = self.p.quote("s1", 1)
        paid = dict(o, base_minor=10000, total_minor=10000)
        b = {"provider_ref": "x", "total_minor": 10000, "offer": paid, "start": o["start"]}
        self.assertEqual(self.p.quote_cancel(b)["refund_minor"], 10000)         # 7 days out: 100%
        self.clock.t = NOW + 5 * 86400 + 15 * 3600                              # 30h before
        q = self.p.quote_cancel(b)
        self.assertEqual((q["refund_minor"], q["forfeited_minor"]), (5000, 5000))

    def test_export_request_text_is_local_only(self):
        o = self.p.quote("s1", 2)
        r = self.p.book(o, "key-0001", 2)
        t = self.p.export_request_text(r["provider_ref"])
        self.assertIn("Dentist check-up", t)
        self.assertIn("own contact details", t)
        with self.assertRaises(NotFound):
            self.p.export_request_text("nope")

    def test_no_network_imports(self):
        import tara_booking.local as m
        src = read_src(m)
        for word in ("urllib", "socket", "http.client", "requests"):
            self.assertNotIn("import " + word, src)


class TestStubsAndCalendar(unittest.TestCase):
    def test_every_stub_method_is_disabled(self):
        for name, st in stub_adapters().items():
            self.assertEqual(st.name, name)
            for fn, args in ((st.search, (1, 2, 3, 4, 5, 6)), (st.quote, (1, 2)), (st.hold, (1, 2, 3)), (st.book, (1, 2, 3)),
                             (st.quote_modify, (1, 2)), (st.modify, (1, 2, 3)), (st.quote_cancel, (1,)), (st.cancel, (1, 2)),
                             (st.lookup, (1,))):
                with self.assertRaises(FeatureDisabled):
                    fn(*args)

    def test_stub_has_no_network_or_keys(self):
        import tara_booking.stubs as m
        src = read_src(m)
        for word in ("urllib", "socket", "http", "environ", "token_provider("):
            self.assertNotIn("import " + word, src)
        self.assertEqual(ExternalApiStub("x", ["hotel"]).categories, ("hotel",))

    def test_calendar_draft_is_draft_only(self):
        b = {"booking_id": "bkg_000000000001", "provider": "p", "provider_ref": "R1", "title": "Room", "start": "2026-12-20T15:00:00Z",
             "end": "2026-12-20T16:00:00Z", "status": "confirmed", "total_minor": 12345, "currency": "USD", "offer": {"location": "X"}}
        d = calendar_event_draft(b)
        self.assertEqual((d["kind"], d["operation"], d["attendees"], d["send_updates"]),
                         ("calendar_event_draft", "create_suggested", [], "none"))
        self.assertIn("LOCAL DRAFT ONLY", d["note"])
        self.assertIn("USD 123.45", d["description"])
        self.assertEqual(calendar_event_draft(dict(b, status="cancelled"))["operation"], "remove_suggested")
