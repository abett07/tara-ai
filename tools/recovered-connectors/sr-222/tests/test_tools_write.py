import unittest

from tara_tasks import (ApprovalRequired, DraftStateError, TargetNotAllowed, TasksError, TransportError, WritesDisabled)
from tests.helpers import (ISSUE, S_DONE, STATES, TEAM, USER, FakeTransport, a_task, asana_ok, gql_ok, l_issue,
                           linear_router, make_tools, ok)

PROJECT = "555"


def asana_setup(writes=True, script=None, **kw):
    at = FakeTransport(script if script is not None else [ok({"data": a_task()}), ok({"data": {"gid": "1001", "permalink_url": "https://app.asana.com/0/555/1001"}})])
    kw.setdefault("write_allow_asana_projects", [PROJECT])
    return make_tools(asana=at, writes=writes, asana_workspace="1", **kw)


def linear_setup(writes=True, extra=None, **kw):
    routes = {"Issue": gql_ok({"issue": l_issue()}), "States": gql_ok({"team": {"states": {"nodes": STATES}}}),
              "Viewer": gql_ok({"viewer": {"id": USER, "name": "A"}}),
              "IssueUpdate": gql_ok({"issueUpdate": {"success": True, "issue": {"id": ISSUE, "url": "https://linear.app/x"}}}),
              "IssueCreate": gql_ok({"issueCreate": {"success": True, "issue": {"id": ISSUE, "url": "https://linear.app/x"}}}),
              "CommentCreate": gql_ok({"commentCreate": {"success": True, "comment": {"id": "c1"}}})}
    routes.update(extra or {})
    lt = FakeTransport(router=linear_router(routes))
    kw.setdefault("write_allow_linear_teams", [TEAM])
    return make_tools(linear=lt, writes=writes, **kw)


def writes_of(tr):
    return [c for c in tr.calls if c["method"] != "GET" and not (c["body"] or {}).get("query", "query").startswith("query")]


class TestDraftsAreLocal(unittest.TestCase):
    def test_create_draft_makes_no_request_and_needs_allow_list(self):
        t, at, *_ = asana_setup()
        d = t.draft_create_task("asana", PROJECT, "Ship it", notes="n", assignee="me", due="2026-12-31")
        self.assertEqual(at.calls, [])
        self.assertEqual(d["payload"]["request"]["body"]["data"]["name"], "Ship it")
        self.assertIn("Nothing is sent", d["note"])
        self.assertEqual(t.show_draft(d["draft_id"])["payload_sha256"], d["payload_sha256"])
        with self.assertRaises(TargetNotAllowed):
            t.draft_create_task("asana", "999", "x")
        self.assertTrue(t.discard_draft(d["draft_id"])["discarded"])

    def test_drafts_allowed_when_writes_disabled_but_apply_refused(self):
        t, at, *_ = asana_setup(writes=False)
        d = t.draft_create_task("asana", PROJECT, "x")
        with self.assertRaises(WritesDisabled):
            t.apply_draft(d["draft_id"], "anything")
        self.assertEqual(at.calls, [])

    def test_update_draft_reads_task_shows_before_and_checks_scope(self):
        t, at, *_ = asana_setup()
        d = t.draft_update_task("asana", "1001", status="done", due="none")
        self.assertEqual(d["payload"]["before"]["title"], "Write report")
        self.assertEqual(d["payload"]["request"]["body"]["data"], {"completed": True, "due_on": None})
        self.assertEqual([c["method"] for c in at.calls], ["GET"])
        t, *_ = asana_setup(script=[ok({"data": a_task(project="999")})])
        with self.assertRaises(TargetNotAllowed):
            t.draft_update_task("asana", "1001", status="done")

    def test_validation_errors(self):
        t, *_ = asana_setup(script=[ok({"data": a_task()})] * 6)
        for kw in ({"title": ""}, {"title": "  "}, {"title": None}, {"title": "x" * 501}, {"title": "t", "notes": "n" * 10001},
                   {"title": "t", "due": "soon"}, {"title": "t", "labels": "abc"}, {"title": "t", "labels": ["x"] * 21}):
            with self.assertRaises(ValueError, msg=str(kw)):
                t.draft_create_task("asana", PROJECT, **kw)
        with self.assertRaises(ValueError):
            t.draft_update_task("asana", "1001")
        with self.assertRaises(ValueError):
            t.draft_add_comment("asana", "1001", " ")
        with self.assertRaises(ValueError):
            t.draft_add_comment("asana", "1001", "x" * 10001)

    def test_hidden_characters_removed_from_outgoing_text(self):
        t, *_ = asana_setup()
        d = t.draft_create_task("asana", PROJECT, "a\u202eb\x00c")
        self.assertEqual(d["payload"]["request"]["body"]["data"]["name"], "abc")

    def test_close_already_closed_refused(self):
        t, *_ = asana_setup(script=[ok({"data": a_task(completed=True)})])
        with self.assertRaises(ValueError):
            t.draft_close_task("asana", "1001")


