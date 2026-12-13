import unittest

from tara_granola import ApprovalGate
from tara_granola.actions import extract_action_items
from tara_granola.drafts import DraftStore
from tara_granola.errors import DraftNotFound, DraftStateError, LimitExceeded, NotFound
from tara_granola.store import MeetingStore
from tests.helpers import Clock


def mtg(notes="", turns=(), acts=(), title="T"):
    return {"ref": "r", "title": title, "created": None, "participants": [], "notes": notes, "turns": list(turns),
            "action_items": list(acts), "source": "export", "warnings": []}


def turn(sp, text, start=None):
    return {"speaker": sp, "text": text, "start": start}


class ActionTests(unittest.TestCase):
    def texts(self, m):
        return [a["text"] for a in extract_action_items(m)]

    def test_explicit_first(self):
        out = extract_action_items(mtg(acts=[{"text": "Do A", "owner": "Bo", "due": "", "source": "explicit"}]))
        self.assertEqual((out[0]["text"], out[0]["owner"], out[0]["source"]), ("Do A", "Bo", "explicit"))

    def test_checkbox_in_notes(self):
        out = extract_action_items(mtg(notes="- [ ] Email the vendor\n- [x] Done thing"))
        self.assertEqual([a["text"] for a in out], ["Email the vendor"])
        self.assertEqual(out[0]["source"], "explicit")

    def test_first_person_uses_speaker(self):
        out = extract_action_items(mtg(turns=[turn("Alice", "I will send the report by Friday.")]))
        self.assertEqual((out[0]["owner"], out[0]["due"], out[0]["source"]), ("Alice", "friday", "heuristic"))

    def test_them_is_not_an_owner(self):
        out = extract_action_items(mtg(turns=[turn("Them", "I will call the bank tomorrow.")]))
        self.assertEqual(out[0]["owner"], "")

    def test_named_owner_and_need(self):
        out = extract_action_items(mtg(notes="Dana needs to review the budget by 2026-12-20. The team has to ship it."))
        self.assertEqual(out[0]["owner"], "Dana")
        self.assertEqual(out[0]["due"], "2026-12-20")
        self.assertEqual(len(out), 2)

    def test_not_a_name(self):
        out = extract_action_items(mtg(notes="We will meet again soon enough."))
        self.assertEqual(out[0]["owner"], "")

    def test_prefix_and_ask(self):
        t = self.texts(mtg(notes="Action item: book the room.\nPlease share the slides with everyone."))
        self.assertEqual(t, ["book the room.", "Please share the slides with everyone."])

    def test_dedup_and_cap(self):
        m = mtg(notes="\n".join("Todo: task number %d here" % i for i in range(20)) + "\nTodo: task number 1 here")
        self.assertEqual(len(extract_action_items(m, max_items=5)), 5)
        self.assertEqual(len(extract_action_items(m)), 20)

    def test_secrets_redacted_in_items(self):
        self.assertNotIn("hunter2", self.texts(mtg(notes="Todo: rotate password=hunter2 today")))

    def test_nothing_found(self):
        self.assertEqual(extract_action_items(mtg(notes="We talked about lunch.")), [])


