"""Sheets tools: read-only tools, local draft tools, and the approval-gated apply."""
import csv
import hashlib
import io
import json
from urllib.parse import quote

from . import diff as df
from .a1 import (Range, cell_count, dims, format_a1, index_to_col, is_bounded, col_to_index, parse_a1,
                 validate_sheet_title)
from .config import SheetsConfig, check_id
from .drafts import DraftStore
from .errors import (ApprovalRequired, AuthRequired, BadRequest, ConflictError, DraftStateError, NotAllowed, NotFound,
                     SheetsError, WritesDisabled)
from .http import SheetsHTTP
from .sanitize import clean_cell, clean_text, guard_cell, guard_rows, wrap

RENDER = ("FORMATTED_VALUE", "UNFORMATTED_VALUE", "FORMULA")
MATCHES = ("contains", "equals", "startswith")
MAX_BATCH = 10
MAX_BEFORE_CHARS = 1024 * 1024
_KINDS = ("append", "update", "clear", "add_sheet")
SPREADSHEETS = "/v4/spreadsheets"


def _sha(obj):
    return hashlib.sha256(json.dumps(obj, sort_keys=True).encode("utf-8")).hexdigest()


class SheetsTools:
    def __init__(self, cfg, http, drafts=None):
        if not isinstance(cfg, SheetsConfig):
            raise TypeError("cfg must be a SheetsConfig")
        self.cfg, self.http = cfg, http
        self.drafts = drafts if drafts is not None else DraftStore()

    # ---- guards ----
    def _rid(self, sid):
        self.cfg.require_enabled()
        sid = check_id(sid)
        if sid not in self.cfg.readable_spreadsheets:
            raise NotAllowed("spreadsheet is not on the read allow-list")
        return sid

    def _wid(self, sid):
        sid = self._rid(sid)
        if sid not in self.cfg.writable_spreadsheets:
            raise NotAllowed("spreadsheet is not on the write allow-list")
        return sid

    def status(self):
        c = self.cfg
        return {"enabled": c.enabled is True, "writes_enabled": c.writes_enabled is True,
                "approver_configured": callable(c.approver), "write_token_configured": self.http.can_write,
                "readable_spreadsheets": len(c.readable_spreadsheets),
                "writable_spreadsheets": len(c.writable_spreadsheets), "formula_guard": c.formula_guard,
                "max_read_cells": c.max_read_cells, "max_write_cells": c.max_write_cells,
                "open_drafts": len(self.drafts._d)}

    # ---- low-level reads ----
    def _meta(self, sid):
        data = self.http.get_json("%s/%s" % (SPREADSHEETS, sid), {
            "fields": "spreadsheetId,properties.title,sheets.properties(sheetId,title,index,gridProperties(rowCount,columnCount))"})
        sheets = []
        for s in data.get("sheets") or []:
            p = s.get("properties") or {}
            g = p.get("gridProperties") or {}
            sheets.append({"sheet_id": p.get("sheetId"), "title": p.get("title"), "index": p.get("index"),
                           "rows": g.get("rowCount"), "columns": g.get("columnCount")})
        return {"title": (data.get("properties") or {}).get("title"), "sheets": sheets}

    def _fetch(self, sid, rng_text, render, cap, raw=False):
        """Returns (rows, returned_range, c1, r1, truncated). raw=True keeps values untouched (for hashing)."""
        rng = parse_a1(rng_text)
        if is_bounded(rng) and cell_count(rng) > cap:
            raise ValueError("range covers %d cells; the limit is %d" % (cell_count(rng), cap))
        a1 = format_a1(rng)
        data = self.http.get_json("%s/%s/values/%s" % (SPREADSHEETS, sid, quote(a1, safe="")),
                                  {"majorDimension": "ROWS", "valueRenderOption": render})
        rows, out, cells, truncated = data.get("values") or [], [], 0, False
        if not isinstance(rows, list):
            raise SheetsError("unexpected values payload")
        for r in rows:
            r = r if isinstance(r, list) else []
            cells += len(r)
            if cells > cap:
                truncated = True
                break
            out.append(list(r) if raw else [clean_cell(v) for v in r])
        c1, r1 = rng.c1 or 1, rng.r1 or 1
        ret = data.get("range")
        try:
            rr = parse_a1(ret)
            c1, r1 = rr.c1 or c1, rr.r1 or r1
        except Exception:
            ret = a1
        return out, clean_text(ret, 200), c1, r1, truncated

    # ---- read tools ----
    def info(self, spreadsheet_id):
        sid = self._rid(spreadsheet_id)
        m = self._meta(sid)
        sheets = [{"sheet_id": s["sheet_id"], "title": clean_text(s["title"], 100), "index": s["index"],
                   "rows": s["rows"], "columns": s["columns"]} for s in m["sheets"]]
        return wrap(spreadsheet_id=sid, title=clean_text(m["title"], 200), sheets=sheets)

    def get_values(self, spreadsheet_id, range, render="FORMATTED_VALUE"):
        sid = self._rid(spreadsheet_id)
        if render not in RENDER:
            raise ValueError("render must be one of %s" % (RENDER,))
        rows, ret, c1, r1, trunc = self._fetch(sid, range, render, self.cfg.max_read_cells)
        return wrap(spreadsheet_id=sid, range=ret, start_cell=index_to_col(c1) + str(r1), rows=rows,
                    row_count=len(rows), truncated=trunc)

    def batch_get(self, spreadsheet_id, ranges, render="FORMATTED_VALUE"):
        sid = self._rid(spreadsheet_id)
        if not isinstance(ranges, (list, tuple)) or not 1 <= len(ranges) <= MAX_BATCH:
            raise ValueError("ranges must be a list of 1..%d A1 ranges" % MAX_BATCH)
        if render not in RENDER:
            raise ValueError("render must be one of %s" % (RENDER,))
        budget, results = self.cfg.max_read_cells, []
        for rt in ranges:       # one allow-listed GET per range keeps every request small and individually capped
            rows, ret, c1, r1, trunc = self._fetch(sid, rt, render, budget)
            budget = max(0, budget - sum(len(r) for r in rows))
            results.append({"range": ret, "start_cell": index_to_col(c1) + str(r1), "rows": rows, "truncated": trunc})
        return wrap(spreadsheet_id=sid, results=results)

    def find_rows(self, spreadsheet_id, range, query, column=None, match="contains", header=True, limit=50):
        sid = self._rid(spreadsheet_id)
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise ValueError("query must be non-empty text of at most 200 characters")
        if match not in MATCHES:
            raise ValueError("match must be one of %s" % (MATCHES,))
        limit = max(1, min(int(limit), 200))
        rows, ret, c1, r1, trunc = self._fetch(sid, range, "FORMATTED_VALUE", self.cfg.max_read_cells)
        hdr = rows[0] if header and rows else None
        col = None
        if column is not None:
            if not isinstance(column, str) or not column.strip():
                raise ValueError("column must be a header name or column letters")
            names = [str(h).strip().casefold() for h in (hdr or [])]
            if column.strip().casefold() in names:
                col = names.index(column.strip().casefold())
            else:
                try:
                    col = col_to_index(column.strip()) - c1
                except ValueError:
                    raise ValueError("column is neither a header name nor column letters") from None
                if col < 0:
                    raise ValueError("column is left of the range")
        q = query.strip().casefold()

        def hit(cell):
            t = str(cell).casefold()
            return t == q if match == "equals" else (t.startswith(q) if match == "startswith" else q in t)
        found, total = [], 0
        for i, r in enumerate(rows):
            if header and i == 0:
                continue
            cells = [r[col]] if col is not None and col < len(r) else ([] if col is not None else r)
            if any(hit(c) for c in cells):
                total += 1
                if len(found) < limit:
                    found.append({"row": r1 + i, "cells": r})
        return wrap(spreadsheet_id=sid, range=ret, header=hdr, matches=found, match_count=total,
                    truncated_results=total > len(found), truncated=trunc)

    def export_csv(self, spreadsheet_id, range, max_bytes=None):
        sid = self._rid(spreadsheet_id)
        cap = min(int(max_bytes or self.cfg.max_export_bytes), self.cfg.max_export_bytes)
        rows, ret, c1, r1, trunc = self._fetch(sid, range, "FORMATTED_VALUE", self.cfg.max_read_cells)
        width = max([len(r) for r in rows] or [0])
        out, size, written = io.StringIO(), 0, 0
        w = csv.writer(out, lineterminator="\n")
        for r in rows:
            line = io.StringIO()
            csv.writer(line, lineterminator="\n").writerow([guard_cell(v, "escape") for v in r] + [""] * (width - len(r)))
            text = line.getvalue()
            if size + len(text.encode("utf-8")) > cap:
                trunc = True
                break
            out.write(text)
            size += len(text.encode("utf-8"))
            written += 1
        return wrap(spreadsheet_id=sid, range=ret, csv=out.getvalue(), rows=written, columns=width,
                    truncated=trunc, formula_guard="escaped formula-like cells with a leading apostrophe",
                    bytes=size)

    # ---- drafts (local only; reads for the diff) ----
    def _draft(self, kind, payload):
        d = self.drafts.create(kind, payload)
        return self._view(d)

    def _view(self, d):
        p = d.payload
        summary = {k: v for k, v in p.items() if k not in ("before", "values")}
        if "values" in p:
            summary["values_preview"] = df.preview_rows(p["values"])
        return wrap(draft_id=d.id, kind=d.kind, state=dict(d.state), payload_sha256=d.sha256, preview=summary,
                    note="This is a LOCAL draft. Nothing was written to Google Sheets. Applying needs "
                         "writes_enabled and a fresh approval for this exact draft.")

    def _write_range(self, text, need_bounded=False):
        rng = parse_a1(text)
        if rng.sheet is None:
            raise ValueError("write ranges must name the sheet, e.g. Data!A1:C3")
        if need_bounded:
            dims(rng)
        return rng

    def draft_append(self, spreadsheet_id, range, values):
        sid = self._wid(spreadsheet_id)
        rng = self._write_range(range)
        rows = guard_rows(values, self.cfg.formula_guard, max_cells=self.cfg.max_write_cells)
        if rng.sheet not in [s["title"] for s in self._meta(sid)["sheets"]]:
            raise NotFound("sheet %s does not exist in this spreadsheet" % clean_text(rng.sheet, 60))
        a1 = format_a1(rng)
        return self._draft("append", {
            "op": "append", "spreadsheet_id": sid, "range": a1, "rows": len(rows), "cols": len(rows[0]),
            "cells": len(rows) * len(rows[0]), "values": rows, "formula_guard": self.cfg.formula_guard,
            "diff": {"will_append_rows": df.preview_rows(rows), "shown": min(20, len(rows)), "total": len(rows)}})

    def _before(self, sid, a1, h, w):
        rows, _r, _c, _r1, trunc = self._fetch(sid, a1, "FORMULA", h * w, raw=True)
        if trunc:
            raise BadRequest("range holds more cells than expected; narrow it")
        before = df.pad(rows, h, w)
        if sum(len(x) for r in before for x in r) > MAX_BEFORE_CHARS:
            raise BadRequest("range content too large to preview safely; narrow it")
        return before

    def draft_update(self, spreadsheet_id, range, values):
        sid = self._wid(spreadsheet_id)
        rng = self._write_range(range)
        if rng.c1 is None or rng.r1 is None:
            raise ValueError("update needs a start cell such as Data!B2 or Data!B2:D4")
        rows = guard_rows(values, self.cfg.formula_guard, max_cells=self.cfg.max_write_cells)
        h, w = len(rows), len(rows[0])
        if is_bounded(rng) and (rng.c2 != rng.c1 or rng.r2 != rng.r1) and dims(rng) != (h, w):
            raise ValueError("values are %dx%d but the range is %dx%d" % (h, w, *dims(rng)))
        if rng.c1 + w - 1 > 18278:
            raise ValueError("values run past column ZZZ")
        target = Range(rng.sheet, rng.c1, rng.r1, rng.c1 + w - 1, rng.r1 + h - 1)
        a1 = format_a1(target)
        before = self._before(sid, a1, h, w)
        after = df.pad(rows, h, w)
        d = dict(df.diff_cells(before, rows, rng.c1, rng.r1))
        return self._draft("update", {
            "op": "update", "spreadsheet_id": sid, "range": a1, "rows": h, "cols": w, "cells": h * w, "values": rows,
            "before": before, "before_sha256": _sha(before), "after_sha256": _sha(after),
            "formula_guard": self.cfg.formula_guard, "diff": d})

    def draft_clear(self, spreadsheet_id, range):
        sid = self._wid(spreadsheet_id)
        rng = self._write_range(range, need_bounded=True)
        h, w = dims(rng)
        if h * w > self.cfg.max_write_cells:
            raise ValueError("range covers %d cells; the limit is %d" % (h * w, self.cfg.max_write_cells))
        a1 = format_a1(rng)
        before = self._before(sid, a1, h, w)
        d = dict(df.diff_cells(before, [[""] * w for _ in [0] * h], rng.c1, rng.r1))
        return self._draft("clear", {
            "op": "clear", "spreadsheet_id": sid, "range": a1, "rows": h, "cols": w, "cells": h * w,
            "before": before, "before_sha256": _sha(before), "diff": d})

    def draft_add_sheet(self, spreadsheet_id, title):
        sid = self._wid(spreadsheet_id)
        title = validate_sheet_title(title)
        if title.casefold() in [str(s["title"]).casefold() for s in self._meta(sid)["sheets"]]:
            raise BadRequest("a sheet with this title already exists")
        return self._draft("add_sheet", {"op": "add_sheet", "spreadsheet_id": sid, "title": title,
                                         "diff": {"will_create_sheet": title}})

    def show_draft(self, draft_id):
        return self._view(self.drafts.get(draft_id))

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- apply ----
    def apply_draft(self, draft_id, approval=None):
        self.cfg.require_enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        d = self.drafts.get(draft_id)
        if d.kind not in _KINDS:
            raise DraftStateError("unknown draft kind")
        sid = self._wid(d.payload["spreadsheet_id"])      # allow-lists are re-checked at apply time
        if not self.http.can_write:
            raise AuthRequired("no write token provider configured; writes are refused")
        action = "apply_" + d.kind
        res = self._perform(d, action, approval, sid)
        return wrap(action=action, draft_id=d.id, spreadsheet_id=sid, result=res)

    def _approve(self, draft, action, approval):
        approver = self.cfg.approver
        if not callable(approver):
            raise ApprovalRequired("no approver configured; writes are refused")
        try:
            ok = approver(draft.id, approval, draft.preview(action))
        except Exception:
            raise ApprovalRequired("approver failed; refusing") from None
        if ok is not True:      # only the literal True approves
            raise ApprovalRequired("approval not granted for this draft and action")

    def _precheck(self, d, sid):
        p = d.payload
        if d.kind in ("update", "clear"):
            now = self._before(sid, p["range"], p["rows"], p["cols"])
            if _sha(now) != p["before_sha256"]:
                raise ConflictError("the target range changed since the draft was made; make a new draft")
        elif d.kind == "add_sheet":
            if p["title"].casefold() in [str(s["title"]).casefold() for s in self._meta(sid)["sheets"]]:
                raise ConflictError("a sheet with this title now exists; make a new draft")
        else:
            rng = parse_a1(p["range"])
            if rng.sheet not in [s["title"] for s in self._meta(sid)["sheets"]]:
                raise ConflictError("the sheet no longer exists; make a new draft")

    def _do_write(self, d, sid):
        p, enc = d.payload, None
        if d.kind != "add_sheet":
            enc = quote(p["range"], safe="")
        base = "%s/%s" % (SPREADSHEETS, sid)
        if d.kind == "append":
            r = self.http.send_write("POST", "%s/values/%s:append" % (base, enc),
                                     {"valueInputOption": "RAW", "insertDataOption": "INSERT_ROWS",
                                      "includeValuesInResponse": "false"},
                                     {"majorDimension": "ROWS", "values": p["values"]})
            u = r.get("updates") or {}
            return {"updated_range": clean_text(u.get("updatedRange"), 200), "updated_rows": u.get("updatedRows"),
                    "updated_cells": u.get("updatedCells")}
        if d.kind == "update":
            r = self.http.send_write("PUT", "%s/values/%s" % (base, enc),
                                     {"valueInputOption": "RAW", "includeValuesInResponse": "false"},
                                     {"range": p["range"], "majorDimension": "ROWS", "values": p["values"]})
            return {"updated_range": clean_text(r.get("updatedRange"), 200), "updated_rows": r.get("updatedRows"),
                    "updated_cells": r.get("updatedCells")}
        if d.kind == "clear":
            r = self.http.send_write("POST", "%s/values/%s:clear" % (base, enc), None, {})
            return {"cleared_range": clean_text(r.get("clearedRange"), 200)}
        r = self.http.send_write("POST", "%s:batchUpdate" % base, None,
                                 {"requests": [{"addSheet": {"properties": {"title": p["title"]}}}]})
        props = (((r.get("replies") or [{}])[0]).get("addSheet") or {}).get("properties") or {}
        return {"sheet_id": props.get("sheetId"), "title": clean_text(props.get("title"), 100)}

    def _perform(self, draft, action, approval, sid):
        """State per (draft, action): sending -> done | failed (retry needs NEW approval) | unknown (never
        auto-retried). The stale-data check runs BEFORE the approval is consumed."""
        with self.drafts.lock:
            st = draft.state.get(action)
            if st in ("sending", "done"):
                raise DraftStateError("this action is %s for this draft" % ("in progress" if st == "sending" else "already done"))
            if st == "unknown":
                raise DraftStateError("outcome of a previous attempt is unknown; read the range to check before drafting again")
            self._precheck(draft, sid)
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            res = self._do_write(draft, sid)
        except SheetsError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return res


def create_sheets_tools(cfg, read_token_provider, write_token_provider=None, transport=None, **kw):
    """Convenience factory: SheetsTools(cfg, SheetsHTTP(...))."""
    return SheetsTools(cfg, SheetsHTTP(read_token_provider, write_token_provider, transport=transport, **kw))