class TestApproval(unittest.TestCase):
    def draft(self, t):
        return t.draft_create_task("asana", PROJECT, "Ship it")

    def test_no_approval_wrong_values_and_truthy_values_refused(self):
        t, at, *_ = asana_setup()
        d = self.draft(t)
        for approval in (None, "", "appr_wrong", True, 1):
            with self.assertRaises(ApprovalRequired):
                t.apply_draft(d["draft_id"], approval)
        self.assertEqual(at.calls, [])

    def test_only_literal_true_counts(self):
        for ret in ("yes", 1, [1], {"ok": True}, None):
            t, at, *_ = asana_setup(approver=lambda *a, r=ret: r)
            with self.assertRaises(ApprovalRequired):
                t.apply_draft(self.draft(t)["draft_id"])
            self.assertEqual(at.calls, [])
        t, at, *_ = asana_setup(approver=lambda *a: True)
        self.assertTrue(t.apply_draft(self.draft(t)["draft_id"])["ok"])

    def test_no_approver_or_crashing_approver(self):
        t, at, *_ = asana_setup()
        t.cfg.approver = None
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(self.draft(t)["draft_id"])
        def boom(*a):
            raise RuntimeError("secret")
        t.cfg.approver = boom
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(self.draft(t)["draft_id"])
        self.assertEqual(at.calls, [])

    def test_token_single_use_bound_to_draft_hash_and_expiring(self):
        t, at, lt, sl, gate = asana_setup(script=[ok({"data": {"gid": "1"}})] * 3)
        d1, d2 = self.draft(t), self.draft(t)
        tok = gate.grant(d1["draft_id"], d1["payload_sha256"], "apply_create_task")
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d2["draft_id"], tok)           # token belongs to another draft
        self.assertTrue(t.apply_draft(d1["draft_id"], tok)["ok"])
        with self.assertRaises(DraftStateError):         # already done: cannot apply twice
            t.apply_draft(d1["draft_id"], gate.grant(d1["draft_id"]))
        tok2 = gate.grant(d2["draft_id"])
        gate._clock = lambda: 10 ** 12                   # far future: token expired
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d2["draft_id"], tok2)
        self.assertEqual(len(at.calls), 1)

    def test_payload_tamper_refused_before_approval(self):
        t, at, lt, sl, gate = asana_setup()
        d = self.draft(t)
        tok = gate.grant(d["draft_id"])
        t.drafts.get(d["draft_id"]).payload["request"]["body"]["data"]["name"] = "evil"
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(at.calls, [])

    def test_allow_list_rechecked_at_apply(self):
        t, at, lt, sl, gate = asana_setup()
        d = self.draft(t)
        tok = gate.grant(d["draft_id"])
        t.cfg.write_allow_asana_projects = frozenset()
        with self.assertRaises(TargetNotAllowed):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(at.calls, [])
        t.cfg.write_allow_asana_projects = frozenset([PROJECT])
        self.assertTrue(t.apply_draft(d["draft_id"], tok)["ok"])      # token was not consumed by the refusal


