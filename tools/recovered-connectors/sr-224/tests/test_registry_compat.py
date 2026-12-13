import inspect
import unittest

from tara_salesforce import (CrmCompatProvider, NotFound, TargetNotAllowed, Unsupported, build_tool_registry, call_tool)
from tests.helpers import ACC, CON, FAKE_TOKEN, IDS, OPP, STAMP, V, err, make, ok, rec, recs

READ = {"sf_info", "sf_query", "sf_get", "sf_search", "sf_limits", "sf_list_stages"}
WRITE = {"sf_draft_create", "sf_draft_update", "sf_draft_log_task", "sf_draft_stage", "sf_show_draft", "sf_discard_draft", "sf_apply_draft"}


class TestRegistry(unittest.TestCase):
    def test_names(self):
        e = make([])
        self.assertEqual(set(build_tool_registry(e.tools, include_writes=False)), READ)
        self.assertEqual(set(build_tool_registry(e.tools)), READ | WRITE)

    def test_specs_are_strict_and_secret_free(self):
        reg = build_tool_registry(make([]).tools)
        for n, s in reg.items():
            self.assertTrue(s["description"])
            self.assertIs(s["inputSchema"]["additionalProperties"], False)
            self.assertNotIn(FAKE_TOKEN, str(s))
        self.assertIn("Nothing is sent", reg["sf_draft_update"]["description"])
        self.assertIn("approval", reg["sf_apply_draft"]["description"])
        self.assertIn("raw SOQL", reg["sf_query"]["description"])

    def test_call_ok_and_errors(self):
        e = make([ok(recs(rec("Account", ACC, Name="A")))])
        reg = build_tool_registry(e.tools)
        r = call_tool(reg, "sf_query", {"object_type": "Account", "fields": ["Name"]})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])
        self.assertEqual(call_tool(reg, "nope")["error"]["type"], "unknown_tool")
        self.assertEqual(call_tool(reg, "sf_get", {"object_type": "Account", "id": "bad"})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "sf_info", {"x": 1})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "sf_query", {"object_type": "Account", "where": [{"field": "Email", "op": "=", "value": "x"}]})["error"]["type"], "invalid_query")
        self.assertEqual(call_tool(reg, "sf_draft_update", {"object_type": "Account", "id": ACC2 if False else "001000000000009AAA", "fields": {"Name": "x"}})["error"]["type"], "target_not_allowed")

    def test_errors_are_redacted(self):
        e = make([err(400, "X", "leak " + FAKE_TOKEN + " bob@example.com")])
        r = call_tool(build_tool_registry(e.tools), "sf_query", {"object_type": "Account", "fields": ["Name"]})
        self.assertTrue(r["isError"])
        self.assertNotIn(FAKE_TOKEN, str(r))
        self.assertNotIn("bob@example.com", str(r))

    def test_disabled_error_code(self):
        e = make([], enabled=False)
        self.assertEqual(call_tool(build_tool_registry(e.tools), "sf_info")["error"]["type"], "feature_disabled")

    def test_apply_without_approval_via_registry(self):
        e = make([ok(recs(rec("Opportunity", OPP, Name="a", LastModifiedDate=STAMP))), ok(recs(rec("Opportunity", OPP, Name="a", LastModifiedDate=STAMP)))],
                 writes_enabled=True, write_allowed_ids=IDS)
        reg = build_tool_registry(e.tools)
        d = call_tool(reg, "sf_draft_update", {"object_type": "Opportunity", "id": OPP, "fields": {"Name": "b"}})["result"]
        r = call_tool(reg, "sf_apply_draft", {"draft_id": d["draft_id"]})
        self.assertEqual(r["error"]["type"], "approval_required")


ACC2 = "001000000000002AAA"
REFERENCE = {   # method -> parameter names of tara_crm.provider.CrmProvider (SR-179), copied here: nothing is imported
    "search": ["otype", "query", "fields", "limit", "cursor"], "get": ["otype", "oid", "fields"],
    "list": ["otype", "fields", "limit", "cursor"], "related": ["otype", "oid", "to_type", "fields", "limit", "cursor"],
    "pipelines": [], "apply": ["kind", "payload"]}


