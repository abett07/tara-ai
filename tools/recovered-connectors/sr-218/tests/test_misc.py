import io
import json
import logging
import unittest
import urllib.error
import urllib.request
from unittest import mock

from tara_sheets import (ApprovalGate, DraftNotFound, DraftStateError, DraftStore, SheetsConfig, TransportError,
                         build_tool_registry, call_tool, urllib_transport)
from tara_sheets import diff as df
from tests.helpers import RTOK, SID, SID2, WTOK, Base, Clock, approve


class TestConfig(unittest.TestCase):
    def test_defaults_are_off_and_empty(self):
        c = SheetsConfig()
        self.assertIsNot(c.enabled, True)
        self.assertIsNot(c.writes_enabled, True)
        self.assertEqual(c.readable_spreadsheets, frozenset())
        self.assertEqual(c.writable_spreadsheets, frozenset())
        self.assertIsNone(c.approver)
        self.assertEqual(c.formula_guard, "escape")

    def test_writable_must_be_readable(self):
        with self.assertRaises(ValueError):
            SheetsConfig(readable_spreadsheets=[SID], writable_spreadsheets=[SID2])

    def test_validation(self):
        for kw in ({"readable_spreadsheets": ["bad id"]}, {"formula_guard": "off"}, {"max_read_cells": 0},
                   {"max_write_cells": True}, {"max_export_bytes": -1}):
            with self.assertRaises(ValueError, msg=str(kw)):
                SheetsConfig(**kw)

    def test_hard_ceilings(self):
        c = SheetsConfig(max_read_cells=10 ** 9, max_write_cells=10 ** 9, max_export_bytes=10 ** 12)
        self.assertEqual((c.max_read_cells, c.max_write_cells, c.max_export_bytes), (100000, 20000, 10 * 1024 * 1024))


class TestDraftStore(unittest.TestCase):
    def test_ids_and_hash_change_with_content(self):
        s = DraftStore()
        a, b = s.create("k", {"x": 1}), s.create("k", {"x": 2})
        self.assertNotEqual(a.id, b.id)
        self.assertNotEqual(a.sha256, b.sha256)
        self.assertEqual(s.create("k", {"x": 1}).sha256, a.sha256)

    def test_get_validates_id_shape(self):
        s = DraftStore()
        for bad in ("drf_../../x", "", None, 5, "DRF_000000000000"):
            with self.assertRaises(DraftNotFound):
                s.get(bad)

    def test_ttl(self):
        c = Clock()
        s = DraftStore(clock=c, ttl=100)
        d = s.create("k", {})
        c.advance(101)
        with self.assertRaises(DraftStateError):
            s.get(d.id)

    def test_max_drafts(self):
        s = DraftStore(max_drafts=2)
        s.create("k", {})
        s.create("k", {})
        with self.assertRaises(DraftStateError):
            s.create("k", {})

    def test_done_drafts_are_pruned_when_full(self):
        s = DraftStore(max_drafts=2)
        a = s.create("k", {})
        s.create("k", {})
        a.state["apply_x"] = "done"
        s.create("k", {})
        with self.assertRaises(DraftNotFound):
            s.get(a.id)


class TestGate(unittest.TestCase):
    def test_grant_check_consume(self):
        c = Clock()
        g = ApprovalGate(clock=c)
        t = g.grant("drf_000000000000", "h", "act")
        self.assertIs(g("drf_000000000000", t, {"payload_sha256": "h", "action": "act"}), True)
        self.assertIs(g("drf_000000000000", t, {"payload_sha256": "h", "action": "act"}), False)

    def test_mismatch_does_not_consume(self):
        g = ApprovalGate()
        t = g.grant("drf_000000000000", "h", "act")
        self.assertIs(g("drf_000000000001", t, {"payload_sha256": "h", "action": "act"}), False)
        self.assertIs(g("drf_000000000000", t, {"payload_sha256": "x", "action": "act"}), False)
        self.assertIs(g("drf_000000000000", t, {"payload_sha256": "h", "action": "other"}), False)
        self.assertIs(g("drf_000000000000", t, {"payload_sha256": "h", "action": "act"}), True)

    def test_ttl_is_600(self):
        c = Clock()
        g = ApprovalGate(clock=c)
        self.assertEqual(g.ttl, 600)
        t = g.grant("d", None, None)
        c.advance(600)
        self.assertIs(g("d", t, {}), True)
        t = g.grant("d", None, None)
        c.advance(601)
        self.assertIs(g("d", t, {}), False)

    def test_non_string_tokens(self):
        g = ApprovalGate()
        for bad in (None, 5, [], {}):
            self.assertIs(g("d", bad, {}), False)

    def test_tokens_are_random(self):
        g = ApprovalGate()
        self.assertNotEqual(g.grant("d"), g.grant("d"))


