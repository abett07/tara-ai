import json
import threading
import unittest

from tara_salesforce import (ApprovalRequired, BadRequest, Conflict, DraftNotFound, DraftStateError, ServerError,
                             TargetNotAllowed, TransportError, WritesDisabled, ApprovalGate)
from tests.helpers import (ACC, ACC2, CON, IDS, LEAD, OPP, OPP2, STAMP, V, approve, err, make, ok, rec, recs)

STAMP2 = "2026-02-02T11:00:00.000+0000"
SO = V + "/sobjects/"


def opp_row(**kw):
    d = dict(Name="Big deal", StageName="Prospecting", Amount=5000, LastModifiedDate=STAMP, NextStep="call", CloseDate="2026-06-30")
    d.update(kw)
    return rec("Opportunity", OPP, **d)


def sticky(e, row=None):
    """After drafting: answer every further GET with the current row and every write with 204."""
    e.tr.script = []
    e.tr.fallback = lambda c: ok(recs(row or opp_row())) if c["method"] == "GET" else ok(None, 204)


def wmake(script=(), **cfg):
    cfg.setdefault("writes_enabled", True)
    cfg.setdefault("write_allowed_ids", IDS)
    return make(script, **cfg)


class TestUpdateDrafts(unittest.TestCase):
    def test_draft_reads_once_and_sends_nothing_else(self):
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger deal", "Amount": 7500})
        self.assertEqual([c["method"] for c in e.tr.calls], ["GET"])
        self.assertTrue(d["draft_id"].startswith("drf_"))
        self.assertIn("nothing was sent", d["note"])
        self.assertEqual(len(d["payload_sha256"]), 64)
        p = d["payload"]
        self.assertEqual((p["op"], p["object_type"], p["object_id"]), ("update", "Opportunity", OPP))
        self.assertEqual(p["fields"], {"Amount": 7500, "Name": "Bigger deal"})
        self.assertEqual(p["baseline"], {"LastModifiedDate": STAMP})

    def test_field_level_diff(self):
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Big deal", "Amount": 7500.5, "NextStep": "demo"})
        rows = {r["field"]: r for r in d["diff"]}
        self.assertEqual(rows["Name"], {"field": "Name", "before": "Big deal", "after": "Big deal", "changed": False})
        self.assertEqual((rows["Amount"]["before"], rows["Amount"]["after"], rows["Amount"]["changed"]), (5000, 7500.5, True))
        self.assertEqual((rows["NextStep"]["before"], rows["NextStep"]["after"]), ("call", "demo"))
        self.assertEqual(d["diff"], d["payload"]["diff"])

    def test_numeric_equality_not_a_change(self):
        e = wmake([ok(recs(opp_row(Amount=5000.0)))])
        d = e.tools.draft_update("Opportunity", OPP, {"Amount": 5000, "Name": "New name"})
        self.assertFalse({r["field"]: r for r in d["diff"]}["Amount"]["changed"])

    def test_no_change_refused(self):
        e = wmake([ok(recs(opp_row()))])
        with self.assertRaises(ValueError):
            e.tools.draft_update("Opportunity", OPP, {"Name": "Big deal"})

    def test_before_values_are_untrusted_cleaned(self):
        e = wmake([ok(recs(opp_row(NextStep="mail bob@example.com \u200b now")))])
        d = e.tools.draft_update("Opportunity", OPP, {"NextStep": "new"})
        self.assertEqual(d["diff"][0]["before"], "mail [EMAIL]  now")

    def test_after_values_shown_as_typed(self):
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_update("Opportunity", OPP, {"NextStep": "ask bob@example.com"})
        self.assertEqual(d["diff"][0]["after"], "ask bob@example.com")
        self.assertEqual(d["payload"]["fields"]["NextStep"], "ask bob@example.com")

    def test_target_must_be_allow_listed(self):
        e = wmake([])
        for args in (("Opportunity", OPP2, {"Name": "x"}), ("Account", OPP, {"Name": "x"}), ("Contact", ACC, {"LastName": "x"}),
                     ("Task", "00T000000000001AAA", {"Subject": "x"}), ("Opportunity", "bad", {"Name": "x"})):
            with self.assertRaises((TargetNotAllowed, ValueError)):
                e.tools.draft_update(*args)
        self.assertEqual(e.tr.calls, [])

    def test_allow_list_needed_even_with_writes_off(self):
        e = make([])
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        e = make([ok(recs(opp_row()))], write_allowed_ids=IDS)
        e.tools.draft_update("Opportunity", OPP, {"Name": "x"})

    def test_only_listed_fields_are_writable(self):
        e = wmake([])
        for f in ("Id", "OwnerId", "IsDeleted", "Email", "Phone", "AccountId", "Probability", "CreatedDate", "LastModifiedDate", "Name; --"):
            with self.assertRaises(TargetNotAllowed, msg=f):
                e.tools.draft_update("Opportunity", OPP, {f: "x"})
        self.assertEqual(e.tr.calls, [])

    def test_value_validation(self):
        e = wmake([], max_draft_text_chars=100)
        bad = [{"Amount": "5"}, {"Amount": True}, {"Amount": float("inf")}, {"Amount": float("nan")}, {"CloseDate": "tomorrow"},
               {"CloseDate": "2026-02-30"}, {"CloseDate": "20260630"}, {"Name": ""}, {"Name": " \u200b "}, {"Name": 5}, {"Name": None},
               {"Name": "x" * 256}, {"Description": "x" * 101}, {"StageName": "bad;stage"}, {"StageName": "x" * 81}, {}, "Name", None]
        for f in bad:
            with self.assertRaises((ValueError, TargetNotAllowed), msg=repr(f)[:40]):
                e.tools.draft_update("Opportunity", OPP, f)
        self.assertEqual(e.tr.calls, [])

    def test_field_must_be_readable_so_a_diff_exists(self):
        e = wmake([], write_fields={"Opportunity": ["Secret__c"]})
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_update("Opportunity", OPP, {"Secret__c": "x"})
        e = wmake([ok(recs(opp_row(Secret__c="old")))], write_fields={"Opportunity": ["Secret__c"]}, fields={"Opportunity": ["Secret__c"]})
        e.tools.draft_update("Opportunity", OPP, {"Secret__c": "new"})

    def test_pii_write_needs_explicit_opt_in(self):
        e = wmake([], )
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_update("Contact", CON, {"Email": "a@example.com"})
        e = wmake([ok(recs(rec("Contact", CON, Email="old@example.com", LastModifiedDate=STAMP)))],
                  pii_fields=["Email"], write_fields={"Contact": ["Email"]})
        d = e.tools.draft_update("Contact", CON, {"Email": "new@example.com"})
        self.assertEqual(d["diff"][0]["before"], "old@example.com")

    def test_missing_modstamp_refused(self):
        e = wmake([ok(recs(rec("Opportunity", OPP, Name="a")))])
        with self.assertRaises(BadRequest):
            e.tools.draft_update("Opportunity", OPP, {"Name": "b"})

    def test_task_not_editable(self):
        e = wmake([], write_allowed_ids={"Task": ["00T000000000001AAA"]})
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_update("Task", "00T000000000001AAA", {"Subject": "x"})


