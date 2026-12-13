import unittest

from tara_whatsapp import MessageStore

from .helpers import NOW, NUM, NUM2, Clock


class StoreTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.st = MessageStore(":memory:", self.clock, max_messages=1000, retention_days=90)
        self.addCleanup(self.st.close)

    def test_add_and_dedup(self):
        self.assertTrue(self.st.add_message("wamid.AAAAA", NUM, "in", "text", "hi", NOW))
        self.assertFalse(self.st.add_message("wamid.AAAAA", NUM, "in", "text", "hi again", NOW + 5))
        self.assertEqual(self.st.count(), 1)
        self.assertEqual(self.st.messages(NUM)[0]["text"], "hi")

    def test_last_inbound_tracks_max(self):
        self.st.add_message("wamid.A0001", NUM, "in", "text", "a", NOW)
        self.st.add_message("wamid.A0002", NUM, "in", "text", "b", NOW - 500)
        self.assertEqual(self.st.last_inbound(NUM), NOW)

    def test_outbound_does_not_open_window(self):
        self.st.add_message("wamid.B0001", NUM, "out", "text", "reply", NOW, "accepted")
        self.assertEqual(self.st.last_inbound(NUM), 0)

    def test_unknown_contact(self):
        self.assertIsNone(self.st.contact(NUM))
        self.assertEqual(self.st.last_inbound(NUM), 0)
        self.assertFalse(self.st.is_opted_out(NUM))

    def test_messages_order_and_limit(self):
        for i in range(5):
            self.st.add_message("wamid.C000%d" % i, NUM, "in", "text", "m%d" % i, NOW + i)
        got = self.st.messages(NUM, 3)
        self.assertEqual([m["text"] for m in got], ["m2", "m3", "m4"])
        before = self.st.messages(NUM, 10, before_ts=NOW + 2)
        self.assertEqual([m["text"] for m in before], ["m0", "m1"])

    def test_conversations(self):
        self.st.add_message("wamid.D0001", NUM, "in", "text", "a", NOW)
        self.st.add_message("wamid.D0002", NUM2, "in", "text", "b", NOW + 10)
        self.st.set_profile_name(NUM, "Ann")
        rows = self.st.conversations([NUM, NUM2])
        self.assertEqual([r["wa_id"] for r in rows], [NUM2, NUM])
        self.assertEqual(rows[1]["profile_name"], "Ann")
        self.assertEqual(self.st.conversations([NUM], 1)[0]["wa_id"], NUM)
        self.assertEqual(self.st.conversations([]), [])
        self.assertEqual(self.st.conversations(["15550000000"]), [])

    def test_search_escapes_wildcards(self):
        self.st.add_message("wamid.E0001", NUM, "in", "text", "100% sure", NOW)
        self.st.add_message("wamid.E0002", NUM, "in", "text", "a_b", NOW + 1)
        self.st.add_message("wamid.E0003", NUM, "in", "text", "axb", NOW + 2)
        self.assertEqual(len(self.st.search([NUM], "%")), 1)
        self.assertEqual(len(self.st.search([NUM], "_")), 1)
        self.assertEqual(len(self.st.search([NUM], "a_b")), 1)
        self.assertEqual(len(self.st.search([NUM], "SURE")), 1)
        self.assertEqual(self.st.search([], "x"), [])

    def test_search_is_scoped_to_numbers(self):
        self.st.add_message("wamid.F0001", NUM2, "in", "text", "secret plan", NOW)
        self.assertEqual(self.st.search([NUM], "secret"), [])

    def test_sql_injection_is_inert(self):
        self.st.add_message("wamid.G0001", NUM, "in", "text", "x", NOW)
        self.assertEqual(self.st.search([NUM], "'; DROP TABLE messages; --"), [])
        self.assertEqual(self.st.count(), 1)

    def test_status_moves_forward_only(self):
        self.st.add_message("wamid.H0001", NUM, "out", "text", "x", NOW, "accepted")
        self.assertTrue(self.st.update_status("wamid.H0001", "sent"))
        self.assertTrue(self.st.update_status("wamid.H0001", "read"))
        self.assertFalse(self.st.update_status("wamid.H0001", "delivered"))
        self.assertEqual(self.st.get_message("wamid.H0001")["status"], "read")
        self.assertTrue(self.st.update_status("wamid.H0001", "failed"))
        self.assertFalse(self.st.update_status("wamid.NOPE0", "sent"))

    def test_status_ignores_inbound_rows(self):
        self.st.add_message("wamid.I0001", NUM, "in", "text", "x", NOW)
        self.assertFalse(self.st.update_status("wamid.I0001", "read"))

    def test_optout_roundtrip(self):
        self.st.set_optout(NUM, True, NOW)
        self.assertTrue(self.st.is_opted_out(NUM))
        self.assertEqual(self.st.optouts(), [{"wa_id": NUM, "opted_out_at": NOW}])
        self.st.set_optout(NUM, False)
        self.assertFalse(self.st.is_opted_out(NUM))
        self.assertEqual(self.st.optouts(), [])

    def test_optout_survives_new_inbound(self):
        self.st.set_optout(NUM, True, NOW)
        self.st.add_message("wamid.J0001", NUM, "in", "text", "hello", NOW + 1)
        self.assertTrue(self.st.is_opted_out(NUM))

    def test_prune_retention(self):
        self.st.add_message("wamid.K0001", NUM, "in", "text", "old", NOW - 100 * 86400)
        self.st.add_message("wamid.K0002", NUM, "in", "text", "new", NOW - 10)
        self.assertEqual(self.st.prune(), 1)
        self.assertEqual(self.st.count(), 1)

    def test_prune_disabled_when_zero(self):
        st = MessageStore(":memory:", self.clock, retention_days=0)
        self.addCleanup(st.close)
        st.add_message("wamid.L0001", NUM, "in", "text", "old", 1000)
        self.assertEqual(st.prune(), 0)

    def test_cap_drops_oldest(self):
        st = MessageStore(":memory:", self.clock, max_messages=100)
        self.addCleanup(st.close)
        for i in range(105):
            st.add_message("wamid.M%04d" % i, NUM, "in", "text", "m%d" % i, NOW + i)
        self.assertEqual(st.count(), 100)
        self.assertIsNone(st.get_message("wamid.M0000"))
        self.assertIsNotNone(st.get_message("wamid.M0104"))

    def test_delete_conversation(self):
        self.st.add_message("wamid.N0001", NUM, "in", "text", "a", NOW)
        self.st.set_profile_name(NUM, "Ann")
        self.st.set_optout(NUM, True, NOW)
        self.assertEqual(self.st.delete_conversation(NUM), 1)
        self.assertEqual(self.st.count(), 0)
        self.assertEqual(self.st.contact(NUM)["profile_name"], "")
        self.assertTrue(self.st.is_opted_out(NUM))      # the opt-out must survive erasure

    def test_context_manager_closes(self):
        with MessageStore(":memory:") as s:
            s.count()
        with self.assertRaises(Exception):
            s.count()