class TestDiff(unittest.TestCase):
    def test_norm(self):
        self.assertEqual([df.norm(v) for v in (None, True, 5.0, 5.5, 7, "x")], ["", "TRUE", "5", "5.5", "7", "x"])

    def test_pad(self):
        self.assertEqual(df.pad([["a"], []], 3, 2), [["a", ""], ["", ""], ["", ""]])

    def test_diff_counts_and_refs(self):
        d = df.diff_cells([["a", "b"], ["c", "d"]], [["a", "X"], ["c", "Y"]], 2, 5)
        self.assertEqual([c["cell"] for c in d["changes"]], ["C5", "C6"])
        self.assertEqual((d["changed"], d["unchanged"]), (2, 2))

    def test_numeric_equivalence(self):
        d = df.diff_cells([["5"]], [[5]], 1, 1)
        self.assertEqual(d["changed"], 0)

    def test_limit(self):
        d = df.diff_cells([[str(i) for i in range(30)]], [["x"] * 30], 1, 1, limit=5)
        self.assertEqual((d["shown"], d["changed"], d["truncated"]), (5, 30, True))

    def test_preview_rows_cleaned(self):
        self.assertEqual(df.preview_rows([["a\u202eb", None]]), [["ab", ""]])
        self.assertEqual(len(df.preview_rows([["x"]] * 50)), 20)


class TestTransport(unittest.TestCase):
    def test_http_error_returns_status(self):
        e = urllib.error.HTTPError("u", 429, "x", {"Retry-After": "2"}, io.BytesIO(b'{"error":{}}'))
        op = mock.Mock()
        op.open.side_effect = e
        with mock.patch.object(urllib.request, "build_opener", return_value=op):
            st, h, b = urllib_transport("GET", "https://sheets.googleapis.com/x", {}, None, 5, 100)
        self.assertEqual((st, h.get("Retry-After"), b), (429, "2", b'{"error":{}}'))

    def test_network_error_mapped(self):
        op = mock.Mock()
        op.open.side_effect = urllib.error.URLError("dns")
        with mock.patch.object(urllib.request, "build_opener", return_value=op):
            with self.assertRaises(TransportError) as cm:
                urllib_transport("GET", "https://sheets.googleapis.com/x", {}, None, 5, 100)
        self.assertNotIn("dns", str(cm.exception))

    def test_success_reads_max_plus_one_and_closes(self):
        resp = mock.Mock(status=200)
        resp.headers.items.return_value = [("A", "b")]
        resp.read.return_value = b"{}"
        op = mock.Mock()
        op.open.return_value = resp
        with mock.patch.object(urllib.request, "build_opener", return_value=op):
            self.assertEqual(urllib_transport("GET", "https://x", {}, None, 5, 100), (200, {"A": "b"}, b"{}"))
        resp.read.assert_called_once_with(101)
        resp.close.assert_called_once()

    def test_redirects_are_not_followed(self):
        captured = {}

        def fake_build(*handlers):
            captured["h"] = handlers
            op = mock.Mock()
            op.open.side_effect = urllib.error.URLError("stop")
            return op
        with mock.patch.object(urllib.request, "build_opener", side_effect=fake_build):
            with self.assertRaises(TransportError):
                urllib_transport("GET", "https://x", {}, None, 5, 100)
        self.assertIsNone(captured["h"][0]().redirect_request(None, None, 302, "", {}, "https://evil"))


class TestLogging(Base):
    def test_no_secrets_in_logs(self):
        stream = io.StringIO()
        h = logging.StreamHandler(stream)
        lg = logging.getLogger("tara_sheets")
        old = lg.level
        lg.addHandler(h)
        lg.setLevel(logging.DEBUG)
        try:
            t = self.make()
            t.get_values(SID, "Data!A1:B2")
            v = t.draft_update(SID, "Data!A1", [["secret-cell-value"]])
            t.apply_draft(v["draft_id"], approve(t, self.gate, v))
        finally:
            lg.removeHandler(h)
            lg.setLevel(old)
        out = stream.getvalue()
        self.assertTrue(out)
        for needle in (RTOK, WTOK, "ya29", "secret-cell-value", SID, "Bearer", "appr_"):
            self.assertNotIn(needle, out)


