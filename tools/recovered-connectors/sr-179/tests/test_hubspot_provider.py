import unittest
from urllib.parse import parse_qs, urlsplit

from tara_crm import BadRequest, NotFound, Unsupported
from tests.helpers import err, hs, make, ok

FIELDS_C = ["firstname", "lastname"]


def provider(script, **cfg):
    tools, tr, *_ = make(script, **cfg)
    return tools.provider, tr


class TestReads(unittest.TestCase):
    def test_search_request_and_records(self):
        p, tr = provider([ok({"results": [hs(1, firstname="Ada", lastname="L")], "paging": {"next": {"after": "25"}}})])
        recs, nxt = p.search("contact", "ada", FIELDS_C, 10, None)
        body = tr.calls[0]["body"]
        self.assertEqual((body["query"], body["limit"], body["properties"]), ("ada", 10, FIELDS_C))
        self.assertNotIn("after", body)
        self.assertEqual(recs[0]["id"], "1")
        self.assertEqual(recs[0]["properties"]["firstname"], "Ada")
        self.assertEqual(recs[0]["updated"], "2026-02-01T00:00:00.000Z")
        self.assertEqual(nxt, "25")

    def test_search_cursor_passed_and_validated(self):
        p, tr = provider([ok({"results": []})])
        p.search("deal", "x", ["dealname"], 5, "abc_12")
        self.assertEqual(tr.calls[0]["body"]["after"], "abc_12")
        with self.assertRaises(ValueError):
            p.search("deal", "x", ["dealname"], 5, "a b;c")

    def test_search_properties_are_the_requested_fields_only(self):
        p, tr = provider([ok({"results": []})])
        p.search("contact", "x", ["firstname"], 5, None)
        self.assertNotIn("email", tr.calls[0]["body"]["properties"])

    def test_archived_and_malformed_skipped(self):
        p, _ = provider([ok({"results": [hs(1, archived=True, firstname="Gone"), "junk", {"properties": {}},
                                         hs(2, firstname="Kept")]})])
        recs, _ = p.search("contact", "x", FIELDS_C, 5, None)
        self.assertEqual([r["id"] for r in recs], ["2"])

    def test_no_next_cursor(self):
        p, _ = provider([ok({"results": [hs(1)], "paging": {"next": {"after": "bad cursor!"}}})])
        self.assertIsNone(p.search("contact", "x", FIELDS_C, 5, None)[1])
        p, _ = provider([ok({"results": [hs(1)]})])
        self.assertIsNone(p.search("contact", "x", FIELDS_C, 5, None)[1])

    def test_get_maps_properties_param(self):
        p, tr = provider([ok(hs(42, dealname="Big"))])
        rec = p.get("deal", "42", ["dealname", "amount"])
        q = parse_qs(urlsplit(tr.calls[0]["url"]).query)
        self.assertEqual(q["properties"], ["dealname,amount"])
        self.assertTrue(urlsplit(tr.calls[0]["url"]).path.endswith("/deals/42"))
        self.assertEqual(rec["properties"]["dealname"], "Big")

    def test_get_archived_is_not_found(self):
        p, _ = provider([ok(hs(42, archived=True))])
        with self.assertRaises(NotFound):
            p.get("deal", "42", ["dealname"])

    def test_get_404(self):
        p, _ = provider([err(404, "nope")])
        with self.assertRaises(NotFound):
            p.get("contact", "7", FIELDS_C)

    def test_ids_must_be_digits(self):
        p, tr = provider([])
        for bad in ("abc", "1/../2", "", "12 3", "1" * 30, None):
            with self.assertRaises(ValueError, msg=repr(bad)):
                p.get("contact", bad, FIELDS_C)
        self.assertEqual(tr.calls, [])

    def test_list_params(self):
        p, tr = provider([ok({"results": [hs(1)]})])
        p.list("company", ["name"], 20, "77")
        q = parse_qs(urlsplit(tr.calls[0]["url"]).query)
        self.assertEqual((q["limit"], q["after"], q["properties"]), (["20"], ["77"], ["name"]))

    def test_notes_cannot_be_listed_or_searched(self):
        p, tr = provider([])
        with self.assertRaises(Unsupported):
            p.list("note", ["body"], 5, None)
        with self.assertRaises(Unsupported):
            p.search("note", "x", ["body"], 5, None)
        self.assertEqual(tr.calls, [])

    def test_note_properties_renamed_and_html_stripped(self):
        p, tr = provider([ok(hs(5, hs_note_body="<p>Hi <b>there</b></p>", hs_timestamp="2026-01-01T00:00:00Z"))])
        rec = p.get("note", "5", ["body", "timestamp"])
        q = parse_qs(urlsplit(tr.calls[0]["url"]).query)
        self.assertEqual(q["properties"], ["hs_note_body,hs_timestamp"])
        self.assertEqual(rec["properties"], {"body": "Hi there", "timestamp": "2026-01-01T00:00:00Z"})

    def test_related_two_step(self):
        p, tr = provider([ok({"results": [{"toObjectId": 11}, {"toObjectId": "12"}, {"toObjectId": "x"}, "junk"],
                              "paging": {"next": {"after": "9"}}}),
                          ok({"results": [hs(11, hs_note_body="<p>a</p>"), hs(12, hs_note_body="b")]})])
        recs, nxt = p.related("contact", "3", "note", ["body"], 10, None)
        self.assertEqual(urlsplit(tr.calls[0]["url"]).path, "/crm/v4/objects/contacts/3/associations/notes")
        self.assertEqual(tr.calls[1]["body"]["inputs"], [{"id": "11"}, {"id": "12"}])
        self.assertEqual([r["properties"]["body"] for r in recs], ["a", "b"])
        self.assertEqual(nxt, "9")

    def test_related_empty_skips_batch_read(self):
        p, tr = provider([ok({"results": []})])
        self.assertEqual(p.related("deal", "3", "contact", FIELDS_C, 10, None), ([], None))
        self.assertEqual(len(tr.calls), 1)

    def test_related_from_note_unsupported(self):
        p, _ = provider([])
        with self.assertRaises(Unsupported):
            p.related("note", "1", "contact", FIELDS_C, 5, None)

    def test_pipelines_trimmed(self):
        p, _ = provider([ok({"results": [{"id": "default", "label": "Sales", "secret": "x",
                                          "stages": [{"id": "s1", "label": "New", "displayOrder": 0, "metadata": {}}]}]})])
        self.assertEqual(p.pipelines(), [{"id": "default", "label": "Sales",
                                          "stages": [{"id": "s1", "label": "New", "order": 0}]}])


