"""Test helpers. Everything is FAKE: fake ids, fake tokens, an in-memory fake Sheets API. No network, no real services."""
import json
import re
import unittest
from urllib.parse import parse_qs, unquote, urlsplit

from tara_sheets import (ApprovalGate, SheetsConfig, SheetsHTTP, SheetsTools, format_a1, index_to_col, parse_a1)
from tara_sheets.errors import TransportError

SID = "1FAKEsheetIDforTESTSonly0000000000000000"
SID2 = "1OTHERfakeIDforTESTSonly000000000000000"
RTOK = "ya29.FAKE-READ-TOKEN-not-real"
WTOK = "ya29.FAKE-WRITE-TOKEN-not-real"


class Clock:
    def __init__(self, t=1_800_000_000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


def base_sheets():
    return {"Data": [["Name", "Email", "Qty"], ["Alice", "a@example.com", "5"], ["Bob", "b@example.com", "7"],
                     ["Carol", "c@example.com", "=SUM(C2:C3)"]],
            "Empty": [], "My Sheet": [["x", "y"], ["1", "2"]]}


def err(status, message="boom", reason=None, headers=None):
    body = {"error": {"code": status, "message": message, "status": reason or "ERR"}}
    if reason:
        body["error"]["errors"] = [{"reason": reason}]
    return (status, headers or {}, json.dumps(body).encode())


class FakeSheets:
    """In-memory Sheets v4 look-alike for ONE spreadsheet id. Records every call; 'queue' scripts overrides
    (an (status, headers, body) tuple, an Exception, or a callable(call) -> entry)."""

    def __init__(self, sheets=None, sid=SID):
        self.sheets, self.sid, self.calls, self.queue, self.next_id = sheets or base_sheets(), sid, [], [], 100

    @property
    def writes(self):
        return [c for c in self.calls if c["method"] != "GET"]

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        call = {"method": method, "url": url, "headers": dict(headers),
                "body": json.loads(body.decode()) if body else None}
        self.calls.append(call)
        if self.queue:
            item = self.queue.pop(0)
            if callable(item):
                item = item(call)
            if isinstance(item, Exception):
                raise item
            return item
        return self._route(call, urlsplit(url), parse_qs(urlsplit(url).query))

    def _ok(self, obj):
        return 200, {}, json.dumps(obj).encode()

    def _slice(self, text, render):
        rng = parse_a1(text)
        title = rng.sheet or list(self.sheets)[0]
        if title not in self.sheets:
            return None, err(400, "Unable to parse range: " + text)
        rows = self.sheets[title]
        width = max([len(r) for r in rows] or [1])
        c1, r1 = rng.c1 or 1, rng.r1 or 1
        c2, r2 = rng.c2 or max(width, 1), rng.r2 or max(len(rows), 1)
        out = []
        for i in range(r1 - 1, r2):
            row = rows[i] if i < len(rows) else []
            vals = []
            for j in range(c1 - 1, c2):
                v = row[j] if j < len(row) else ""
                if render != "FORMULA" and isinstance(v, str) and v.startswith("="):
                    v = "99"
                vals.append(v)
            while vals and vals[-1] == "":
                vals.pop()
            out.append(vals)
        while out and not out[-1]:
            out.pop()
        res = {"range": "%s!%s%d:%s%d" % (title, index_to_col(c1), r1, index_to_col(c2), r2), "majorDimension": "ROWS"}
        if out:
            res["values"] = out
        return res, None

    def _route(self, call, u, qs):
        p = u.path
        base = "/v4/spreadsheets/" + self.sid
        if not p.startswith(base):
            return err(404, "not found")
        rest = p[len(base):]
        m = call["method"]
        if m == "GET" and rest == "":
            return self._ok({"spreadsheetId": self.sid, "properties": {"title": "Fake Book"}, "sheets": [
                {"properties": {"sheetId": i, "title": t, "index": i, "gridProperties": {"rowCount": 1000, "columnCount": 26}}}
                for i, t in enumerate(self.sheets)]})
        if m == "GET" and rest.startswith("/values/"):
            res, e = self._slice(unquote(rest[len("/values/"):]), qs.get("valueRenderOption", ["FORMATTED_VALUE"])[0])
            return e or self._ok(res)
        if m == "POST" and rest == ":batchUpdate":
            title = call["body"]["requests"][0]["addSheet"]["properties"]["title"]
            if title in self.sheets:
                return err(400, "already exists")
            self.sheets[title] = []
            self.next_id += 1
            return self._ok({"replies": [{"addSheet": {"properties": {"sheetId": self.next_id, "title": title, "index": 9}}}]})
        if rest.startswith("/values/"):
            tail = rest[len("/values/"):]
            if m == "POST" and tail.endswith(":append"):
                rng = parse_a1(unquote(tail[:-len(":append")]))
                if rng.sheet not in self.sheets:
                    return err(400, "Unable to parse range")
                rows = self.sheets[rng.sheet]
                while rows and not any(rows[-1]):
                    rows.pop()
                start = len(rows) + 1
                for r in call["body"]["values"]:
                    rows.append(list(r))
                vals = call["body"]["values"]
                return self._ok({"updates": {"updatedRange": "%s!A%d" % (rng.sheet, start), "updatedRows": len(vals),
                                             "updatedCells": sum(len(r) for r in vals)}})
            if m == "PUT":
                rng = parse_a1(unquote(tail))
                rows = self.sheets[rng.sheet]
                for i, r in enumerate(call["body"]["values"]):
                    while len(rows) < rng.r1 + i:
                        rows.append([])
                    row = rows[rng.r1 - 1 + i]
                    for j, v in enumerate(r):
                        while len(row) < rng.c1 + j:
                            row.append("")
                        row[rng.c1 - 1 + j] = v
                vals = call["body"]["values"]
                return self._ok({"updatedRange": format_a1(rng), "updatedRows": len(vals),
                                 "updatedCells": sum(len(r) for r in vals)})
            if m == "POST" and tail.endswith(":clear"):
                rng = parse_a1(unquote(tail[:-len(":clear")]))
                rows = self.sheets[rng.sheet]
                for i in range(rng.r1 - 1, min(rng.r2, len(rows))):
                    for j in range(rng.c1 - 1, min(rng.c2, len(rows[i]))):
                        rows[i][j] = ""
                return self._ok({"clearedRange": format_a1(rng)})
        return err(404, "unhandled " + m + " " + rest)


def make_tools(sheets=None, writes=True, approve=True, readable=(SID,), writable=(SID,), guard="escape",
               write_token=True, **cfg_kw):
    """Returns (tools, fake, gate, clock). All sleeps are no-ops."""
    clock, fake = Clock(), FakeSheets(sheets)
    gate = ApprovalGate(clock=clock)
    cfg = SheetsConfig(enabled=True, writes_enabled=writes, approver=gate if approve else None,
                       readable_spreadsheets=readable, writable_spreadsheets=writable, formula_guard=guard, **cfg_kw)
    http = SheetsHTTP(lambda: RTOK, (lambda: WTOK) if write_token else None, transport=fake,
                      sleep=lambda s: None, rand=lambda: 0.0)
    tools = SheetsTools(cfg, http)
    tools.drafts._clock = clock
    return tools, fake, gate, clock


def approve(tools, gate, draft_view, action=None):
    d = tools.drafts.get(draft_view["draft_id"])
    return gate.grant(d.id, d.sha256, action or "apply_" + d.kind)


class Base(unittest.TestCase):
    def make(self, **kw):
        self.tools, self.fake, self.gate, self.clock = make_tools(**kw)
        return self.tools
