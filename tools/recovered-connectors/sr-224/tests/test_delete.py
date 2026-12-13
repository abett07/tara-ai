import unittest

from tara_salesforce import (Conflict, DisallowedRequest, FeatureDisabled, TargetNotAllowed, WritesDisabled, build_tool_registry,
                             call_tool, classify)
from tests.helpers import ACC, ACC2, IDS, OPP, STAMP, V, approve, make, ok, rec, recs

STAMP2 = "2026-03-01T00:00:00.000+0000"


def acc_row(**kw):
    d = dict(Name="Old Acme", Industry="Tech", LastModifiedDate=STAMP)
    d.update(kw)
    return rec("Account", ACC, **d)


def dmake(script=(), **cfg):
    kw = dict(writes_enabled=True, allow_delete=True, delete_allowed_objects=["Account"], write_allowed_ids=IDS)
    kw.update(cfg)
    return make(script, **kw)


class TestDeleteIsOffByDefault(unittest.TestCase):
    def test_default_config_cannot_draft_a_delete(self):
        e = make([], writes_enabled=True, write_allowed_ids=IDS, delete_allowed_objects=["Account"])
        with self.assertRaises(FeatureDisabled):
            e.tools.draft_delete("Account", ACC)
        self.assertEqual(e.tr.calls, [])

    def test_http_layer_refuses_delete_without_flag_even_if_called_directly(self):
        e = make([])
        with self.assertRaises(DisallowedRequest):
            e.http.request("DELETE", V + "/sobjects/Account/" + ACC, write=True)
        with self.assertRaises(DisallowedRequest):
            e.provider.apply("delete_record", {"object_type": "Account", "object_id": ACC})
        self.assertEqual(e.tr.calls, [])

    def test_registry_has_no_delete_tool_by_default(self):
        e = make([])
        self.assertNotIn("sf_draft_delete", build_tool_registry(e.tools))
        self.assertIn("sf_draft_delete", build_tool_registry(dmake([]).tools))
        self.assertNotIn("sf_draft_delete", build_tool_registry(dmake([]).tools, include_writes=False))

    def test_registry_call_reports_disabled(self):
        e = make([], write_allowed_ids=IDS)
        reg = build_tool_registry(e.tools)
        self.assertEqual(call_tool(reg, "sf_draft_delete", {"object_type": "Account", "id": ACC})["error"]["type"], "unknown_tool")

    def test_no_bulk_or_collection_delete_exists(self):
        for obj in ("tools", "provider", "http"):
            o = getattr(dmake([]), obj)
            for name in dir(o):
                self.assertFalse(any(w in name.lower() for w in ("bulk", "delete_many", "purge", "truncate", "empty_recycle")), name)
        for p in (V + "/composite/sobjects", V + "/sobjects/Account", V + "/query", "/services/data/v60.0/jobs/ingest/750000000000001"):
            with self.assertRaises(DisallowedRequest):
                classify("DELETE", p, allow_delete=True)


class TestDeleteWhenEnabled(unittest.TestCase):
    def test_type_and_record_lists_still_apply(self):
        e = dmake([])
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_delete("Contact", "003000000000001AAA")          # type not in delete_allowed_objects
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_delete("Account", ACC2)                           # record not allow-listed
        with self.assertRaises(ValueError):
            e.tools.draft_delete("Account", "bad")
        self.assertEqual(e.tr.calls, [])

    def test_preview_shows_what_would_be_removed(self):
        e = dmake([ok(recs(acc_row()))])
        d = e.tools.draft_delete("Account", ACC)
        self.assertEqual(d["kind"], "delete_record")
        self.assertIn("DELETES", d["note"])
        names = {r["field"]: r for r in d["diff"]}
        self.assertEqual(names["Name"]["before"], "Old Acme")
        self.assertIsNone(names["Name"]["after"])
        self.assertEqual([c["method"] for c in e.tr.calls], ["GET"])

    def test_full_flow_needs_approval_then_deletes_one_record(self):
        e = dmake([ok(recs(acc_row())), ok(recs(acc_row())), ok(recs(acc_row())), ok(None, 204)])
        d = e.tools.draft_delete("Account", ACC)
        from tara_salesforce import ApprovalRequired
        with self.assertRaises(ApprovalRequired):
            e.tools.apply_draft(d["draft_id"], None)
        self.assertEqual([c["method"] for c in e.tr.calls].count("DELETE"), 0)
        r = e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_delete_record"))
        self.assertEqual(r, {"ok": True, "action": "apply_delete_record", "id": ACC})
        c = e.tr.calls[-1]
        self.assertEqual((c["method"], c["path"]), ("DELETE", V + "/sobjects/Account/" + ACC))
        self.assertEqual([x["method"] for x in e.tr.calls].count("DELETE"), 1)

    def test_writes_flag_still_required(self):
        e = dmake([ok(recs(acc_row()))], writes_enabled=False)
        d = e.tools.draft_delete("Account", ACC)
        with self.assertRaises(WritesDisabled):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_delete_record"))

    def test_conflict_blocks_delete(self):
        e = dmake([ok(recs(acc_row())), ok(recs(acc_row(LastModifiedDate=STAMP2)))])
        d = e.tools.draft_delete("Account", ACC)
        with self.assertRaises(Conflict):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_delete_record"))

    def test_turning_delete_off_after_drafting_blocks_apply(self):
        e = dmake([ok(recs(acc_row()))])
        d = e.tools.draft_delete("Account", ACC)
        e.config.allow_delete = False
        with self.assertRaises(FeatureDisabled):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_delete_record"))
        self.assertEqual([c["method"] for c in e.tr.calls], ["GET"])

    def test_delete_flow_via_registry(self):
        e = dmake([ok(recs(acc_row()))])
        reg = build_tool_registry(e.tools)
        r = call_tool(reg, "sf_draft_delete", {"object_type": "Account", "id": ACC})
        self.assertFalse(r["isError"])
        self.assertEqual(r["result"]["kind"], "delete_record")


if __name__ == "__main__":
    unittest.main()