class TestApply(unittest.TestCase):
    def test_add_note_payload(self):
        p, tr = provider([ok({"id": "500"})])
        out = p.apply("add_note", {"object_type": "contact", "object_id": "3", "body": "a <b> & c\nline2"})
        self.assertEqual(out, {"id": "500"})
        c = tr.calls[0]
        self.assertEqual((c["method"], urlsplit(c["url"]).path), ("POST", "/crm/v3/objects/notes"))
        props = c["body"]["properties"]
        self.assertEqual(props["hs_note_body"], "a &lt;b&gt; &amp; c<br>line2")
        self.assertEqual(props["hs_timestamp"], "2026-01-01T00:00:00.000Z")
        assoc = c["body"]["associations"][0]
        self.assertEqual(assoc["to"], {"id": "3"})
        self.assertEqual(assoc["types"][0]["associationTypeId"], 202)

    def test_assoc_ids_per_type_and_override(self):
        p, tr = provider([ok({"id": "1"}), ok({"id": "2"})])
        p.apply("add_note", {"object_type": "company", "object_id": "3", "body": "x"})
        p.apply("add_note", {"object_type": "deal", "object_id": "3", "body": "x"})
        ids = [c["body"]["associations"][0]["types"][0]["associationTypeId"] for c in tr.calls]
        self.assertEqual(ids, [190, 214])
        p.assoc["deal"] = 1
        self.assertEqual(p.assoc["deal"], 1)

    def test_update_stage_payload(self):
        p, tr = provider([ok({"id": "8"})])
        p.apply("update_deal_stage", {"object_type": "deal", "object_id": "8", "stage": "closedwon", "pipeline": "default"})
        c = tr.calls[0]
        self.assertEqual((c["method"], urlsplit(c["url"]).path), ("PATCH", "/crm/v3/objects/deals/8"))
        self.assertEqual(c["body"], {"properties": {"dealstage": "closedwon", "pipeline": "default"}})

    def test_bad_stage_and_unknown_kind(self):
        p, tr = provider([])
        with self.assertRaises(ValueError):
            p.apply("update_deal_stage", {"object_type": "deal", "object_id": "8", "stage": "a b"})
        with self.assertRaises(Unsupported):
            p.apply("delete_contact", {})
        self.assertEqual(tr.calls, [])

    def test_bad_request_is_not_uncertain(self):
        p, _ = provider([err(400, "bad")])
        with self.assertRaises(BadRequest) as cm:
            p.apply("update_deal_stage", {"object_type": "deal", "object_id": "8", "stage": "x"})
        self.assertFalse(cm.exception.uncertain)
