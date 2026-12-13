import unittest

from tara_tasks import BadRequest, DisallowedRequest, NotFound, TasksConfig, TasksError
from tara_tasks import linear
from tests.helpers import (ISSUE, LINEAR_KEY, S_DONE, S_DOING, S_TODO, STATES, TEAM, USER, FakeTransport, Sleeper,
                           gql_ok, l_issue, linear_router, ok, op_name)


def prov(routes=None, script=(), **cfgkw):
    c = TasksConfig(enabled=True, token_providers={"linear": lambda: LINEAR_KEY}, base_delay=0, max_retries=1, **cfgkw)
    tr = FakeTransport(script, linear_router(routes) if routes is not None else None)
    return linear.LinearProvider(c, linear.make_http(c, transport=tr, sleep=Sleeper())), tr


def conn(nodes, nxt=None):
    return {"nodes": nodes, "pageInfo": {"hasNextPage": bool(nxt), "endCursor": nxt}}


class TestDocs(unittest.TestCase):
    def test_read_documents_are_queries_and_writes_are_mutations(self):
        for name, (is_write, text) in linear.DOCS.items():
            self.assertEqual(text.split()[0], "mutation" if is_write else "query", name)
            self.assertEqual(text.count("mutation") > 0, is_write, name)
            self.assertTrue(text.isascii())
        self.assertEqual({n for n, (w, _) in linear.DOCS.items() if w}, {"issue_create", "issue_update", "comment_create"})

    def test_gql_refuses_kind_mismatch(self):
        p, tr = prov({})
        with self.assertRaises(DisallowedRequest):
            p._gql("issue_create", {}, write=False)
        with self.assertRaises(DisallowedRequest):
            p._gql("viewer", {}, write=True)
        self.assertEqual(tr.calls, [])


class TestLinearReads(unittest.TestCase):
    def test_normalization(self):
        p, _ = prov({})
        t = p.norm_task(l_issue(state=("In Progress", "started")))
        self.assertEqual((t["provider"], t["ref"], t["status"], t["status_name"]), ("linear", "ENG-1", "in_progress", "In Progress"))
        self.assertEqual(t["labels"], ["bug"])
        self.assertEqual(t["scope"], [TEAM, "eng"])
        self.assertEqual(p.norm_task(l_issue(state=("Done", "completed")))["status"], "done")
        self.assertEqual(p.norm_task(l_issue(state=("Cancelled", "canceled")))["status"], "canceled")
        self.assertEqual(p.norm_task({"id": "x", "title": "t"})["status"], "unknown")

    def test_my_tasks_paging_and_open_filter(self):
        p, tr = prov({"MyIssues": gql_ok({"viewer": {"assignedIssues": conn([l_issue()], "CUR")}})})
        tasks, nxt = p.my_tasks(limit=500)
        v = tr.calls[0]["body"]["variables"]
        self.assertEqual((len(tasks), nxt, v["first"]), (1, "CUR", 100))
        self.assertEqual(v["filter"], linear.OPEN_FILTER)
        p, tr = prov({"MyIssues": gql_ok({"viewer": {"assignedIssues": conn([])}})})
        self.assertEqual(p.my_tasks(5, "CUR"), ([], None))
        self.assertEqual(tr.calls[0]["body"]["variables"]["after"], "CUR")

    def test_project_issues_and_bad_ids(self):
        p, tr = prov({"ProjectIssues": gql_ok({"project": {"issues": conn([l_issue()])}})})
        self.assertEqual(len(p.project_tasks("my-project-abc123")[0]), 1)
        self.assertEqual(tr.calls[0]["body"]["variables"]["id"], "my-project-abc123")
        for bad in ("a b", "x" * 200, "", None, "a;b"):
            with self.assertRaises(ValueError):
                p.project_tasks(bad)
        p, _ = prov({"ProjectIssues": gql_ok({"project": None})})
        with self.assertRaises(NotFound):
            p.project_tasks("abc")

    def test_search_filter_is_data_not_string_built(self):
        p, tr = prov({"SearchIssues": gql_ok({"issues": conn([l_issue()])})})
        evil = 'x") { id } mutation { issueDelete'
        p.search(evil)
        b = tr.calls[0]["body"]
        self.assertNotIn("issueDelete", b["query"])
        self.assertEqual(b["variables"]["filter"]["title"], {"containsIgnoreCase": evil})
        self.assertTrue(b["query"].startswith("query "))

    def test_get_task_and_ids(self):
        p, tr = prov({"Issue": gql_ok({"issue": l_issue()})})
        self.assertEqual(p.get_task(" ENG-1 ")["ref"], "ENG-1")
        self.assertEqual(tr.calls[0]["body"]["variables"], {"id": "ENG-1"})
        for bad in ("eng 1", "ENG-", "1; drop", "", None, 5):
            with self.assertRaises(ValueError):
                p.get_task(bad)
        p, _ = prov({"Issue": gql_ok({"issue": None})})
        with self.assertRaises(NotFound):
            p.get_task(ISSUE)

    def test_comments_projects_states(self):
        p, _ = prov({"Comments": gql_ok({"issue": {"comments": conn([{"id": "c1", "body": "hi", "createdAt": "t", "user": {"name": "A"}}], "N")}}),
                     "Projects": gql_ok({"projects": conn([{"id": "p1", "name": "P", "url": "https://linear.app/p"}])}),
                     "States": gql_ok({"team": {"states": {"nodes": STATES}}})})
        out, nxt = p.comments(ISSUE)
        self.assertEqual(([c["body"] for c in out], nxt), (["hi"], "N"))
        self.assertEqual(p.projects()[0][0]["name"], "P")
        self.assertEqual(len(p.states(TEAM)), 3)

    def test_graphql_errors_are_typed_and_redacted(self):
        for code, name in (("AUTHENTICATION_ERROR", "auth_required"), ("FORBIDDEN", "access_denied"),
                           ("INVALID_INPUT", "bad_request"), ("SOMETHING", "tasks_error")):
            body = {"errors": [{"message": "oops " + LINEAR_KEY, "extensions": {"code": code}}], "data": None}
            p, _ = prov({"Viewer": ok(body)})
            with self.assertRaises(TasksError) as cm:
                p.viewer()
            self.assertEqual(cm.exception.code, name)
            self.assertNotIn(LINEAR_KEY, str(cm.exception))


