import unittest

from tara_booking import (BookingConfig, BookingTools, FreeBusy, LocalRequestsProvider, build_tool_registry, call_tool)
from tara_booking.sanitize import contains_card_number
from tests.helpers import Clock, PM, make, offer, NOW

READ = {"booking_info", "booking_search", "booking_list", "booking_get", "booking_spend_status", "booking_calendar_draft"}
WRITE = {"booking_draft_hold", "booking_draft_book", "booking_draft_modify", "booking_draft_cancel", "booking_show_draft",
         "booking_discard_draft", "booking_apply_draft", "booking_reconcile"}


class TestRegistry(unittest.TestCase):
    def setUp(self):
        self.t, self.prov, self.gate, *_ = make()
        self.prov.add(oid="h1")
        self.reg = build_tool_registry(self.t)

    def test_names_and_read_only_mode(self):
        self.assertEqual(set(self.reg), READ | WRITE)
        self.assertEqual(set(build_tool_registry(self.t, include_writes=False)), READ)

    def test_schemas_closed_and_consistent(self):
        for spec in self.reg.values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
            self.assertTrue(spec["description"])
            for r in spec["inputSchema"]["required"]:
                self.assertIn(r, spec["inputSchema"]["properties"])

    def test_descriptions_carry_the_safety_warnings(self):
        self.assertIn("untrusted", self.reg["booking_search"]["description"])
        self.assertIn("NEVER pass card data", self.reg["booking_draft_book"]["description"])
        self.assertIn("approval", self.reg["booking_apply_draft"]["description"])
        self.assertIn("Never re-sends", self.reg["booking_reconcile"]["description"])

    def test_full_flow_through_registry(self):
        s = call_tool(self.reg, "booking_search", {"category": "hotel", "start": "2026-12-13T00:00:00Z", "end": "2026-12-31T00:00:00Z"})
        self.assertFalse(s["isError"])
        d = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "payment_method_ref": PM})["result"]
        denied = call_tool(self.reg, "booking_apply_draft", {"draft_id": d["draft_id"]})
        self.assertEqual(denied["error"]["type"], "approval_required")
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"])
        ok = call_tool(self.reg, "booking_apply_draft", {"draft_id": d["draft_id"], "approval": tok})
        self.assertEqual(ok["result"]["booking"]["status"], "confirmed")
        self.assertEqual(call_tool(self.reg, "booking_list", {})["result"]["count"], 1)

    def test_errors_are_mapped_without_leaks(self):
        r = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "payment_method_ref": "4111111111111111"})
        self.assertEqual(r["error"]["type"], "card_data_rejected")
        self.assertNotIn("4111", repr(r))
        r = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "notes": "card 4111 1111 1111 1111"})
        self.assertNotIn("4111", repr(r))
        self.assertEqual(call_tool(self.reg, "nope")["error"]["type"], "unknown_tool")
        self.assertEqual(call_tool(self.reg, "booking_get", {"booking_id": "x"})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(self.reg, "booking_get", {"booking_id": "bkg_000000000001", "x": 1})["error"]["type"], "invalid_arguments")

    def test_error_carries_uncertain_flag_and_retry_after(self):
        from tara_booking import RateLimited, TransportError
        d = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "payment_method_ref": PM})["result"]
        self.prov.fail["book"] = TransportError("t")
        tok = self.gate.grant(d["draft_id"], d["payload_sha256"])
        r = call_tool(self.reg, "booking_apply_draft", {"draft_id": d["draft_id"], "approval": tok})
        self.assertTrue(r["error"]["uncertain"])
        self.assertEqual(r["error"]["type"], "outcome_unknown")
        d2 = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "payment_method_ref": PM,
                                                         "allow_duplicate": True})
        self.assertEqual(d2["error"]["type"], "outcome_unknown")

    def test_retry_after_surfaced(self):
        from tara_booking import RateLimited
        self.prov.fail["book"] = RateLimited("slow", retry_after=9)
        d = call_tool(self.reg, "booking_draft_book", {"provider": "fake", "offer_id": "h1", "payment_method_ref": PM})["result"]
        r = call_tool(self.reg, "booking_apply_draft", {"draft_id": d["draft_id"], "approval": self.gate.grant(d["draft_id"], d["payload_sha256"])})
        self.assertEqual((r["error"]["type"], r["error"]["retry_after"]), ("rate_limited", 9))


class TestEndToEndLocal(unittest.TestCase):
    """Real LocalRequestsProvider + iCal busy times + approval gate; still no network."""

    def test_request_flow(self):
        clock = Clock()
        fb = FreeBusy.from_ics_text("BEGIN:VEVENT\nDTSTART:20261221T150000Z\nDTEND:20261221T160000Z\nEND:VEVENT\n")
        slots = [offer("s1", base=0, taxes=0, fees=0, mode="none", cat="appointment", title="Dentist", start="2026-12-20T15:00:00Z", end="2026-12-20T16:00:00Z"),
                 offer("s2", base=0, taxes=0, fees=0, mode="none", cat="appointment", title="Haircut", start="2026-12-21T15:00:00Z", end="2026-12-21T16:00:00Z")]
        prov = LocalRequestsProvider(slots, freebusy=fb, clock=clock)
        self.addCleanup(prov.close)
        from tara_booking import ApprovalGate
        gate = ApprovalGate(clock=clock)
        t = BookingTools(BookingConfig(enabled=True, writes_enabled=True, approver=gate, allowed_providers=("local_requests",),
                                       allowed_categories=("appointment",)), {"local_requests": prov}, freebusy=fb, clock=clock)
        self.addCleanup(t.close)
        found = t.search_availability("appointment", "2026-12-13T00:00:00Z", "2026-12-31T00:00:00Z")["offers"]
        self.assertEqual([o["offer_id"] for o in found], ["s1"])             # s2 clashes with the busy time
        d = t.draft_booking("local_requests", "s1")
        res = t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"]))
        self.assertEqual(res["booking"]["status"], "requested")             # a local request, nothing sent anywhere
        self.assertEqual(res["calendar_draft"]["note"][:16], "LOCAL DRAFT ONLY")
        self.assertIn("Dentist", prov.export_request_text(res["booking"]["provider_ref"]))
        self.assertEqual(t.search_availability("appointment", "2026-12-13T00:00:00Z", "2026-12-31T00:00:00Z")["offers"], [])
        c = t.draft_cancel(res["booking"]["booking_id"])
        out = t.apply_draft(c["draft_id"], gate.grant(c["draft_id"], c["payload_sha256"]))
        self.assertEqual(out["booking"]["status"], "cancelled")
        self.assertEqual(len(t.search_availability("appointment", "2026-12-13T00:00:00Z", "2026-12-31T00:00:00Z")["offers"]), 1)
        self.assertFalse(contains_card_number(repr(t.list_bookings())))
