"""Salesforce tools: read-first (query/get/search/limits/stages) + draft-first, approval-gated writes with a
field-level diff. Policy (field allow-lists, PII, caps, untrusted wrapping) lives here, not in the adapter."""
import datetime
import decimal
import math
import re
import time

from .config import OBJECT_TYPES, READ_ONLY_TYPES, SalesforceConfig, valid_id
from .drafts import DraftStore
from .errors import (ApprovalRequired, BadRequest, Conflict, DraftStateError, FeatureDisabled, InvalidQuery, NotFound,
                     SfError, TargetNotAllowed, Unsupported, WritesDisabled)
from .sanitize import clean_value, short, strip_invisible, truncate, wrap
from .soql import SoqlBuilder, build_sosl

_CUR_RE = re.compile(r"^01g[A-Za-z0-9]{12,15}-\d{1,7}$")
_STAGE_RE = re.compile(r"^[A-Za-z0-9][A-Za-z0-9 _\-/&().,]{0,79}$")
_DATE_RE = re.compile(r"^\d{4}-\d{2}-\d{2}$")
_SEARCH_TYPES = ("Account", "Contact", "Lead", "Opportunity")
_REQUIRED = {"Account": ("Name",), "Contact": ("LastName",), "Lead": ("LastName", "Company"),
             "Opportunity": ("Name", "StageName", "CloseDate")}
_PARENT_TYPE = {"001": "Account", "003": "Contact", "00Q": "Lead", "006": "Opportunity"}
_WRITE_KINDS = ("create_record", "log_task", "update_record", "change_stage", "delete_record")
MAX_WHERE = 10


def _value(v):
    """JSON-friendly value -> python value for the SOQL builder. Dates/datetimes are explicit objects."""
    if isinstance(v, dict):
        if set(v) == {"date"} and isinstance(v["date"], str) and _DATE_RE.match(v["date"]):
            return datetime.date.fromisoformat(v["date"])
        if set(v) == {"datetime"} and isinstance(v["datetime"], str):
            try:
                return datetime.datetime.fromisoformat(v["datetime"].replace("Z", "+00:00"))
            except ValueError:
                raise InvalidQuery("invalid datetime") from None
        raise InvalidQuery("value objects must be {'date': 'YYYY-MM-DD'} or {'datetime': ISO-8601 with zone}")
    return v