class TestLinearBuilders(unittest.TestCase):
    def setUp(self):
        self.p, self.tr = prov({"States": gql_ok({"team": {"states": {"nodes": STATES}}}),
                                "Viewer": gql_ok({"viewer": {"id": USER, "name": "A"}})})
        self.task = self.p.norm_task(l_issue())

    def test_create(self):
        b = self.p.build_create(TEAM.upper(), "T", "d", "me", "2026-12-31", [S_TODO], ISSUE)
        inp = b["request"]["variables"]["input"]
        self.assertEqual(inp, {"teamId": TEAM, "title": "T", "description": "d", "assigneeId": USER,
                               "dueDate": "2026-12-31", "labelIds": [S_TODO], "projectId": ISSUE})
        self.assertEqual(b["scope"], [TEAM])
        with self.assertRaises(ValueError):
            self.p.build_create("ENG", "t")
        with self.assertRaises(ValueError):
            self.p.build_create(TEAM, "t", assignee="somebody")

    def test_update_resolves_state_aliases_and_names(self):
        for status, sid in (("done", S_DONE), ("in_progress", S_DOING), ("open", S_TODO), ("in progress", S_DOING),
                            ("DONE", S_DONE)):
            b = self.p.build_update(self.task, status=status)
            self.assertEqual(b["request"]["variables"]["input"]["stateId"], sid, status)
        with self.assertRaises(BadRequest) as cm:
            self.p.build_update(self.task, status="nonsense")
        self.assertIn("available", str(cm.exception))

    def test_update_assignee_due_clear_and_set(self):
        b = self.p.build_update(self.task, assignee=None, due=None)
        self.assertEqual(b["request"]["variables"]["input"], {"assigneeId": None, "dueDate": None})
        self.assertEqual(b["request"]["variables"]["id"], ISSUE)
        b = self.p.build_update(self.task, assignee="me", due="2026-12-20")
        self.assertEqual(b["request"]["variables"]["input"], {"assigneeId": USER, "dueDate": "2026-12-20"})
        with self.assertRaises(ValueError):
            self.p.build_update(self.task)

    def test_comment_close(self):
        b = self.p.build_comment(self.task, "hello")
        self.assertEqual(b["request"], {"doc": "comment_create", "variables": {"input": {"issueId": ISSUE, "body": "hello"}}})
        self.assertEqual(self.p.build_close(self.task)["request"]["variables"]["input"], {"stateId": S_DONE})

    def test_apply_success_and_not_confirmed(self):
        p, tr = prov({"IssueUpdate": gql_ok({"issueUpdate": {"success": True, "issue": {"id": ISSUE, "url": "https://linear.app/x"}}}),
                      "CommentCreate": gql_ok({"commentCreate": {"success": False}})})
        task = p.norm_task(l_issue())
        self.assertEqual(p.apply(p.build_update(task, assignee=None)), (ISSUE, "https://linear.app/x"))
        self.assertTrue(tr.calls[0]["body"]["query"].startswith("mutation "))
        with self.assertRaises(TasksError):
            p.apply(p.build_comment(task, "x"))
        with self.assertRaises(DisallowedRequest):
            p.apply({"request": {"doc": "viewer", "variables": {}}})
        with self.assertRaises(DisallowedRequest):
            p.apply({"request": {"doc": "nope", "variables": {}}})


if __name__ == "__main__":
    unittest.main()
