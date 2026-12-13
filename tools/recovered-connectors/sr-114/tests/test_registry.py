import os
import tempfile
import unittest

from tests.helpers import CONSENT, FakeSender, FakeVoice, PLAIN, VTT, make
from tara_meetings import call_tool


def mk(**kw):
    kw.setdefault("sender", FakeSender())
    kw.setdefault("writes_enabled", True)
    kw.setdefault("share_channels", ("email",))
    kw.setdefault("share_recipients", ("boss@corp.example",))
    return make(**kw)[0]


def ok(m, name, args=None):
    r = call_tool(m.registry, name, args)
    assert not r["isError"], r
    return r["result"]


class RegistryTests(unittest.TestCase):
    def test_tool_names_and_absent_tools(self):
        names = set(mk().registry)
        self.assertEqual(len(names), 15)
        for n in ("meetings_status", "meetings_ingest_text", "meetings_ingest_file", "meetings_ingest_audio",
                  "meetings_summarize", "meetings_get", "meetings_list", "meetings_search", "meetings_export",
                  "meetings_delete", "meetings_purge_expired", "meetings_share_draft", "meetings_share_show",
                  "meetings_share_discard", "meetings_share_apply"):
            self.assertIn(n, names)
        for forbidden in ("grant", "approve", "consent", "mic", "sql", "shell", "fetch", "send"):
            self.assertFalse([n for n in names if forbidden in n.replace("share_apply", "")], forbidden)

    def test_schemas_are_closed(self):
        for spec in mk().registry.values():
            self.assertFalse(spec["inputSchema"]["additionalProperties"])
            self.assertTrue(spec["description"])

    def test_unknown_tool_and_extra_args(self):
        m = mk()
        self.assertEqual(call_tool(m.registry, "nope")["error"]["type"], "unknown_tool")
        r = call_tool(m.registry, "meetings_status", {"x": 1})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_ingest_flow(self):
        m = mk()
        r = ok(m, "meetings_ingest_text", {"text": PLAIN, "consent": CONSENT, "format": "plain", "title": "Plan"})
        mid = r["content"]["id"]
        self.assertTrue(r["untrusted"])
        self.assertEqual(ok(m, "meetings_status")["meetings"], 1)
        self.assertEqual(ok(m, "meetings_list")["content"][0]["id"], mid)
        self.assertTrue(ok(m, "meetings_search", {"query": "roadmap"})["content"])
        self.assertTrue(ok(m, "meetings_get", {"meeting_id": mid, "include_transcript": True})["content"]["transcript"])
        self.assertTrue(ok(m, "meetings_summarize", {"meeting_id": mid})["content"]["notes"])

    def test_consent_error_is_structured(self):
        r = call_tool(mk().registry, "meetings_ingest_text", {"text": PLAIN, "consent": {"granted": "true", "by": "x"}})
        self.assertEqual((r["isError"], r["error"]["type"]), (True, "consent_required"))

    def test_missing_required_argument(self):
        r = call_tool(mk().registry, "meetings_ingest_text", {"consent": CONSENT})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_delete_needs_confirm(self):
        m = mk()
        mid = ok(m, "meetings_ingest_text", {"text": PLAIN, "consent": CONSENT})["content"]["id"]
        for c in (False, "true", 1):
            self.assertTrue(call_tool(m.registry, "meetings_delete", {"meeting_id": mid, "confirm": c})["isError"])
        self.assertEqual(ok(m, "meetings_delete", {"meeting_id": mid, "confirm": True}), {"deleted": True})

    def test_file_and_audio_tools(self):
        with tempfile.TemporaryDirectory() as d:
            d = os.path.realpath(d)
            with open(os.path.join(d, "a.vtt"), "w") as f:
                f.write(VTT)
            m = mk(import_dirs=(d,), export_dirs=(d,), voice=FakeVoice())
            r = ok(m, "meetings_ingest_file", {"path": os.path.join(d, "a.vtt"), "consent": CONSENT, "adapter": "teams"})
            mid = r["content"]["id"]
            self.assertEqual(ok(m, "meetings_ingest_audio", {"path": "/a.wav", "consent": CONSENT})["content"]["source"], "voice-file")
            out = ok(m, "meetings_export", {"meeting_id": mid, "path": os.path.join(d, "o.md")})
            self.assertTrue(os.path.exists(out["path"]))

    def test_share_flow_requires_ui_token(self):
        m = mk()
        mid = ok(m, "meetings_ingest_text", {"text": PLAIN, "consent": CONSENT})["content"]["id"]
        d = ok(m, "meetings_share_draft", {"meeting_id": mid, "channel": "email", "recipients": ["boss@corp.example"]})
        self.assertEqual(ok(m, "meetings_share_show", {"draft_id": d["draft_id"]})["state"], {})
        r = call_tool(m.registry, "meetings_share_apply", {"draft_id": d["draft_id"], "approval": "appr_guess"})
        self.assertEqual(r["error"]["type"], "approval_required")
        tok = m.gate.grant(d["draft_id"], d["payload_sha256"], "share")          # human UI only
        self.assertTrue(ok(m, "meetings_share_apply", {"draft_id": d["draft_id"], "approval": tok})["shared"])

    def test_share_discard_tool(self):
        m = mk()
        mid = ok(m, "meetings_ingest_text", {"text": PLAIN, "consent": CONSENT})["content"]["id"]
        d = ok(m, "meetings_share_draft", {"meeting_id": mid, "channel": "email", "recipients": ["boss@corp.example"]})
        self.assertEqual(ok(m, "meetings_share_discard", {"draft_id": d["draft_id"]}), {"discarded": True})

    def test_error_messages_redacted(self):
        m = mk()
        r = call_tool(m.registry, "meetings_get", {"meeting_id": "token=abc123secret"})
        self.assertNotIn("abc123secret", str(r))

    def test_purge_tool(self):
        self.assertEqual(ok(mk(), "meetings_purge_expired"), {"purged": 0})

    def test_disabled_error_code(self):
        from tara_meetings import MeetingsConfig, create_meetings
        m = create_meetings(MeetingsConfig())
        self.assertEqual(call_tool(m.registry, "meetings_status")["error"]["type"], "disabled")


if __name__ == "__main__":
    unittest.main()
