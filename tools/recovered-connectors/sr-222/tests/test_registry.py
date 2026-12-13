import unittest

from tara_tasks import build_tool_registry, call_tool
from tests.helpers import ASANA_TOKEN, FakeTransport, a_task, asana_ok, make_tools, ok

READ = {"tasks_info", "tasks_my_tasks", "tasks_project_tasks", "tasks_search", "tasks_get", "tasks_comments",
        "tasks_projects", "tasks_due_digest"}
WRITE = {"tasks_draft_create", "tasks_draft_update", "tasks_draft_comment", "tasks_draft_close", "tasks_show_draft",
         "tasks_discard_draft", "tasks_apply_draft"}


class TestRegistry(unittest.TestCase):
    def test_tool_sets(self):
        t, *_ = make_tools()
        self.assertEqual(set(build_tool_registry(t, include_writes=False)), READ)
        self.assertEqual(set(build_tool_registry(t)), READ | WRITE)

    def test_schemas_are_strict_and_specs_complete(self):
        t, *_ = make_tools()
        for name, spec in build_tool_registry(t).items():
            self.assertEqual(spec["name"], name)
            self.assertFalse(spec["inputSchema"]["additionalProperties"], name)
            self.assertTrue(callable(spec["handler"]) and spec["description"])
            self.assertTrue(set(spec["inputSchema"]["required"]) <= set(spec["inputSchema"]["properties"]))
            self.assertTrue(spec["description"].isascii())

    def test_read_only_registry_cannot_reach_writes(self):
        t, *_ = make_tools()
        reg = build_tool_registry(t, include_writes=False)
        self.assertEqual(call_tool(reg, "tasks_apply_draft", {"draft_id": "drf_000000000000"})["error"]["type"], "unknown_tool")

    def test_call_tool_ok_and_error_mapping(self):
        at = FakeTransport([asana_ok([a_task()]), (401, {}, {"errors": [{"message": "bad " + ASANA_TOKEN}]})])
        t, *_ = make_tools(asana=at, asana_workspace="1")
        reg = build_tool_registry(t)
        r = call_tool(reg, "tasks_my_tasks", {"provider": "asana"})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])
        r = call_tool(reg, "tasks_my_tasks", {"provider": "asana"})
        self.assertEqual(r["error"]["type"], "auth_required")
        self.assertNotIn(ASANA_TOKEN, str(r))

    def test_unexpected_and_invalid_arguments(self):
        t, *_ = make_tools()
        reg = build_tool_registry(t)
        r = call_tool(reg, "tasks_my_tasks", {"provider": "asana", "token": "x"})
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "tasks_search", {"provider": "asana", "query": ""})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "tasks_my_tasks", {})["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(reg, "nope")["error"]["type"], "unknown_tool")

    def test_rate_limit_error_carries_retry_after(self):
        at = FakeTransport([(429, {"Retry-After": "900"}, {})])
        t, *_ = make_tools(asana=at, asana_workspace="1")
        r = call_tool(build_tool_registry(t), "tasks_my_tasks", {"provider": "asana"})
        self.assertEqual((r["error"]["type"], r["error"]["retry_after"]), ("rate_limited", 900.0))

    def test_full_flow_through_registry(self):
        at = FakeTransport([ok({"data": {"gid": "77", "permalink_url": "https://app.asana.com/0/555/77"}})])
        t, at, lt, sl, gate = make_tools(asana=at, writes=True, write_allow_asana_projects=["555"])
        reg = build_tool_registry(t)
        d = call_tool(reg, "tasks_draft_create", {"provider": "asana", "container": "555", "title": "Via registry"})["result"]
        self.assertEqual(at.calls, [])
        tok = gate.grant(d["draft_id"], d["payload_sha256"], "apply_create_task")
        r = call_tool(reg, "tasks_apply_draft", {"draft_id": d["draft_id"], "approval": tok})
        self.assertEqual(r["result"]["id"], "77")


if __name__ == "__main__":
    unittest.main()
