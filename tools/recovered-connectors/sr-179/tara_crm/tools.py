"""CRM tools: read-first (search/get/list/related/pipelines) + draft-first, approval-gated writes.
Policy (field allow-list, PII scrubbing, size caps, untrusted wrapping) lives here, not in adapters."""
import re
import time

from .config import CrmConfig, OBJECT_TYPES
from .drafts import DraftStore
from .errors import (ApprovalRequired, CrmError, DraftStateError, FeatureDisabled, TargetNotAllowed,
                     Unsupported, WritesDisabled)
from .sanitize import clean_value, short, strip_invisible, truncate, wrap

_ID_RE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_CUR_RE = re.compile(r"^[A-Za-z0-9_\-=]{1,100}$")
_STAGE_RE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_ENTITIES = ("contact", "company", "deal")


class CrmTools:
    def __init__(self, config, provider, drafts=None, clock=time.time):
        self.cfg = config or CrmConfig()
        self.provider = provider
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds)
        self._src = "crm:" + str(getattr(provider, "name", "unknown"))

    # ---- guards ----
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("CRM integration is disabled (opt-in: enabled=True)")

    def _otype(self, value, allowed=OBJECT_TYPES):
        self._enabled()
        if value not in allowed:
            raise ValueError("object_type must be one of: " + ", ".join(allowed))
        if value not in self.cfg.allowed_objects:
            raise TargetNotAllowed("object type is not enabled")
        return value

    @staticmethod
    def _id(value):
        if isinstance(value, bool) or not isinstance(value, (str, int)) or not _ID_RE.match(str(value).strip()):
            raise ValueError("invalid id")
        return str(value).strip()

    @staticmethod
    def _cursor(value):
        if value is None or value == "":
            return None
        if not isinstance(value, str) or not _CUR_RE.match(value):
            raise ValueError("invalid cursor")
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
    def _shape(self, otype, rec, fields, flags):
        props = rec.get("properties") or {}
        out = {}
        cap = self.cfg.max_note_chars if otype == "note" else self.cfg.max_text_chars
        for f in fields:       # defence in depth: adapters are not trusted to have filtered
            if f in props and props[f] not in (None, ""):
                v, cut = clean_value(f, props[f], cap, self.cfg.allow_email, self.cfg.allow_phone)
                out[f] = v
                flags["truncated"] = flags["truncated"] or cut
        return {"type": otype, "id": short(rec.get("id"), 64), "fields": out,
                "created": short(rec.get("created"), 40), "updated": short(rec.get("updated"), 40)}

    def _result(self, otype, recs, fields, nxt, **extra):
        flags, out, budget, dropped = {"truncated": False}, [], self.cfg.max_total_chars, 0
        for r in recs if isinstance(recs, list) else []:
            if not isinstance(r, dict):
                continue
            s = self._shape(otype, r, fields, flags)
            size = sum(len(str(v)) for v in s["fields"].values())
            if budget <= 0:
                dropped += 1
                continue
            budget -= size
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
        return {"provider": getattr(self.provider, "name", "unknown"), "writes_enabled": self.cfg.writes_enabled,
                "supports_writes": bool(getattr(self.provider, "supports_writes", False)),
                "objects": sorted(self.cfg.allowed_objects),
                "fields": {t: list(self.cfg.fields_for(t)) for t in sorted(self.cfg.allowed_objects)},
                "pii_fields": sorted(self.cfg.pii_fields)}

    def search(self, object_type, query, limit=25, cursor=None, fields=None):
        otype = self._otype(object_type, _ENTITIES)
        if not isinstance(query, str) or not query.strip():
            raise ValueError("query is required")
        q = strip_invisible(query).strip()[:200]
        f = self._fields(otype, fields)
        recs, nxt = self.provider.search(otype, q, f, self._limit(limit), self._cursor(cursor))
        return self._result(otype, recs, f, nxt)

    def get(self, object_type, id, fields=None):
        otype = self._otype(object_type)
        f = self._fields(otype, fields)
        rec = self.provider.get(otype, self._id(id), f)
        return self._result(otype, [rec], f, None)

    def list(self, object_type, limit=25, cursor=None, fields=None):
        otype = self._otype(object_type, _ENTITIES)
        f = self._fields(otype, fields)
        recs, nxt = self.provider.list(otype, f, self._limit(limit), self._cursor(cursor))
        return self._result(otype, recs, f, nxt)

    def related(self, object_type, id, to_type, limit=25, cursor=None, fields=None):
        otype = self._otype(object_type, _ENTITIES)
        target = self._otype(to_type)
        if target == otype:
            raise ValueError("to_type must differ from object_type")
        f = self._fields(target, fields)
        recs, nxt = self.provider.related(otype, self._id(id), target, f, self._limit(limit),
                                          self._cursor(cursor))
        return self._result(target, recs, f, nxt, related_to={"type": otype, "id": self._id(id)})

    def pipelines(self):
        self._otype("deal")
        raw = self.provider.pipelines()
        out = [{"id": short(p.get("id"), 64), "label": short(p.get("label"), 100),
                "stages": [{"id": short(s.get("id"), 64), "label": short(s.get("label"), 100),
                            "order": s.get("order") if isinstance(s.get("order"), (int, float)) else None}
                           for s in (p.get("stages") or [])[:100]]}
               for p in (raw if isinstance(raw, list) else [])[:50] if isinstance(p, dict)]
        return wrap(self._src, pipelines=out)

    # ---- drafts (local only) ----
    def _wid(self, otype, oid):
        self._enabled()
        if otype not in _ENTITIES or otype not in self.cfg.allowed_objects:
            raise TargetNotAllowed("object type is not writable")
        oid = self._id(oid)
        if oid not in self.cfg.write_allowed_ids.get(otype, frozenset()):
            raise TargetNotAllowed("record is not on the write allow-list")
        return oid

    def _draft(self, kind, payload, summary):
        d = self.drafts.create(kind, payload)
        out = d.preview()
        out["note"] = "Local draft only: nothing was sent to the CRM. " + summary
        return out

    def draft_note(self, object_type, id, body):
        if object_type not in _ENTITIES:
            raise ValueError("object_type must be one of: " + ", ".join(_ENTITIES))
        oid = self._wid(object_type, id)
        if not isinstance(body, str) or not strip_invisible(body).strip():
            raise ValueError("body is required")
        text, cut = truncate(strip_invisible(body).strip(), self.cfg.max_draft_note_chars)
        if cut:
            raise ValueError("note too long (max %d chars)" % self.cfg.max_draft_note_chars)
        return self._draft("add_note", {"object_type": object_type, "object_id": oid, "body": text},
                           "Applying adds a note to the %s." % object_type)

    def draft_deal_stage(self, id, stage, pipeline=None):
        oid = self._wid("deal", id)
        if not isinstance(stage, str) or not _STAGE_RE.match(stage):
            raise ValueError("invalid stage id")
        if self.cfg.write_allowed_stages and stage not in self.cfg.write_allowed_stages:
            raise TargetNotAllowed("stage is not on the write allow-list")
        payload = {"object_type": "deal", "object_id": oid, "stage": stage}
        if pipeline is not None:
            if not isinstance(pipeline, str) or not _STAGE_RE.match(pipeline):
                raise ValueError("invalid pipeline id")
            payload["pipeline"] = pipeline
        return self._draft("update_deal_stage", payload, "Applying moves the deal to stage %s." % stage)

    def show_draft(self, draft_id):
        return self.drafts.get(draft_id).preview()

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- the only write path ----
    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        if not getattr(self.provider, "supports_writes", False):
            raise Unsupported("this adapter is read-only")
        d = self.drafts.get(draft_id)
        p = d.payload
        self._wid(p["object_type"], p["object_id"])     # re-check allow-lists before any approval is consumed
        if d.kind == "update_deal_stage" and self.cfg.write_allowed_stages and \
                p["stage"] not in self.cfg.write_allowed_stages:
            raise TargetNotAllowed("stage is not on the write allow-list")
        if d.kind not in ("add_note", "update_deal_stage"):
            raise DraftStateError("unknown draft kind")
        action = "apply_" + d.kind
        res = self._perform(d, action, approval, lambda: self.provider.apply(d.kind, dict(p)))
        return {"ok": True, "action": action, "id": res.get("id") if isinstance(res, dict) else None}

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
            st = draft.state.get(action)
            if st in ("sending", "done"):
                raise DraftStateError("this action is %s for this draft" % ("in progress" if st == "sending" else "already done"))
            if st == "unknown":
                raise DraftStateError("outcome of a previous attempt is unknown; check the CRM before drafting again")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except CrmError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result