class SalesforceTools:
    def __init__(self, config, provider, drafts=None, clock=time.time):
        self.cfg = config or SalesforceConfig()
        self.provider = provider
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds)
        self._src = "salesforce"

    # ---- guards ----
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("Salesforce integration is disabled (opt-in: enabled=True)")

    def _otype(self, value, pool=OBJECT_TYPES):
        self._enabled()
        if value not in pool:
            raise ValueError("object_type must be one of: " + ", ".join(pool))
        if value not in self.cfg.allowed_objects:
            raise TargetNotAllowed("object type is not enabled")
        return value

    @staticmethod
    def _id(otype, value):
        if not valid_id(value, otype):
            raise ValueError("invalid %s id" % otype)
        return value

    def _limit(self, n, default=25):
        try:
            n = int(n)
        except (TypeError, ValueError):
            n = default
        return max(1, min(n, self.cfg.max_results))

    def _fields(self, otype, fields):
        allowed = self.cfg.fields_for(otype)
        if fields is None:
            return list(allowed)
        if isinstance(fields, str) or not isinstance(fields, (list, tuple)) or not fields:
            raise ValueError("fields must be a non-empty list")
        for f in fields:
            if f not in allowed:
                raise TargetNotAllowed("field not allowed: %s" % short(f, 40))
        return list(dict.fromkeys(fields))

    # ---- shaping ----
    @staticmethod
    def _pick(rec, f):
        if "." in f:
            a, b = f.split(".", 1)
            sub = rec.get(a)
            return sub.get(b) if isinstance(sub, dict) else None
        return rec.get(f)

    def _shape(self, otype, rec, fields, flags):
        out = {}
        for f in fields:       # defence in depth: the adapter is not trusted to have filtered
            v = self._pick(rec, f)
            if v not in (None, ""):
                cv, cut = clean_value(f, v, self.cfg.max_text_chars, self.cfg.allow_email, self.cfg.allow_phone)
                out[f] = cv
                flags["truncated"] = flags["truncated"] or cut
        return {"type": otype, "id": short(rec.get("Id"), 18), "fields": out,
                "updated": short(rec.get("LastModifiedDate"), 40)}

    def _result(self, otype, recs, fields, nxt, **extra):
        flags, out, budget, dropped = {"truncated": False}, [], self.cfg.max_total_chars, 0
        for r in recs if isinstance(recs, list) else []:
            if not isinstance(r, dict):
                continue
            if budget <= 0:
                dropped += 1
                continue
            s = self._shape(otype, r, fields, flags)
            budget -= sum(len(str(v)) for v in s["fields"].values())
            out.append(s)
        warnings = []
        if dropped:
            warnings.append("%d record(s) dropped: output size cap" % dropped)
        if flags["truncated"]:
            warnings.append("some text was truncated")
        return wrap(self._src, object_type=otype, count=len(out), records=out, next_cursor=nxt,
                    truncated=flags["truncated"], warnings=warnings, **extra)

    # ---- reads ----
    def info(self):
        self._enabled()
        c = self.cfg
        return {"provider": "salesforce", "instance_url": c.instance_url, "api_version": c.api_version,
                "writes_enabled": c.writes_enabled, "allow_delete": c.allow_delete,
                "objects": sorted(c.allowed_objects), "pii_fields": sorted(c.pii_fields),
                "fields": {t: list(c.fields_for(t)) for t in sorted(c.allowed_objects)},
                "create_allowed_objects": sorted(c.create_allowed_objects),
                "min_api_remaining": c.min_api_remaining}

    def _where(self, b, where, logic):
        if where is None:
            return
        if not isinstance(where, (list, tuple)) or len(where) > MAX_WHERE:
            raise InvalidQuery("where must be a list of at most %d conditions" % MAX_WHERE)
        b.logic(logic)
        for c in where:
            if not isinstance(c, dict) or not set(c) <= {"field", "op", "value"} or "field" not in c or "op" not in c:
                raise InvalidQuery("each condition needs field, op and (usually) value")
            v = c.get("value")
            v = [_value(x) for x in v] if isinstance(v, (list, tuple)) else _value(v)
            b.where(c["field"], c["op"], v)

    def query(self, object_type, where=None, fields=None, order_by=None, descending=False, logic="AND",
              limit=25, cursor=None):
        otype = self._otype(object_type)
        f = self._fields(otype, fields)
        allowed = set(self.cfg.fields_for(otype))
        b = SoqlBuilder(otype, allowed_fields=allowed).select("Id", *f)
        self._where(b, where, logic)
        if order_by:
            b.order_by(order_by, "DESC" if descending is True else "ASC")
        b.limit(self._limit(limit))
        soql = b.build()
        if cursor not in (None, "") and (not isinstance(cursor, str) or not _CUR_RE.match(cursor)):
            raise ValueError("invalid cursor")
        recs, nxt, total = self.provider.query(soql, cursor or None)
        return self._result(otype, recs, f, nxt, total_size=total if isinstance(total, int) else None)

    def _fetch(self, otype, oid, fields):
        b = SoqlBuilder(otype, allowed_fields=set(self.cfg.fields_for(otype))).select("Id", *fields)
        b.where("Id", "=", oid).limit(1)
        recs, _n, _t = self.provider.query(b.build())
        if not recs or not isinstance(recs[0], dict):
            raise NotFound("not found")
        return recs[0]

    def get(self, object_type, id, fields=None):
        otype = self._otype(object_type)
        f = self._fields(otype, fields)
        rec = self._fetch(otype, self._id(otype, id), f)
        return self._result(otype, [rec], f, None)

    def search(self, text, object_types=None, limit=20):
        """SOSL search over NAME fields only (so e-mail/phone existence cannot be probed)."""
        self._enabled()
        types = list(object_types) if object_types else [t for t in _SEARCH_TYPES if t in self.cfg.allowed_objects]
        if not types or any(t not in _SEARCH_TYPES for t in types):
            raise ValueError("object_types must be among: " + ", ".join(_SEARCH_TYPES))
        for t in types:
            self._otype(t)
        ret = {t: ["Id"] + [f for f in self.cfg.fields_for(t) if "." not in f] for t in types}
        sosl = build_sosl(text if isinstance(text, str) else "", ret, self._limit(limit, 20), scope="NAME")
        recs = self.provider.search(sosl)
        by = {}
        for r in recs:
            t = ((r or {}).get("attributes") or {}).get("type") if isinstance(r, dict) else None
            if t in ret:
                by.setdefault(t, []).append(r)
        groups = {t: self._result(t, by.get(t, []), [f for f in ret[t] if f != "Id"], None) for t in types}
        return wrap(self._src, search_scope="NAME fields", groups=groups,
                    count=sum(g["count"] for g in groups.values()))

    def limits(self):
        self._enabled()
        d = self.provider.limits()
        h = getattr(self.provider, "http", None)
        return {"daily_api_requests": d, "last_seen": {"used": getattr(h, "used", None),
                                                       "total": getattr(h, "total", None),
                                                       "remaining": getattr(h, "remaining", None)},
                "refuse_below": self.cfg.min_api_remaining}

    def stages(self):
        self._otype("Opportunity")
        f = [x for x in self.cfg.fields_for("OpportunityStage")]
        b = SoqlBuilder("OpportunityStage", allowed_fields=set(f)).select(*f).where("IsActive", "=", True)
        b.order_by("SortOrder").limit(200)
        recs, _n, _t = self.provider.query(b.build())
        out = [{"api_name": short(r.get("ApiName"), 80), "label": short(r.get("MasterLabel"), 100),
                "order": r.get("SortOrder") if isinstance(r.get("SortOrder"), int) else None,
                "is_closed": r.get("IsClosed") is True, "is_won": r.get("IsWon") is True}
               for r in recs[:200] if isinstance(r, dict)]
        return wrap(self._src, stages=out)

    # ---- draft helpers ----
    def _wid(self, otype, oid):
        """Existing-record write target must be allow-listed."""
        self._enabled()
        if otype not in OBJECT_TYPES or otype not in self.cfg.allowed_objects:
            raise TargetNotAllowed("object type is not writable")
        oid = self._id(otype, oid)
        if oid not in self.cfg.write_allowed_ids.get(otype, frozenset()):
            raise TargetNotAllowed("record is not on the write allow-list")
        return oid

    def _clean_write(self, otype, fields):
        allowed = self.cfg.write_fields_for(otype)
        if not isinstance(fields, dict) or not fields:
            raise ValueError("fields must be a non-empty object")
        out = {}
        for k in sorted(fields):
            v = fields[k]
            if k not in allowed:
                raise TargetNotAllowed("field is not writable: %s" % short(k, 40))
            if k == "Amount":
                if isinstance(v, bool) or not isinstance(v, (int, float, decimal.Decimal)) or not math.isfinite(float(v)):
                    raise ValueError("Amount must be a finite number")
                out[k] = float(v) if not isinstance(v, int) else v
                continue
            if isinstance(v, bool) or not isinstance(v, str):
                raise ValueError("%s must be a string" % k)
            text = strip_invisible(v).strip()
            if not text:
                raise ValueError("%s must not be empty" % k)
            if k in ("CloseDate", "ActivityDate"):
                try:
                    datetime.date.fromisoformat(text)
                except ValueError:
                    raise ValueError("%s must be YYYY-MM-DD" % k) from None
                if not _DATE_RE.match(text):
                    raise ValueError("%s must be YYYY-MM-DD" % k)
            elif k in ("WhoId", "WhatId"):
                if not valid_id(text) or text[:3] not in (("003", "00Q") if k == "WhoId" else ("001", "006")):
                    raise ValueError("%s has the wrong id type" % k)
            elif k == "StageName":
                if not _STAGE_RE.match(text):
                    raise ValueError("invalid stage name")
                if self.cfg.write_allowed_stages and text not in self.cfg.write_allowed_stages:
                    raise TargetNotAllowed("stage is not on the write allow-list")
            else:
                cap = self.cfg.max_draft_text_chars if k == "Description" else 255
                if len(text) > cap:
                    raise ValueError("%s too long (max %d chars)" % (k, cap))
            out[k] = text
        return out

    def _show(self, name, v, scrub=True):
        if v is None:
            return None
        if not scrub:      # the user's own proposed text: shown as written (invisibles stripped, length capped)
            return truncate(strip_invisible(v), 200)[0] if isinstance(v, str) else v
        cv, _ = clean_value(name, v, 200, self.cfg.allow_email, self.cfg.allow_phone)
        return cv

    def _diff(self, before, after):
        """Field-level diff. 'before' values come from Salesforce, so they are cleaned/untrusted like any read."""
        rows = []
        for k in sorted(after):
            b, a = (before or {}).get(k), after[k]
            same = b is not None and (str(b) == str(a) or (isinstance(a, (int, float)) and _num_eq(b, a)))
            rows.append({"field": k, "before": self._show(k, b), "after": self._show(k, a, scrub=False), "changed": not same})
        return rows

    def _readable(self, otype, names):
        allowed = set(self.cfg.fields_for(otype))
        missing = [n for n in names if n not in allowed]
        if missing:
            raise TargetNotAllowed("field cannot be read under the current policy, so no diff can be shown: %s" % missing[0])

    def _draft(self, kind, payload, summary):
        d = self.drafts.create(kind, payload)
        out = d.preview()
        out["note"] = "Local draft only: nothing was sent to Salesforce. " + summary
        return out

    # ---- drafts (local only; update-style drafts do one READ for the diff) ----
    def draft_create(self, object_type, fields):
        otype = self._otype(object_type)
        self._enabled()
        if otype == "Task":
            raise TargetNotAllowed("use draft_log_task for activities")
        if otype not in self.cfg.create_allowed_objects:
            raise TargetNotAllowed("creating %s records is not enabled" % otype)
        clean = self._clean_write(otype, fields)
        missing = [r for r in _REQUIRED[otype] if r not in clean]
        if missing:
            raise ValueError("missing required field(s): " + ", ".join(missing))
        payload = {"op": "create", "object_type": otype, "fields": clean, "diff": self._diff({}, clean)}
        return self._draft("create_record", payload, "Applying creates one new %s. Creating is not idempotent." % otype)

    def draft_update(self, object_type, id, fields):
        otype = self._otype(object_type)
        if otype == "Task":
            raise TargetNotAllowed("tasks are only created, never edited, by this package")
        oid = self._wid(otype, id)
        clean = self._clean_write(otype, fields)
        return self._update_draft("update_record", otype, oid, clean)

    def draft_stage(self, id, stage):
        oid = self._wid("Opportunity", id)
        clean = self._clean_write("Opportunity", {"StageName": stage})
        return self._update_draft("change_stage", "Opportunity", oid, clean)

    def _update_draft(self, kind, otype, oid, clean):
        self._readable(otype, list(clean))
        rec = self._fetch(otype, oid, sorted(set(clean) | {"LastModifiedDate"}))
        stamp = rec.get("LastModifiedDate")
        if not isinstance(stamp, str):
            raise BadRequest("record has no LastModifiedDate, cannot detect concurrent changes")
        diff = self._diff(rec, clean)
        if not any(r["changed"] for r in diff):
            raise ValueError("no changes: every field already has that value")
        payload = {"op": "update", "object_type": otype, "object_id": oid, "fields": clean,
                   "baseline": {"LastModifiedDate": stamp[:40]}, "diff": diff}
        return self._draft(kind, payload, "Applying updates this %s; it is refused if the record changed since." % otype)

    def draft_log_task(self, subject, description=None, who_id=None, what_id=None, status="Completed",
                       priority="Normal", activity_date=None):
        self._otype("Task")
        parents = []
        for k, v in (("WhoId", who_id), ("WhatId", what_id)):
            if v is not None:
                if not valid_id(v) or v[:3] not in _PARENT_TYPE:
                    raise ValueError("%s must be an Account, Contact, Lead or Opportunity id" % k)
                parents.append((k, v))
        if not parents:
            raise ValueError("a task must be logged against a who_id or what_id")
        for k, v in parents:
            self._wid(_PARENT_TYPE[v[:3]], v)
        raw = {"Subject": subject, "Status": status, "Priority": priority}
        for k, v in (("Description", description), ("ActivityDate", activity_date), ("WhoId", who_id), ("WhatId", what_id)):
            if v is not None:
                raw[k] = v
        clean = self._clean_write("Task", raw)
        payload = {"op": "create", "object_type": "Task", "fields": clean, "diff": self._diff({}, clean)}
        return self._draft("log_task", payload, "Applying logs one activity (Task) on the record.")

    def draft_delete(self, object_type, id):
        """Single-record delete. Off entirely unless allow_delete=True; type must be in delete_allowed_objects."""
        self._enabled()
        if self.cfg.allow_delete is not True:
            raise FeatureDisabled("deleting is disabled (opt-in: allow_delete=True)")
        otype = self._otype(object_type)
        if otype not in self.cfg.delete_allowed_objects:
            raise TargetNotAllowed("deleting %s records is not enabled" % otype)
        oid = self._wid(otype, id)
        names = [f for f in self.cfg.fields_for(otype) if "." not in f][:8]
        rec = self._fetch(otype, oid, names)
        stamp = rec.get("LastModifiedDate")
        if not isinstance(stamp, str):
            raise BadRequest("record has no LastModifiedDate")
        diff = [{"field": f, "before": self._show(f, rec.get(f)), "after": None, "changed": True}
                for f in names if rec.get(f) not in (None, "")]
        payload = {"op": "delete", "object_type": otype, "object_id": oid, "baseline": {"LastModifiedDate": stamp[:40]},
                   "diff": diff}
        return self._draft("delete_record", payload, "Applying DELETES this one %s record (Salesforce recycle bin)." % otype)

    def show_draft(self, draft_id):
        return self.drafts.get(draft_id).preview()

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- the only write path ----
    def _recheck(self, d):
        """Re-apply every allow-list before any approval is consumed (policy may have changed since drafting)."""
        p, c = d.payload, self.cfg
        t = p["object_type"]
        if d.kind == "create_record":
            if t == "Task" or t not in c.create_allowed_objects:
                raise TargetNotAllowed("creating %s records is not enabled" % t)
        elif d.kind == "log_task":
            for k in ("WhoId", "WhatId"):
                v = p["fields"].get(k)
                if v:
                    self._wid(_PARENT_TYPE[v[:3]], v)
        elif d.kind in ("update_record", "change_stage", "delete_record"):
            self._wid(t, p["object_id"])
            if d.kind == "delete_record" and not (c.allow_delete is True and t in c.delete_allowed_objects):
                raise FeatureDisabled("deleting is disabled")
            if d.kind == "change_stage" and c.write_allowed_stages and p["fields"]["StageName"] not in c.write_allowed_stages:
                raise TargetNotAllowed("stage is not on the write allow-list")
        else:
            raise DraftStateError("unknown draft kind")

    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        if not getattr(self.provider, "supports_writes", False):
            raise Unsupported("this adapter is read-only")
        d = self.drafts.get(draft_id)
        self._recheck(d)
        p = d.payload
        action = "apply_" + d.kind
        self._state_guard(d, action)        # no API call is spent on an action that cannot run
        if d.kind in ("update_record", "change_stage", "delete_record"):   # optimistic concurrency, before approval
            rec = self._fetch(p["object_type"], p["object_id"], ["LastModifiedDate"])
            if rec.get("LastModifiedDate") != p["baseline"]["LastModifiedDate"]:
                raise Conflict("record changed since the draft was made; create a new draft")
        res = self._perform(d, action, approval, lambda: self.provider.apply(d.kind, dict(p)))
        return {"ok": True, "action": action, "id": res.get("id") if isinstance(res, dict) else None}

    @staticmethod
    def _state_guard(draft, action):
        st = draft.state.get(action)
        if st in ("sending", "done"):
            raise DraftStateError("this action is %s for this draft" % ("in progress" if st == "sending" else "already done"))
        if st == "unknown":
            raise DraftStateError("outcome of a previous attempt is unknown; check Salesforce before drafting again")

    def _approve(self, draft, action, approval):
        if not callable(self.cfg.approver):
            raise ApprovalRequired("no approver configured; writes are refused")
        try:
            ok = self.cfg.approver(draft.id, approval, draft.preview(action))
        except Exception:
            raise ApprovalRequired("approver failed; refusing") from None
        if ok is not True:      # only the literal True approves
            raise ApprovalRequired("approval not granted for this draft and action")

    def _perform(self, draft, action, approval, call):
        """State per (draft, action): sending -> done | failed (retry needs NEW approval) | unknown (never auto-retried)."""
        with self.drafts.lock:
            self._state_guard(draft, action)
            if draft.current_sha() != draft.sha256:
                raise DraftStateError("draft content changed after it was created; refusing")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except SfError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result


def _num_eq(b, a):
    try:
        return float(b) == float(a)
    except (TypeError, ValueError):
        return False