class StoreTests(unittest.TestCase):
    def mk(self, **kw):
        c = Clock()
        return MeetingStore(c, **kw), c

    def put(self, s, mid="gm_000000000001", days=1, meeting=None):
        return s.put(mid, meeting or mtg("pricing talk", [turn("A", "the budget is fine", 3)]), {"by": "x"}, days, True)

    def test_put_get_list(self):
        s, _ = self.mk()
        self.put(s)
        self.assertEqual(s.get("gm_000000000001")["meeting"]["title"], "T")
        self.assertEqual(len(s.list()), 1)

    def test_get_returns_copy(self):
        s, _ = self.mk()
        self.put(s)
        s.get("gm_000000000001")["meeting"]["title"] = "changed"
        self.assertEqual(s.get("gm_000000000001")["meeting"]["title"], "T")

    def test_bad_ids(self):
        s, _ = self.mk()
        for bad in ("x", None, 5, "gm_zz", "gm_000000000001 "):
            with self.assertRaises(NotFound):
                s.get(bad)

    def test_expiry_hides_and_deletes(self):
        s, c = self.mk()
        self.put(s)
        c.advance(86400 - 1)
        self.assertEqual(s.count(), 1)
        c.advance(2)
        with self.assertRaises(NotFound):
            s.get("gm_000000000001")
        self.assertEqual(s.count(), 0)

    def test_purge_count(self):
        s, c = self.mk()
        self.put(s, "gm_000000000001", 1)
        self.put(s, "gm_000000000002", 5)
        c.advance(2 * 86400)
        self.assertEqual(s.purge_expired(), 1)

    def test_capacity(self):
        s, _ = self.mk(max_meetings=1)
        self.put(s)
        with self.assertRaises(LimitExceeded):
            self.put(s, "gm_000000000002")
        self.put(s)  # replacing is fine

    def test_delete(self):
        s, _ = self.mk()
        self.put(s)
        self.assertTrue(s.delete("gm_000000000001"))
        self.assertFalse(s.delete("gm_000000000001"))

    def test_search_and_where(self):
        s, _ = self.mk()
        self.put(s)
        hits = s.search("budget")
        self.assertEqual((hits[0]["where"], hits[0]["start"]), ("transcript", 3))
        self.assertEqual(s.search("pricing")[0]["where"], "notes")
        self.assertEqual(s.search("nothingmatches"), [])
        self.assertEqual(s.search("   "), [])

    def test_search_all_words_required(self):
        s, _ = self.mk()
        self.put(s)
        self.assertEqual(len(s.search("budget fine")), 1)
        self.assertEqual(s.search("budget zebra"), [])

    def test_search_skips_expired(self):
        s, c = self.mk()
        self.put(s)
        c.advance(2 * 86400)
        self.assertEqual(s.search("budget"), [])


class DraftGateTests(unittest.TestCase):
    def setUp(self):
        self.c = Clock()
        self.ds, self.gate = DraftStore(self.c, ttl=3600, max_drafts=2), ApprovalGate(self.c)
        self.d = self.ds.create("handoff", {"a": 1})

    def pv(self):
        return self.d.preview("handoff")

    def test_hash_binds_content(self):
        self.assertNotEqual(self.d.sha256, self.ds.create("handoff", {"a": 2}).sha256)

    def test_token_single_use(self):
        t = self.gate.grant(self.d.id, self.d.sha256, "handoff")
        self.assertIs(self.gate(self.d.id, t, self.pv()), True)
        self.assertIs(self.gate(self.d.id, t, self.pv()), False)

    def test_token_expires_at_600(self):
        t = self.gate.grant(self.d.id, self.d.sha256, "handoff")
        self.c.advance(601)
        self.assertIs(self.gate(self.d.id, t, self.pv()), False)

    def test_ttl_capped_at_600(self):
        self.assertEqual(ApprovalGate(self.c, ttl=99999).ttl, 600)

    def test_wrong_draft_hash_action_not_consumed(self):
        t = self.gate.grant(self.d.id, self.d.sha256, "handoff")
        self.assertIs(self.gate("drf_000000000000", t, self.pv()), False)
        self.assertIs(self.gate(self.d.id, t, dict(self.pv(), payload_sha256="0" * 64)), False)
        self.assertIs(self.gate(self.d.id, t, dict(self.pv(), action="other")), False)
        self.assertIs(self.gate(self.d.id, t, self.pv()), True)

    def test_grant_must_be_fully_bound(self):
        for args in ((self.d.id, None, "handoff"), (self.d.id, self.d.sha256, None), (None, "x", "handoff"), (self.d.id, "", "h")):
            with self.assertRaises(ValueError):
                self.gate.grant(*args)

    def test_garbage_tokens(self):
        for bad in (None, 5, "", "appr_nope", ["x"]):
            self.assertIs(self.gate(self.d.id, bad, self.pv()), False)

    def test_draft_ids_and_expiry_and_cap(self):
        with self.assertRaises(DraftNotFound):
            self.ds.get("bad", "handoff")
        with self.assertRaises(DraftNotFound):
            self.ds.get(self.d.id, "other-kind")
        self.ds.create("handoff", {"b": 1})
        with self.assertRaises(DraftStateError):
            self.ds.create("handoff", {"c": 1})
        self.c.advance(3601)
        with self.assertRaises(DraftStateError):
            self.ds.get(self.d.id, "handoff")

    def test_discard(self):
        self.assertTrue(self.ds.discard(self.d.id))
        self.assertFalse(self.ds.discard(self.d.id))


if __name__ == "__main__":
    unittest.main()