class TestStageDrafts(unittest.TestCase):
    def test_stage_draft(self):
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_stage(OPP, "Closed Won")
        self.assertEqual(d["kind"], "change_stage")
        self.assertEqual(d["payload"]["fields"], {"StageName": "Closed Won"})
        self.assertEqual((d["diff"][0]["before"], d["diff"][0]["after"]), ("Prospecting", "Closed Won"))

    def test_stage_rules(self):
        e = wmake([], write_allowed_stages=["Negotiation"])
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_stage(OPP, "Closed Won")
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_stage(OPP2, "Negotiation")
        for bad in ("", "a;b", None, 5, "x" * 90):
            with self.assertRaises((ValueError, TargetNotAllowed)):
                wmake([]).tools.draft_stage(OPP, bad)
        e = wmake([ok(recs(opp_row()))])
        with self.assertRaises(ValueError):
            e.tools.draft_stage(OPP, "Prospecting")


class TestCreateAndTaskDrafts(unittest.TestCase):
    def test_create_off_by_default(self):
        e = wmake([])
        with self.assertRaises(TargetNotAllowed):
            e.tools.draft_create("Account", {"Name": "Acme"})

    def test_create_draft(self):
        e = wmake([], create_allowed_objects=["Account", "Lead"])
        d = e.tools.draft_create("Account", {"Name": "Acme", "Industry": "Tech"})
        self.assertEqual(e.tr.calls, [])
        self.assertEqual(d["kind"], "create_record")
        self.assertEqual(d["payload"]["fields"], {"Industry": "Tech", "Name": "Acme"})
        self.assertTrue(all(r["before"] is None and r["changed"] for r in d["diff"]))
        self.assertIn("not idempotent", d["note"])

    def test_create_rules(self):
        e = wmake([], create_allowed_objects=["Account", "Lead"])
        for args in (("Account", {"Industry": "x"}), ("Lead", {"LastName": "x"}), ("Contact", {"LastName": "x"}),
                     ("Task", {"Subject": "x"}), ("Account", {"Name": "x", "OwnerId": "y"}), ("Account", {})):
            with self.assertRaises((ValueError, TargetNotAllowed)):
                e.tools.draft_create(*args)
        e.tools.draft_create("Lead", {"LastName": "Smith", "Company": "Acme"})
        e2 = wmake([], create_allowed_objects=["Opportunity"])
        with self.assertRaises(ValueError):
            e2.tools.draft_create("Opportunity", {"Name": "x", "StageName": "Prospecting"})
        e2.tools.draft_create("Opportunity", {"Name": "x", "StageName": "Prospecting", "CloseDate": "2026-12-31"})

    def test_log_task_draft(self):
        e = wmake([])
        d = e.tools.draft_log_task("Call with Acme", description="discussed renewal", what_id=OPP, who_id=CON, activity_date="2026-03-01")
        self.assertEqual(e.tr.calls, [])
        self.assertEqual(d["kind"], "log_task")
        self.assertEqual(d["payload"]["object_type"], "Task")
        self.assertEqual(d["payload"]["fields"], {"ActivityDate": "2026-03-01", "Description": "discussed renewal", "Priority": "Normal",
                                                 "Status": "Completed", "Subject": "Call with Acme", "WhatId": OPP, "WhoId": CON})

    def test_log_task_rules(self):
        e = wmake([])
        for kw in ({"what_id": None}, {"what_id": OPP2}, {"what_id": "bad"}, {"who_id": ACC}, {"what_id": "00T000000000001AAA"},
                   {"what_id": OPP, "activity_date": "soon"}, {"what_id": OPP, "status": ""}, {"what_id": OPP, "subject": ""}):
            args = {"subject": "x"}
            args.update(kw)
            with self.assertRaises((ValueError, TargetNotAllowed), msg=repr(kw)):
                e.tools.draft_log_task(**args)
        self.assertEqual(e.tr.calls, [])


