import unittest

from tara_tasks import BadRequest, DisallowedRequest, TasksConfig
from tara_tasks import asana
from tests.helpers import (FakeTransport, Sleeper, a_task, asana_ok, ok, ASANA_TOKEN)


def prov(script=(), router=None, **cfgkw):
    c = TasksConfig(enabled=True, token_providers={"asana": lambda: ASANA_TOKEN}, base_delay=0, max_retries=1, **cfgkw)
    tr = FakeTransport(script, router)
    return asana.AsanaProvider(c, asana.make_http(c, transport=tr, sleep=Sleeper())), tr


class TestAsanaReads(unittest.TestCase):
    def test_normalization(self):
        p, _ = prov()
        t = p.norm_task(a_task(completed=True))
        self.assertEqual((t["provider"], t["id"], t["status"], t["due"]), ("asana", "1001", "done", "2026-12-13"))
        self.assertEqual(t["assignee"], {"id": "11", "name": "Abett"})
        self.assertEqual(t["labels"], ["urgent"])
        self.assertEqual(t["scope"], ["555"])
        self.assertTrue(t["url"].startswith("https://app.asana.com/"))
        self.assertIsNone(p.norm_task({"gid": "1", "name": "x"})["assignee"])
        self.assertEqual(p.norm_task({"gid": "1", "name": "x", "due_at": "2026-12-20T10:00:00Z"})["due"], "2026-12-20")

    def test_my_tasks_params_workspace_and_paging(self):
        p, tr = prov([asana_ok([a_task()], next_offset="OFF1")], asana_workspace="42")
        tasks, nxt = p.my_tasks(limit=500)
        c = tr.calls[0]
        self.assertEqual(c["path"], "/api/1.0/tasks")
        self.assertEqual((c["query"]["assignee"], c["query"]["workspace"], c["query"]["completed_since"],
                          c["query"]["limit"]), ("me", "42", "now", "100"))
        self.assertEqual((len(tasks), nxt), (1, "OFF1"))
        p, tr = prov([asana_ok([])], asana_workspace="42")
        p.my_tasks(5, "OFF1")
        self.assertEqual(tr.calls[0]["query"]["offset"], "OFF1")

    def test_workspace_discovery(self):
        p, tr = prov([ok({"data": {"gid": "1", "name": "me", "workspaces": [{"gid": "77", "name": "W"}]}}), asana_ok([])])
        p.my_tasks()
        self.assertEqual(tr.calls[0]["path"], "/api/1.0/users/me")
        self.assertEqual(tr.calls[1]["query"]["workspace"], "77")
        p, _ = prov([ok({"data": {"workspaces": [{"gid": "1"}, {"gid": "2"}]}})])
        with self.assertRaises(BadRequest):
            p.my_tasks()

    def test_project_tasks_and_include_done(self):
        p, tr = prov([asana_ok([a_task()]), asana_ok([])])
        p.project_tasks("555")
        self.assertEqual(tr.calls[0]["path"], "/api/1.0/projects/555/tasks")
        self.assertEqual(tr.calls[0]["query"]["completed_since"], "now")
        p.project_tasks("555", include_done=True)
        self.assertNotIn("completed_since", tr.calls[1]["query"])
        for bad in ("../x", "5/5", "", None, True, "abc"):
            with self.assertRaises(ValueError):
                p.project_tasks(bad)

    def test_search(self):
        p, tr = prov([asana_ok([a_task()])], asana_workspace="42")
        tasks, nxt = p.search("report", 10)
        c = tr.calls[0]
        self.assertEqual(c["path"], "/api/1.0/workspaces/42/tasks/search")
        self.assertEqual((c["query"]["text"], c["query"]["completed"]), ("report", "false"))
        self.assertEqual((len(tasks), nxt), (1, None))

    def test_search_premium_error_is_access_denied(self):
        p, _ = prov([(402, {}, {"errors": [{"message": "premium"}]})], asana_workspace="42")
        with self.assertRaises(Exception) as cm:
            p.search("x")
        self.assertEqual(cm.exception.code, "access_denied")

    def test_comments_only_real_comments(self):
        data = [{"gid": "1", "resource_subtype": "comment_added", "text": "hello", "created_at": "t",
                 "created_by": {"name": "A"}},
                {"gid": "2", "resource_subtype": "assigned", "text": "assigned to you"}]
        p, tr = prov([asana_ok(data)])
        out, _ = p.comments("1001")
        self.assertEqual([c["body"] for c in out], ["hello"])
        self.assertEqual(tr.calls[0]["path"], "/api/1.0/tasks/1001/stories")

    def test_projects_and_unexpected_shape(self):
        p, _ = prov([asana_ok([{"gid": "5", "name": "Ops"}])], asana_workspace="42")
        self.assertEqual(p.projects()[0], [{"id": "5", "name": "Ops", "url": None}])
        p, _ = prov([ok({"data": {"not": "a list"}})], asana_workspace="42")
        with self.assertRaises(Exception):
            p.my_tasks()


class TestAsanaBuilders(unittest.TestCase):
    def setUp(self):
        self.p, self.tr = prov()
        self.task = self.p.norm_task(a_task())

    def test_create(self):
        b = self.p.build_create("555", "Title", "notes", "me", "2026-12-31", ["77"])
        self.assertEqual(b["request"], {"method": "POST", "path": "/tasks", "body": {"data": {
            "name": "Title", "projects": ["555"], "notes": "notes", "assignee": "me", "due_on": "2026-12-31", "tags": ["77"]}}})
        self.assertEqual(b["scope"], ["555"])
        for kw in ({"container": "x"}, {"container": "5", "due": "tomorrow"}, {"container": "5", "labels": ["a"]},
                   {"container": "5", "assignee": "bob@example.com"}):
            with self.assertRaises(ValueError):
                self.p.build_create(title="t", **kw)

    def test_update_clear_and_set(self):
        b = self.p.build_update(self.task, status="done", assignee=None, due="2026-12-30")
        self.assertEqual(b["request"]["body"]["data"], {"completed": True, "assignee": None, "due_on": "2026-12-30"})
        self.assertEqual(b["request"]["path"], "/tasks/1001")
        self.assertEqual(self.p.build_update(self.task, due=None)["request"]["body"]["data"], {"due_on": None})
        self.assertEqual(self.p.build_update(self.task, status="open")["request"]["body"]["data"], {"completed": False})

    def test_update_rejects_unsupported(self):
        with self.assertRaises(BadRequest):
            self.p.build_update(self.task, status="in_progress")
        with self.assertRaises(ValueError):
            self.p.build_update(self.task)

    def test_comment_and_close(self):
        self.assertEqual(self.p.build_comment(self.task, "hi")["request"]["body"], {"data": {"text": "hi"}})
        self.assertEqual(self.p.build_close(self.task)["request"]["body"]["data"], {"completed": True})

    def test_builders_do_no_network(self):
        self.p.build_create("555", "t")
        self.p.build_update(self.task, status="done")
        self.p.build_comment(self.task, "c")
        self.assertEqual(self.tr.calls, [])

    def test_apply_only_allow_listed_requests(self):
        p, tr = prov([ok({"data": {"gid": "9", "permalink_url": "https://app.asana.com/0/1/9"}})])
        b = p.build_create("555", "t")
        self.assertEqual(p.apply(b), ("9", "https://app.asana.com/0/1/9"))
        self.assertEqual(tr.calls[0]["method"], "POST")
        with self.assertRaises(DisallowedRequest):
            p.apply({"request": {"method": "DELETE", "path": "/tasks/1", "body": {}}})


if __name__ == "__main__":
    unittest.main()
