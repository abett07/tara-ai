import unittest

from tests.helpers import FakeStt, FakeTts, Player, make, speech_audio
from tara_voice import call_tool

NAMES = {"voice_status", "voice_listen", "voice_listen_for_wake", "voice_transcribe_file", "voice_analyze_file",
         "voice_speak", "voice_mic_off", "voice_propose_action", "voice_show_action", "voice_discard_action",
         "voice_apply_action"}


def mk(**kw):
    return make(speech_audio(), tts=FakeTts(), player=Player(), **kw)[0]


class RegistryTests(unittest.TestCase):
    def test_exact_tool_set(self):
        self.assertEqual(set(mk().registry), NAMES)

    def test_no_way_to_turn_mic_on_or_grant_approval(self):
        v = mk()
        for n in ("voice_mic_on", "voice_enable_mic", "voice_approve", "voice_grant", "voice_approve_action",
                  "mic_enable", "approval_grant", "voice_confirm", ""):
            out = call_tool(v.registry, n, {})
            self.assertEqual(out["error"]["type"], "unknown_tool", n)
        text = " ".join(s["description"].lower() for s in v.registry.values())
        self.assertNotIn("turn the microphone on", text)

    def test_tools_object_has_no_enable_or_grant(self):
        v = mk()
        for attr in ("enable", "mic_on", "grant", "approve", "enable_mic"):
            self.assertFalse(hasattr(v.tools, attr), attr)

    def test_schemas_are_closed_objects(self):
        for s in mk().registry.values():
            self.assertEqual(s["inputSchema"]["type"], "object")
            self.assertFalse(s["inputSchema"]["additionalProperties"])

    def test_unexpected_arguments_rejected(self):
        out = call_tool(mk().registry, "voice_status", {"shell": "id"})
        self.assertEqual(out["error"]["type"], "invalid_arguments")
        out = call_tool(mk().registry, "voice_speak", {"text": "x", "cmd": "y"})
        self.assertEqual(out["error"]["type"], "invalid_arguments")

    def test_missing_required_argument(self):
        out = call_tool(mk().registry, "voice_speak", {})
        self.assertEqual(out["error"]["type"], "invalid_arguments")

    def test_status_shape_and_mic_state(self):
        v = mk()
        s = call_tool(v.registry, "voice_status")["result"]
        self.assertEqual((s["state"], s["mic_on"], s["audio_retained"], s["stt"], s["tts"]),
                         ("off", False, False, "fake-stt", "fake-tts"))
        v.mic.enable(30)
        s = call_tool(v.registry, "voice_status")["result"]
        self.assertEqual((s["state"], s["mic_on"], s["mic_seconds_left"]), ("idle", True, 30.0))

    def test_listen_through_registry_with_mic_off_is_an_error(self):
        out = call_tool(mk().registry, "voice_listen", {})
        self.assertEqual((out["isError"], out["error"]["type"]), (True, "mic_off"))

    def test_listen_through_registry(self):
        v = mk()
        v.mic.enable()
        out = call_tool(v.registry, "voice_listen", {"mode": "vad", "max_seconds": 10})
        self.assertFalse(out["isError"])
        self.assertTrue(out["result"]["untrusted"])

    def test_mic_off_tool(self):
        v = mk()
        v.mic.enable()
        self.assertEqual(call_tool(v.registry, "voice_mic_off")["result"], {"was_on": True})
        self.assertFalse(v.mic.is_on())

    def test_speak_through_registry(self):
        out = call_tool(mk().registry, "voice_speak", {"text": "hello"})
        self.assertTrue(out["result"]["spoken"])

    def test_error_messages_are_redacted(self):
        v = mk()
        out = call_tool(v.registry, "voice_propose_action", {"tool": "token=abcd1234secret"})
        self.assertNotIn("abcd1234secret", str(out))

    def test_disabled_voice_errors_cleanly(self):
        from tara_voice import create_voice
        v = create_voice()
        out = call_tool(v.registry, "voice_listen", {})
        self.assertIn(out["error"]["type"], ("disabled", "mic_off"))
        out = call_tool(v.registry, "voice_speak", {"text": "x"})
        self.assertEqual(out["error"]["type"], "disabled")

    def test_apply_through_registry_with_ui_token(self):
        calls = []
        v = mk(actions_enabled=True, action_tools=("calendar_create_event",),
               executor=lambda t, a: calls.append((t, a)) or "created")
        p = call_tool(v.registry, "voice_propose_action", {"tool": "calendar_create_event", "args": {"when": "9am"}})["result"]
        out = call_tool(v.registry, "voice_apply_action", {"draft_id": p["draft_id"], "approval": "appr_guess"})
        self.assertEqual(out["error"]["type"], "approval_required")
        tok = v.gate.grant(p["draft_id"], p["payload_sha256"], "apply")
        out = call_tool(v.registry, "voice_apply_action", {"draft_id": p["draft_id"], "approval": tok})
        self.assertEqual(out["result"]["state"], "done")
        self.assertEqual(calls, [("calendar_create_event", {"when": "9am"})])


class NoNetworkTests(unittest.TestCase):
    def test_package_never_imports_network_modules(self):
        import os
        import re
        root = os.path.join(os.path.dirname(__file__), "..", "tara_voice")
        bad = re.compile(r"^\s*(?:import|from)\s+(socket|http|urllib|requests|ssl|ftplib|smtplib|asyncio|xmlrpc|telnetlib)\b", re.M)
        for fn in os.listdir(root):
            if fn.endswith(".py"):
                with open(os.path.join(root, fn)) as f:
                    src = f.read()
                self.assertIsNone(bad.search(src), fn)

    def test_package_is_stdlib_only(self):
        import os
        import re
        import sys
        root = os.path.join(os.path.dirname(__file__), "..", "tara_voice")
        for fn in os.listdir(root):
            if fn.endswith(".py"):
                with open(os.path.join(root, fn)) as f:
                    src = f.read()
                for m in re.finditer(r"^\s*(?:import|from)\s+([A-Za-z_][A-Za-z0-9_]*)", src, re.M):
                    name = m.group(1)
                    self.assertTrue(name == "tara_voice" or name in sys.stdlib_module_names, (fn, name))

    def test_package_has_no_ascii_violations(self):
        import os
        root = os.path.join(os.path.dirname(__file__), "..", "tara_voice")
        for fn in os.listdir(root):
            if fn.endswith(".py"):
                with open(os.path.join(root, fn), "rb") as f:
                    f.read().decode("ascii")


if __name__ == "__main__":
    unittest.main()