class TestApply(unittest.TestCase):
    def update_flow(self, **cfg):
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), ok(None, 204)], **cfg)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger", "Amount": 7500})
        return e, d

    def test_happy_path_update(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        r = e.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(r, {"ok": True, "action": "apply_update_record", "id": OPP})
        c = e.tr.calls[-1]
        self.assertEqual((c["method"], c["path"]), ("PATCH", SO + "Opportunity/" + OPP))
        self.assertEqual(c["body"], {"Amount": 7500, "Name": "Bigger"})
        self.assertEqual(c["headers"]["If-Unmodified-Since"], "Sun, 01 Feb 2026 10:00:00 GMT")
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_update_record": "done"})

    def test_happy_path_stage(self):
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), ok(None, 204)])
        d = e.tools.draft_stage(OPP, "Closed Won")
        e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_change_stage"))
        self.assertEqual(e.tr.calls[-1]["body"], {"StageName": "Closed Won"})

    def test_happy_path_create_and_task(self):
        e = wmake([ok({"id": "001000000000009AAA", "success": True, "errors": []}, 201)], create_allowed_objects=["Account"])
        d = e.tools.draft_create("Account", {"Name": "Acme"})
        r = e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_create_record"))
        self.assertEqual(r["id"], "001000000000009AAA")
        self.assertEqual((e.tr.calls[0]["method"], e.tr.calls[0]["path"], e.tr.calls[0]["body"]), ("POST", SO + "Account", {"Name": "Acme"}))
        e = wmake([ok({"id": "00T000000000009AAA", "success": True}, 201)])
        d = e.tools.draft_log_task("Call", what_id=OPP)
        r = e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_log_task"))
        self.assertEqual((r["id"], e.tr.calls[0]["path"]), ("00T000000000009AAA", SO + "Task"))

    def test_create_without_success_flag_is_uncertain(self):
        e = wmake([ok({"id": None, "success": False})], create_allowed_objects=["Account"])
        d = e.tools.draft_create("Account", {"Name": "Acme"})
        with self.assertRaises(BadRequest):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_create_record"))
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_create_record": "unknown"})

    def test_writes_disabled_blocks_before_any_call(self):
        e = make([ok(recs(opp_row()))], write_allowed_ids=IDS)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        with self.assertRaises(WritesDisabled):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
        self.assertEqual(len(e.tr.calls), 1)

    def test_approval_required_and_not_given(self):
        e, d = self.update_flow()
        sticky(e)
        for tok in (None, "", "nope", 5, True, "appr_forged"):
            with self.assertRaises(ApprovalRequired):
                e.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual([c["method"] for c in e.tr.calls].count("PATCH"), 0)

    def test_only_literal_true_approves(self):
        for v in (1, "yes", "True", [True], object()):
            e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), ok(None, 204)], approver=lambda *a, v=v: v)
            d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
            with self.assertRaises(ApprovalRequired):
                e.tools.apply_draft(d["draft_id"], "anything")
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), ok(None, 204)], approver=lambda *a: True)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        e.tools.apply_draft(d["draft_id"], None)

    def test_no_approver_or_failing_approver(self):
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row()))], approver=None)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        with self.assertRaises(ApprovalRequired):
            e.tools.apply_draft(d["draft_id"], "x")

        def boom(*a):
            raise RuntimeError("secret detail")
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row()))], approver=boom)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        with self.assertRaises(ApprovalRequired) as cm:
            e.tools.apply_draft(d["draft_id"], "x")
        self.assertNotIn("secret detail", str(cm.exception))

    def test_token_is_bound_to_draft_content_and_action(self):
        e, d = self.update_flow()
        e2 = wmake([ok(recs(opp_row())), ok(recs(opp_row())), ok(recs(opp_row())), ok(None, 204)])
        d2 = e2.tools.draft_update("Opportunity", OPP, {"Name": "Different"})
        sticky(e)
        for tok in (e.gate.grant(d["draft_id"], "0" * 64, "apply_update_record"), e.gate.grant(d["draft_id"], d["payload_sha256"], "apply_delete_record"),
                    e.gate.grant("drf_000000000000", d["payload_sha256"], "apply_update_record")):
            with self.assertRaises(ApprovalRequired):
                e.tools.apply_draft(d["draft_id"], tok)
        tok = e.gate.grant(d["draft_id"], d["payload_sha256"], "apply_update_record")      # mismatches did not consume it
        e.tools.apply_draft(d["draft_id"], tok)
        self.assertNotEqual(d["payload_sha256"], d2["payload_sha256"])

    def test_token_expires_after_600_seconds(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        e.clock.t += 601
        with self.assertRaises(ApprovalRequired):
            e.tools.apply_draft(d["draft_id"], tok)
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        e.clock.t += 599
        e.tools.apply_draft(d["draft_id"], tok)

    def test_token_single_use_and_action_done_once(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        e.tools.apply_draft(d["draft_id"], tok)
        n = len(e.tr.calls)
        with self.assertRaises(DraftStateError):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
        self.assertEqual(len(e.tr.calls), n)
        self.assertEqual([c["method"] for c in e.tr.calls].count("PATCH"), 1)

    def test_tampering_with_stored_draft_is_detected(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        d["payload"]["fields"]["Name"] = "evil"                      # the returned preview is a copy
        self.assertEqual(e.tools.show_draft(d["draft_id"])["payload"]["fields"]["Name"], "Bigger")
        stored = e.tools.drafts.get(d["draft_id"])
        stored.payload["fields"]["Name"] = "evil"                    # in-process tamper of the stored draft
        with self.assertRaises(DraftStateError):
            e.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual([c["method"] for c in e.tr.calls].count("PATCH"), 0)

    def test_concurrent_applies_with_one_token_send_once(self):
        e, d = self.update_flow()
        n = {"patch": 0}
        lock = threading.Lock()

        def tr(method, url, headers, body, timeout, max_bytes):
            if method == "PATCH":
                with lock:
                    n["patch"] += 1
                return 204, {}, b""
            return 200, {}, json.dumps(recs(opp_row())).encode()
        e.http._transport = tr
        tok = approve(e, d, "apply_update_record")
        res = []

        def go():
            try:
                res.append(e.tools.apply_draft(d["draft_id"], tok))
            except Exception as ex:
                res.append(ex)
        ts = [threading.Thread(target=go) for _ in range(6)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(n["patch"], 1)
        self.assertEqual(sum(1 for r in res if isinstance(r, dict)), 1)

    def test_conflict_when_record_changed_and_approval_not_consumed(self):
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row(LastModifiedDate=STAMP2)))])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger"})
        tok = approve(e, d, "apply_update_record")
        with self.assertRaises(Conflict):
            e.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual([c["method"] for c in e.tr.calls].count("PATCH"), 0)
        self.assertIn(tok, e.gate._grants)
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {})

    def test_server_side_precondition_failure(self):
        e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), err(412, "ENTITY_IS_LOCKED")])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger"})
        with self.assertRaises(Conflict):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_update_record": "failed"})

    def test_uncertain_outcomes_are_never_retried(self):
        for fail in (err(500), err(503), TransportError("net")):
            e = wmake([ok(recs(opp_row())), ok(recs(opp_row())), fail])
            d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger"})
            with self.assertRaises((ServerError, TransportError)):
                e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
            self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_update_record": "unknown"})
            n = len(e.tr.calls)
            with self.assertRaises(DraftStateError) as cm:
                e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
            self.assertIn("unknown", str(cm.exception))
            self.assertEqual(len(e.tr.calls), n)           # not even a re-read is spent

    def test_definite_failure_allows_retry_only_with_new_approval(self):
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "Bigger"})
        patches = []

        def fb(c):
            if c["method"] == "GET":
                return ok(recs(opp_row()))
            patches.append(c)
            return err(400, "FIELD_CUSTOM_VALIDATION_EXCEPTION") if len(patches) == 1 else ok(None, 204)
        e.tr.fallback = fb
        tok = approve(e, d, "apply_update_record")
        with self.assertRaises(BadRequest):
            e.tools.apply_draft(d["draft_id"], tok)
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_update_record": "failed"})
        with self.assertRaises(ApprovalRequired):
            e.tools.apply_draft(d["draft_id"], tok)              # old token is spent
        self.assertEqual(len(patches), 1)
        e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_update_record"))
        self.assertEqual(len(patches), 2)
        self.assertEqual(e.tools.show_draft(d["draft_id"])["state"], {"apply_update_record": "done"})

    def test_allow_lists_rechecked_at_apply_time(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        e.config.write_allowed_ids = {}
        with self.assertRaises(TargetNotAllowed):
            e.tools.apply_draft(d["draft_id"], tok)
        self.assertIn(tok, e.gate._grants)
        e = wmake([ok(recs(opp_row()))], write_allowed_stages=["Closed Won"])
        d = e.tools.draft_stage(OPP, "Closed Won")
        e.config.write_allowed_stages = frozenset(["Negotiation"])
        with self.assertRaises(TargetNotAllowed):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_change_stage"))
        e = wmake([], create_allowed_objects=["Account"])
        d = e.tools.draft_create("Account", {"Name": "A"})
        e.config.create_allowed_objects = frozenset()
        with self.assertRaises(TargetNotAllowed):
            e.tools.apply_draft(d["draft_id"], approve(e, d, "apply_create_record"))

    def test_disabling_the_feature_blocks_apply(self):
        e, d = self.update_flow()
        tok = approve(e, d, "apply_update_record")
        e.config.enabled = False
        with self.assertRaises(Exception):
            e.tools.apply_draft(d["draft_id"], tok)


class TestDraftStore(unittest.TestCase):
    def test_unknown_expired_discarded(self):
        e = wmake([ok(recs(opp_row()))], draft_ttl_seconds=100)
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        for bad in ("drf_000000000000", "nope", None, 5, "drf_" + "0" * 40):
            with self.assertRaises(DraftNotFound):
                e.tools.show_draft(bad)
        e.clock.t += 101
        with self.assertRaises(DraftStateError):
            e.tools.show_draft(d["draft_id"])
        e = wmake([ok(recs(opp_row()))])
        d = e.tools.draft_update("Opportunity", OPP, {"Name": "x"})
        self.assertEqual(e.tools.discard_draft(d["draft_id"]), {"discarded": True})
        self.assertEqual(e.tools.discard_draft(d["draft_id"]), {"discarded": False})
        with self.assertRaises(DraftNotFound):
            e.tools.apply_draft(d["draft_id"], "x")

    def test_draft_limit(self):
        e = wmake([], create_allowed_objects=["Account"])
        e.tools.drafts.max_drafts = 3
        for i in range(3):
            e.tools.draft_create("Account", {"Name": "A%d" % i})
        with self.assertRaises(DraftStateError):
            e.tools.draft_create("Account", {"Name": "A4"})

    def test_reference_gate_unknown_and_non_string_tokens(self):
        g = ApprovalGate()
        self.assertFalse(g("drf_000000000000", None, {}))
        self.assertFalse(g("drf_000000000000", 5, {}))
        self.assertFalse(g("drf_000000000000", "appr_x", None))


if __name__ == "__main__":
    unittest.main()