class TestRegistry(Base):
    def test_tool_names_and_schemas(self):
        reg = build_tool_registry(self.make())
        self.assertEqual(set(reg), {"sheets_status", "sheets_info", "sheets_get_values", "sheets_batch_get",
                                    "sheets_find_rows", "sheets_export_csv", "sheets_draft_append",
                                    "sheets_draft_update", "sheets_draft_clear", "sheets_draft_add_sheet",
                                    "sheets_show_draft", "sheets_discard_draft", "sheets_apply_draft"})
        for spec in reg.values():
            self.assertEqual(spec["inputSchema"]["additionalProperties"], False)
            self.assertTrue(spec["description"])
            self.assertTrue(callable(spec["handler"]))

    def test_no_tool_can_write_directly(self):
        reg = build_tool_registry(self.make())
        args = {"sheets_draft_append": {"range": "Data", "values": [["x"]]},
                "sheets_draft_update": {"range": "Data!A1", "values": [["x"]]},
                "sheets_draft_clear": {"range": "Data!A1"}, "sheets_draft_add_sheet": {"title": "T"}}
        for n, extra in args.items():
            r = call_tool(reg, n, dict(extra, spreadsheet_id=SID))
            self.assertFalse(r["isError"], r)
        self.assertEqual(self.fake.writes, [])

    def test_call_tool_read(self):
        reg = build_tool_registry(self.make())
        r = call_tool(reg, "sheets_get_values", {"spreadsheet_id": SID, "range": "Data!A1:B1"})
        self.assertFalse(r["isError"])
        self.assertEqual(r["result"]["rows"], [["Name", "Email"]])

    def test_unknown_tool_and_args(self):
        reg = build_tool_registry(self.make())
        self.assertEqual(call_tool(reg, "nope")["error"]["type"], "unknown_tool")
        r = call_tool(reg, "sheets_info", {"spreadsheet_id": SID, "evil": 1})
        self.assertEqual(r["error"]["type"], "invalid_arguments")
        r = call_tool(reg, "sheets_info", {})
        self.assertEqual(r["error"]["type"], "invalid_arguments")

    def test_errors_mapped_without_secrets(self):
        reg = build_tool_registry(self.make())
        self.assertEqual(call_tool(reg, "sheets_info", {"spreadsheet_id": SID2})["error"]["type"], "not_allowed")
        self.assertEqual(call_tool(reg, "sheets_get_values", {"spreadsheet_id": SID, "range": ":::"})["error"]["type"],
                         "invalid_arguments")
        r = call_tool(reg, "sheets_apply_draft", {"draft_id": "drf_000000000000"})
        self.assertEqual(r["error"]["type"], "draft_not_found")
        self.assertIs(r["isError"], True)

    def test_apply_through_registry(self):
        t = self.make()
        reg = build_tool_registry(t)
        v = call_tool(reg, "sheets_draft_append", {"spreadsheet_id": SID, "range": "Data", "values": [["Zed"]]})["result"]
        r = call_tool(reg, "sheets_apply_draft", {"draft_id": v["draft_id"]})
        self.assertEqual(r["error"]["type"], "approval_required")
        r = call_tool(reg, "sheets_apply_draft", {"draft_id": v["draft_id"], "approval": approve(t, self.gate, v)})
        self.assertFalse(r["isError"])
        self.assertEqual(self.fake.sheets["Data"][4], ["Zed"])

    def test_uncertain_flag_reported(self):
        t = self.make()
        reg = build_tool_registry(t)
        v = t.draft_append(SID, "Data", [["x"]])
        fake = self.fake
        t.http._transport = lambda m, u, h, b, to, mb: (503, {}, b"{}") if m != "GET" else fake(m, u, h, b, to, mb)
        r = call_tool(reg, "sheets_apply_draft", {"draft_id": v["draft_id"], "approval": approve(t, self.gate, v)})
        self.assertEqual((r["error"]["type"], r["error"]["uncertain"]), ("server_error", True))

    def test_status_tool(self):
        reg = build_tool_registry(self.make())
        r = call_tool(reg, "sheets_status")["result"]
        self.assertTrue(r["enabled"] and r["writes_enabled"])
        json.dumps(r)


if __name__ == "__main__":
    unittest.main()
