import os
import tempfile
import unittest

from tara_rcs import MessageStore

from .helpers import NOW, NUM, NUM2, Clock


class StoreTests(unittest.TestCase):
    def setUp(self):
        self.clock = Clock()
        self.st = MessageStore(":memory:", self.clock)
        self.addCleanup(self.st.close)

    def test_add_and_dedupe(self):
        self.assertTrue(self.st.add_message("m1", NUM, "in", "text", "hi", NOW - 5))
        self.assertFalse(self.st.add_message("m1", NUM, "in", "text", "hi again", NOW - 4))
        self.assertEqual(self.st.count(), 1)
        self.assertEqual(self.st.get_message("m1")["text"], "hi")

    def test_direction_constraint(self):
        with self.assertRaises(ValueError):
            self.st.add_message("m1", NUM, "sideways", "text", "x", NOW)
        self.assertEqual(self.st.count(), 0)

    def test_inbound_updates_last_inbound_monotonic(self):
        self.st.add_message("m1", NUM, "in", "text", "a", NOW - 10)
        self.st.add_message("m2", NUM, "in", "text", "b", NOW - 50)
        self.assertEqual(self.st.contact(NUM)["last_inbound"], NOW - 10)

    def test_status_moves_forward_only(self):
        self.st.add_message("o1", NUM, "out", "text", "x", NOW, "accepted")
        self.assertTrue(self.st.update_status("o1", "delivered"))
        self.assertFalse(self.st.update_status("o1", "delivered"))
        self.assertFalse(self.st.update_status("o1", "sent"))
        self.assertTrue(self.st.update_status("o1", "read"))
        self.assertEqual(self.st.get_message("o1")["status"], "read")

    def test_failed_always_wins(self):
        self.st.add_message("o1", NUM, "out", "text", "x", NOW, "read")
        self.assertTrue(self.st.update_status("o1", "failed"))

    def test_status_ignores_inbound_and_unknown(self):
        self.st.add_message("i1", NUM, "in", "text", "x", NOW)
        self.assertFalse(self.st.update_status("i1", "read"))
        self.assertFalse(self.st.update_status("nope", "read"))

    def test_optin_record(self):
        self.assertFalse(self.st.is_opted_in(NUM))
        self.st.set_optin(NUM, "form", NOW - 10)
        self.assertTrue(self.st.is_opted_in(NUM))
        c = self.st.contact(NUM)
        self.assertEqual((c["optin_source"], c["opted_in_at"]), ("form", NOW - 10))

    def test_optin_expires(self):
        self.st.set_optin(NUM, "form", NOW - 1000)
        self.assertTrue(self.st.is_opted_in(NUM, 2000))
        self.assertFalse(self.st.is_opted_in(NUM, 500))
        self.assertTrue(self.st.is_opted_in(NUM, 0))        # 0 = never expires

    def test_optout_withdraws_optin(self):
        self.st.set_optin(NUM, "form")
        self.st.set_optout(NUM)
        self.assertTrue(self.st.is_opted_out(NUM))
        self.assertFalse(self.st.is_opted_in(NUM))

    def test_set_optin_does_not_clear_optout(self):
        self.st.set_optout(NUM)
        self.st.set_optin(NUM, "form")
        self.assertTrue(self.st.is_opted_out(NUM))
        self.assertFalse(self.st.is_opted_in(NUM))

    def test_clear_optout(self):
        self.st.set_optout(NUM)
        self.st.clear_optout(NUM, "inbound keyword")
        self.assertFalse(self.st.is_opted_out(NUM))
        self.assertTrue(self.st.is_opted_in(NUM))

    def test_optouts_listing(self):
        self.st.set_optout(NUM, NOW - 5)
        self.st.set_optout(NUM2, NOW - 1)
        self.assertEqual([r["number"] for r in self.st.optouts()], [NUM2, NUM])

    def test_capability_cache(self):
        self.assertIsNone(self.st.capability(NUM, 3600))
        self.st.set_capability(NUM, True, "A,B")
        self.assertEqual(self.st.capability(NUM, 3600), (True, "A,B", 0))
        self.clock.advance(4000)
        self.assertIsNone(self.st.capability(NUM, 3600))
        self.st.set_capability(NUM, False)
        self.assertEqual(self.st.capability(NUM, 3600)[0], False)

    def test_capability_does_not_touch_consent(self):
        self.st.set_optin(NUM, "form")
        self.st.set_capability(NUM, True, "")
        self.assertTrue(self.st.is_opted_in(NUM))

    def test_cap_enforced(self):
        st = MessageStore(":memory:", self.clock, max_messages=100)
        self.addCleanup(st.close)
        for i in range(120):
            st.add_message("m%d" % i, NUM, "in", "text", "x", NOW - 1000 + i)
        self.assertEqual(st.count(), 100)
        self.assertIsNone(st.get_message("m0"))
        self.assertIsNotNone(st.get_message("m119"))

    def test_prune(self):
        self.st.add_message("old", NUM, "in", "text", "x", NOW - 100 * 86400)
        self.st.add_message("new", NUM, "in", "text", "x", NOW - 86400)
        self.assertEqual(self.st.prune(), 1)
        self.assertEqual(self.st.count(), 1)

    def test_prune_disabled(self):
        st = MessageStore(":memory:", self.clock, retention_days=0)
        self.addCleanup(st.close)
        st.add_message("old", NUM, "in", "text", "x", 1)
        self.assertEqual(st.prune(), 0)

    def test_delete_conversation_keeps_consent(self):
        self.st.add_message("m1", NUM, "in", "text", "x", NOW)
        self.st.set_optout(NUM)
        self.assertEqual(self.st.delete_conversation(NUM), 1)
        self.assertTrue(self.st.is_opted_out(NUM))

    def test_messages_order_and_before(self):
        for i in range(5):
            self.st.add_message("m%d" % i, NUM, "in", "text", "t%d" % i, NOW - 100 + i)
        got = self.st.messages(NUM, 3)
        self.assertEqual([m["msg_id"] for m in got], ["m2", "m3", "m4"])
        older = self.st.messages(NUM, 10, before_ts=NOW - 98)
        self.assertEqual([m["msg_id"] for m in older], ["m0", "m1"])

    def test_search_escapes_wildcards(self):
        self.st.add_message("m1", NUM, "in", "text", "100% sure", NOW)
        self.st.add_message("m2", NUM, "in", "text", "totally", NOW)
        self.assertEqual([r["msg_id"] for r in self.st.search([NUM], "100%")], ["m1"])
        self.assertEqual(self.st.search([NUM], "_otal"), [])
        self.assertEqual(self.st.search([], "x"), [])

    def test_search_limited_to_numbers(self):
        self.st.add_message("m1", NUM, "in", "text", "hello", NOW)
        self.st.add_message("m2", NUM2, "in", "text", "hello", NOW)
        self.assertEqual([r["msg_id"] for r in self.st.search([NUM], "hello")], ["m1"])

    def test_sql_injection_is_inert(self):
        self.st.add_message("m1", NUM, "in", "text", "x", NOW)
        self.assertEqual(self.st.search([NUM], "'; DROP TABLE messages; --"), [])
        self.assertEqual(self.st.count(), 1)

    def test_conversations(self):
        self.st.add_message("m1", NUM, "in", "text", "x", NOW - 10)
        self.st.add_message("m2", NUM2, "in", "text", "x", NOW - 5)
        self.st.set_optin(NUM, "f")
        rows = self.st.conversations([NUM, NUM2])
        self.assertEqual([r["number"] for r in rows], [NUM2, NUM])
        self.assertEqual(rows[1]["opted_in"], 1)
        self.assertEqual(self.st.conversations([]), [])
        self.assertEqual(self.st.conversations([NUM2])[0]["messages"], 1)

    def test_file_database_persists(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "rcs.db")
            with MessageStore(p, self.clock) as a:
                a.add_message("m1", NUM, "in", "text", "kept", NOW)
                a.set_optin(NUM, "form")
            with MessageStore(p, self.clock) as b:
                self.assertEqual(b.get_message("m1")["text"], "kept")
                self.assertTrue(b.is_opted_in(NUM))


if __name__ == "__main__":
    unittest.main()
