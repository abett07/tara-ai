import io
import unittest

from tara_imessage import build_tool_registry, call_tool
from tara_imessage.__main__ import main

from .helpers import ALICE, TOKEN, Base, approve


class RegistryTests(Base):
    def setUp(self):
        super().setUp()
        self.reg = build_tool_registry(self.s.tools)

    def test_names(self):
        self.assertEqual(sorted(self.reg), sorted(["imessage_info", "imessage_relay_health", "imessage_list_chats",
                                                    "imessage_read_chat", "imessage_search", "imessage_draft_send",
                                                    "imessage_show_draft", "imessage_discard_draft", "imessage_apply_draft"]))

    def test_read_only_registry(self):
        reg = build_tool_registry(self.s.tools, include_writes=False)
        self.assertFalse([n for n in reg if "draft" in n])
        self.assertEqual(call_tool(reg, "imessage_apply_draft", {"draft_id": "x"})["error"]["type"], "unknown_tool")

    def test_schemas_strict(self):
        for spec in self.reg.values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
            self.assertTrue(spec["description"])

    def test_call_ok_and_error_mapping(self):
        r = call_tool(self.reg, "imessage_list_chats", {"limit": 2})
        self.assertFalse(r["isError"])
        self.assertTrue(r["result"]["untrusted"])
        self.assertEqual(call_tool(self.reg, "imessage_read_chat", {"chat_id": 4})["error"]["type"], "not_found")
        self.assertEqual(call_tool(self.reg, "imessage_draft_send", {"to": "+15550000000", "text": "x"})["error"]["type"],
                         "target_not_allowed")
        self.assertEqual(call_tool(self.reg, "imessage_search", {"query": ""})["error"]["type"], "payload_error")

    def test_unexpected_arguments_rejected(self):
        r = call_tool(self.reg, "imessage_info", {"shell": "rm -rf /"})
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        r = call_tool(self.reg, "imessage_apply_draft", {"draft_id": "drf_000000000000", "force": True})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_apply_without_approval_is_refused(self):
        d = call_tool(self.reg, "imessage_draft_send", {"to": ALICE, "text": "hi"})["result"]
        r = call_tool(self.reg, "imessage_apply_draft", {"draft_id": d["draft_id"]})
        self.assertEqual(r["error"]["type"], "approval_required")
        self.assertEqual(self.s.runner.calls, [])
        r = call_tool(self.reg, "imessage_apply_draft", {"draft_id": d["draft_id"], "approval": approve(self.s, d["draft_id"])})
        self.assertTrue(r["result"]["sent"])

    def test_errors_redacted(self):
        r = call_tool(self.reg, "imessage_draft_send", {"to": "+15551239999 token=%s" % TOKEN, "text": "x"})
        self.assertNotIn(TOKEN, str(r))

    def test_unknown_tool(self):
        self.assertEqual(call_tool(self.reg, "nope")["error"]["type"], "unknown_tool")


class NoSideEffectTests(Base):
    def test_full_flow_never_spawns_a_process_or_opens_a_socket(self):
        import socket
        import subprocess
        from unittest import mock
        boom = AssertionError("side effect attempted")
        with mock.patch.object(subprocess, "run", side_effect=boom), mock.patch.object(subprocess, "Popen", side_effect=boom), \
                mock.patch.object(socket, "create_connection", side_effect=boom), \
                mock.patch.object(socket.socket, "connect", side_effect=boom):
            t = self.s.tools
            t.list_chats()
            t.read_chat(1)
            t.search("hello")
            d = t.draft_send(ALICE, "hi")
            self.assertTrue(t.apply_draft(d["draft_id"], approve(self.s, d["draft_id"]))["sent"])

    def test_relay_default_runner_is_the_real_one_but_not_called_here(self):
        from tara_imessage import OsascriptRunner, RelayService
        svc = RelayService(self.s.rcfg, self.s.db)
        self.assertIsInstance(svc.runner, OsascriptRunner)
        self.assertEqual(svc.runner.timeout, self.s.rcfg.osascript_timeout)


class MainTests(unittest.TestCase):
    def test_disabled_refuses_to_start(self):
        out = io.StringIO()
        self.assertEqual(main(environ={}, serve_fn=lambda s: self.fail("must not serve"), out=out), 2)
        self.assertIn("disabled", out.getvalue())

    def test_starts_with_fake_server_and_never_prints_token(self):
        class Srv:
            closed = False

            def serve_forever(self):
                raise KeyboardInterrupt

            def server_close(self):
                Srv.closed = True
        out = io.StringIO()
        env = {"TARA_IMESSAGE_ENABLED": "1", "TARA_IMESSAGE_RELAY_TOKEN": TOKEN, "TARA_IMESSAGE_DB": "/nonexistent/chat.db"}
        self.assertEqual(main(environ=env, serve_fn=lambda svc: Srv(), out=out), 0)
        self.assertTrue(Srv.closed)
        self.assertIn("127.0.0.1:8765", out.getvalue())
        self.assertIn("writes off", out.getvalue())
        self.assertNotIn(TOKEN, out.getvalue())