def cmake(script=(), **cfg):
    e = make(script, **cfg)
    return e, CrmCompatProvider(e.provider, e.config)


class TestCrmCompat(unittest.TestCase):
    def test_signatures_match_the_sr179_interface(self):
        for name, params in REFERENCE.items():
            got = [p for p in inspect.signature(getattr(CrmCompatProvider, name)).parameters if p != "self"]
            self.assertEqual(got, params, name)
        self.assertEqual(CrmCompatProvider.name, "salesforce")

    def test_list_contacts_maps_to_canonical_names(self):
        e, p = cmake([ok(recs(rec("Contact", CON, FirstName="A", LastName="B", Title="CTO", Account={"Name": "Acme"}, LastModifiedDate=STAMP), nxt="01gAAAAAAAAAAAAAAA-2000"))])
        r, nxt = p.list("contact", ["firstname", "lastname", "jobtitle", "company", "lifecyclestage", "email"], 10, None)
        self.assertEqual(nxt, "01gAAAAAAAAAAAAAAA-2000")
        self.assertEqual(r, [{"id": CON, "properties": {"firstname": "A", "lastname": "B", "jobtitle": "CTO", "company": "Acme"},
                              "created": None, "updated": STAMP}])
        q = e.tr.calls[0]["query"]["q"]
        self.assertEqual(q, "SELECT Id, FirstName, LastName, Title, Account.Name, LastModifiedDate FROM Contact ORDER BY LastModifiedDate DESC LIMIT 10")
        self.assertNotIn("Email", q)

    def test_pii_fields_stay_blocked_without_opt_in(self):
        e, p = cmake([ok(recs(rec("Account", ACC, Name="A", Website="https://x.example", BillingCity="Paris")))])
        r, _ = p.list("company", ["name", "domain", "city"], 5, None)
        q = e.tr.calls[0]["query"]["q"]
        self.assertNotIn("Website", q)
        self.assertEqual(r[0]["properties"], {"name": "A", "city": "Paris"})

    def test_deals_and_get(self):
        e, p = cmake([ok(recs(rec("Opportunity", OPP, Name="Big", StageName="Prospecting", Amount=5.5, CloseDate="2026-06-30", LastModifiedDate=STAMP)))])
        r = p.get("deal", OPP, ["dealname", "dealstage", "amount", "closedate", "pipeline"])
        self.assertEqual(r["properties"], {"dealname": "Big", "dealstage": "Prospecting", "amount": 5.5, "closedate": "2026-06-30"})
        self.assertIn("WHERE Id = '%s'" % OPP, e.tr.calls[0]["query"]["q"])
        e, p = cmake([ok(recs())])
        with self.assertRaises(NotFound):
            p.get("deal", OPP, ["dealname"])
        with self.assertRaises(ValueError):
            p.get("deal", ACC, ["dealname"])

    def test_search_uses_name_scope_and_bound_text(self):
        e, p = cmake([ok({"searchRecords": [rec("Account", ACC, Name="Acme")]})])
        r, nxt = p.search("company", "a'cme", ["name", "domain"], 5, None)
        s = e.tr.calls[0]["query"]["q"]
        self.assertEqual(s, "FIND {a\\'cme} IN NAME FIELDS RETURNING Account(Id,Name) LIMIT 5")
        self.assertEqual((r[0]["properties"], nxt), ({"name": "Acme"}, None))
        with self.assertRaises(Unsupported):
            p.search("note", "x", ["body"], 5, None)

    def test_related(self):
        e, p = cmake([ok(recs(rec("Contact", CON, LastName="B", LastModifiedDate=STAMP))), ok(recs(rec("Task", "00T000000000001AAA", Description="called", LastModifiedDate=STAMP)))])
        r, _ = p.related("company", ACC, "contact", ["lastname"], 5, None)
        self.assertIn("WHERE AccountId = '%s'" % ACC, e.tr.calls[0]["query"]["q"])
        self.assertEqual(r[0]["properties"], {"lastname": "B"})
        r, _ = p.related("contact", CON, "note", ["body"], 5, None)
        self.assertIn("FROM Task WHERE WhoId = '%s'" % CON, e.tr.calls[1]["query"]["q"])
        self.assertEqual(r[0]["properties"], {"body": "called"})
        for args in (("deal", OPP, "contact"), ("contact", CON, "company"), ("company", "bad", "contact")):
            with self.assertRaises((Unsupported, ValueError)):
                p.related(args[0], args[1], args[2], ["lastname"], 5, None)

    def test_pipelines(self):
        e, p = cmake([ok(recs({"ApiName": "Prospecting", "MasterLabel": "Prospecting", "SortOrder": 1}, {"ApiName": "Closed Won", "MasterLabel": "Closed Won", "SortOrder": 9}))])
        out = p.pipelines()
        self.assertEqual(out[0]["stages"][1], {"id": "Closed Won", "label": "Closed Won", "order": 9})

    def test_object_not_enabled(self):
        e, p = cmake([], allowed_objects=["Account"])
        with self.assertRaises(Unsupported):
            p.list("contact", ["firstname"], 5, None)

    def test_writes_only_when_enabled_and_allow_listed(self):
        e, p = cmake([])
        self.assertFalse(p.supports_writes)
        with self.assertRaises(Unsupported):
            p.apply("add_note", {"object_type": "contact", "object_id": CON, "body": "x"})
        e, p = cmake([ok({"id": "00T000000000009AAA", "success": True}, 201), ok(None, 204)], writes_enabled=True, write_allowed_ids=IDS)
        self.assertTrue(p.supports_writes)
        r = p.apply("add_note", {"object_type": "contact", "object_id": CON, "body": "called him"})
        self.assertEqual(r, {"id": "00T000000000009AAA"})
        self.assertEqual(e.tr.calls[0]["body"], {"Subject": "Note", "Description": "called him", "Status": "Completed", "WhoId": CON})
        p.apply("update_deal_stage", {"object_type": "deal", "object_id": OPP, "stage": "Closed Won"})
        c = e.tr.calls[1]
        self.assertEqual((c["method"], c["path"], c["body"]), ("PATCH", V + "/sobjects/Opportunity/" + OPP, {"StageName": "Closed Won"}))
        self.assertNotIn("If-Unmodified-Since", c["headers"])

    def test_write_guards(self):
        e, p = cmake([], writes_enabled=True, write_allowed_ids=IDS, write_allowed_stages=["Negotiation"])
        for kind, pl in (("add_note", {"object_type": "contact", "object_id": "003000000000009AAA", "body": "x"}),
                         ("add_note", {"object_type": "contact", "object_id": CON, "body": ""}),
                         ("add_note", {"object_type": "contact", "object_id": CON, "body": "x" * 6000}),
                         ("add_note", {"object_type": "bogus", "object_id": CON, "body": "x"}),
                         ("add_note", {"object_type": "contact", "object_id": ACC, "body": "x"}),
                         ("update_deal_stage", {"object_type": "deal", "object_id": OPP, "stage": "Closed Won"}),
                         ("update_deal_stage", {"object_type": "company", "object_id": ACC, "stage": "Negotiation"}),
                         ("update_deal_stage", {"object_type": "deal", "object_id": OPP, "stage": ""}),
                         ("update_deal_stage", {"object_type": "deal", "object_id": OPP, "stage": 5}),
                         ("delete_deal", {"object_type": "deal", "object_id": OPP})):
            with self.assertRaises((TargetNotAllowed, ValueError, Unsupported), msg="%s %s" % (kind, pl)):
                p.apply(kind, pl)
        self.assertEqual(e.tr.calls, [])


if __name__ == "__main__":
    unittest.main()