class TestApplyOutcomes(unittest.TestCase):
    def test_asana_create_end_to_end(self):
        t, at, lt, sl, gate = asana_setup(script=[ok({"data": {"gid": "2002", "permalink_url": "https://app.asana.com/0/555/2002"}})])
        d = t.draft_create_task("asana", PROJECT, "Ship it", due="2026-12-31")
        res = t.apply_draft(d["draft_id"], gate.grant(d["draft_id"], d["payload_sha256"], "apply_create_task"))
        self.assertEqual((res["ok"], res["id"], res["provider"]), (True, "2002", "asana"))
        c = at.calls[0]
        self.assertEqual((c["method"], c["path"]), ("POST", "/api/1.0/tasks"))
        self.assertEqual(c["body"]["data"]["due_on"], "2026-12-31")

    def test_asana_update_comment_close_end_to_end(self):
        ok_put = ok({"data": {"gid": "1001"}})
        t, at, lt, sl, gate = asana_setup(script=[ok({"data": a_task()})] * 3 + [ok_put, ok({"data": {"gid": "s1"}}), ok_put])
        for d in (t.draft_update_task("asana", "1001", assignee="none"), t.draft_add_comment("asana", "1001", "hi"),
                  t.draft_close_task("asana", "1001")):
            self.assertTrue(t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))["ok"])
        self.assertEqual([(c["method"], c["path"]) for c in at.calls if c["method"] != "GET"],
                         [("PUT", "/api/1.0/tasks/1001"), ("POST", "/api/1.0/tasks/1001/stories"), ("PUT", "/api/1.0/tasks/1001")])

    def test_linear_end_to_end_each_op_one_mutation(self):
        t, at, lt, sl, gate = linear_setup()
        ds = [t.draft_create_task("linear", TEAM, "New issue", assignee="me"),
              t.draft_update_task("linear", ISSUE, status="in_progress", due="2026-12-20"),
              t.draft_add_comment("linear", ISSUE, "note"), t.draft_close_task("linear", ISSUE)]
        self.assertEqual(writes_of(lt), [])                     # drafting never mutates
        for d in ds:
            self.assertTrue(t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))["ok"])
        muts = writes_of(lt)
        self.assertEqual([op for op in (c["body"]["query"].split()[1].split("(")[0] for c in muts)],
                         ["IssueCreate", "IssueUpdate", "CommentCreate", "IssueUpdate"])
        self.assertEqual(muts[3]["body"]["variables"]["input"], {"stateId": S_DONE})

    def test_linear_write_allow_list(self):
        t, *_ = linear_setup(write_allow_linear_teams=["other"])
        with self.assertRaises(TargetNotAllowed):
            t.draft_close_task("linear", ISSUE)
        with self.assertRaises(TargetNotAllowed):
            t.draft_create_task("linear", TEAM, "x")
        t, *_ = linear_setup(write_allow_linear_teams=["eng"])          # team key works for existing issues
        self.assertTrue(t.draft_close_task("linear", ISSUE)["draft_id"])

    def test_uncertain_failure_is_never_retried(self):
        t, at, lt, sl, gate = asana_setup(script=[TransportError("net")])
        d = t.draft_create_task("asana", PROJECT, "x")
        with self.assertRaises(TransportError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_create_task": "unknown"})
        with self.assertRaises(DraftStateError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(len(at.calls), 1)

    def test_definite_failure_allows_retry_only_with_new_approval(self):
        t, at, lt, sl, gate = asana_setup(script=[(400, {}, {"errors": [{"message": "bad"}]}), ok({"data": {"gid": "9"}})])
        d = t.draft_create_task("asana", PROJECT, "x")
        tok = gate.grant(d["draft_id"])
        with self.assertRaises(TasksError):
            t.apply_draft(d["draft_id"], tok)
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_create_task": "failed"})
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(d["draft_id"], tok)                   # old token was consumed
        self.assertTrue(t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))["ok"])

    def test_rate_limited_write_retries_safely_then_succeeds(self):
        t, at, lt, sl, gate = asana_setup(script=[(429, {"Retry-After": "2"}, {}), ok({"data": {"gid": "9"}})])
        d = t.draft_create_task("asana", PROJECT, "x")
        self.assertTrue(t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))["ok"])
        self.assertEqual((len(at.calls), sl.calls), (2, [2.0]))

    def test_linear_graphql_failure_reported_not_uncertain(self):
        t, at, lt, sl, gate = linear_setup(extra={"IssueUpdate": gql_ok({"issueUpdate": {"success": False}})})
        d = t.draft_update_task("linear", ISSUE, assignee="none")
        with self.assertRaises(TasksError):
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_update_task": "failed"})

    def test_errors_never_contain_token(self):
        from tests.helpers import ASANA_TOKEN
        t, at, lt, sl, gate = asana_setup(script=[(403, {}, {"errors": [{"message": "denied for " + ASANA_TOKEN}]})])
        d = t.draft_create_task("asana", PROJECT, "x")
        with self.assertRaises(TasksError) as cm:
            t.apply_draft(d["draft_id"], gate.grant(d["draft_id"]))
        self.assertNotIn(ASANA_TOKEN, str(cm.exception))


if __name__ == "__main__":
    unittest.main()
