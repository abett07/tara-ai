"""Notion tools: read-first (search/get/read/query/schema/users) + draft-first, approval-gated writes."""
import time

from .config import NotionConfig
from .content import (blocks_to_text, build_properties, database_summary, page_properties, page_summary,
                      page_title, property_value, text_to_blocks, truncate, wrap, rich_text, _rt)
from .drafts import DraftStore
from .errors import (ApprovalRequired, DraftStateError, FeatureDisabled, NotionError, TargetNotAllowed,
                     WritesDisabled)
from .http import NotionHTTP, normalize_id

_NO_RECURSE = ("child_page", "child_database")


def _limit(n, default=25):
    try:
        n = int(n)
    except (TypeError, ValueError):
        n = default
    return max(1, min(n, 100))


class NotionTools:
    def __init__(self, config=None, http=None, drafts=None, clock=time.time):
        self.cfg = config or NotionConfig()
        self.http = http or NotionHTTP(self.cfg)
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds)

    # ---- guards ----
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("Notion integration is disabled (opt-in: enabled=True)")

    def _rid(self, value):
        self._enabled()
        try:
            nid = normalize_id(value)
        except ValueError:
            raise NotionError("invalid id") from None
        allowed = self.cfg.read_allowed_ids
        if allowed and nid not in {normalize_id(a) for a in allowed}:
            raise TargetNotAllowed("id is not on the read allow-list")
        return nid

    def _wid(self, value):
        """Normalize a WRITE target id and require it on write_allowed_ids."""
        self._enabled()
        try:
            nid = normalize_id(value)
        except ValueError:
            raise NotionError("invalid id") from None
        if nid not in {normalize_id(a) for a in self.cfg.write_allowed_ids}:
            raise TargetNotAllowed("target is not on the write allow-list")
        return nid

    # ---- reads ----
    def search(self, query="", kind=None, limit=25, cursor=None):
        self._enabled()
        body = {"page_size": _limit(limit), "sort": {"direction": "descending", "timestamp": "last_edited_time"}}
        if query:
            body["query"] = str(query)[:500]
        if kind in ("page", "database"):
            body["filter"] = {"property": "object", "value": kind}
        elif kind is not None:
            raise ValueError("kind must be 'page' or 'database'")
        if cursor:
            body["start_cursor"] = str(cursor)
        out = self.http.request("POST", "/v1/search", body=body)
        res = [database_summary(r) if r.get("object") == "database" else page_summary(r)
               for r in out.get("results") or []]
        return wrap("notion:search", results=res, next_cursor=out.get("next_cursor") if out.get("has_more") else None)

    def get_page(self, page_id):
        pid = self._rid(page_id)
        pg = self.http.request("GET", "/v1/pages/" + pid)
        return wrap("notion:page", page=page_summary(pg), properties=page_properties(pg))

    def get_database(self, database_id):
        did = self._rid(database_id)
        return wrap("notion:database", database=database_summary(self.http.request("GET", "/v1/databases/" + did)))

    def read_page(self, page_id, max_chars=None):
        """Page properties + block content rendered as text (nested blocks up to max_depth)."""
        pid = self._rid(page_id)
        pg = self.http.request("GET", "/v1/pages/" + pid)
        budget = [self.cfg.max_blocks]
        fetched = [0]

        def children(parent_id):
            res, _cur = self.http.paginate("GET", "/v1/blocks/%s/children" % parent_id, {"page_size": 100},
                                           limit=max(0, self.cfg.max_blocks - fetched[0]))
            fetched[0] += len(res)
            return res

        def children_of(b):
            if b.get("type") in _NO_RECURSE or fetched[0] >= self.cfg.max_blocks:
                return None
            return children(normalize_id(b.get("id")))

        top = children(pid)
        text = blocks_to_text(top, children_of, max_depth=self.cfg.max_depth, _budget=budget)
        text, cut = truncate(text, _limit_chars(max_chars, self.cfg.max_chars))
        return wrap("notion:page", page=page_summary(pg), properties=page_properties(pg), text=text,
                    truncated=cut or budget[0] <= 0)

    def query_database(self, database_id, filter=None, sorts=None, limit=25, cursor=None):
        did = self._rid(database_id)
        body = {"page_size": _limit(limit)}
        if filter is not None:
            if not isinstance(filter, dict):
                raise ValueError("filter must be an object")
            body["filter"] = filter
        if sorts is not None:
            if not isinstance(sorts, list):
                raise ValueError("sorts must be a list")
            body["sorts"] = sorts
        if cursor:
            body["start_cursor"] = str(cursor)
        out = self.http.request("POST", "/v1/databases/%s/query" % did, body=body)
        rows = [dict(page_summary(r), properties=page_properties(r)) for r in out.get("results") or []]
        return wrap("notion:database_query", rows=rows,
                    next_cursor=out.get("next_cursor") if out.get("has_more") else None)

    def list_users(self, limit=100):
        """Optional (enable_users=True). Returns names and types only; e-mail addresses are never returned."""
        self._enabled()
        if self.cfg.enable_users is not True:
            raise FeatureDisabled("user listing is disabled (opt-in: enable_users=True)")
        res, cur = self.http.paginate("GET", "/v1/users", {"page_size": 100}, limit=_limit(limit))
        return wrap("notion:users", users=[{"id": u.get("id"), "name": u.get("name"), "type": u.get("type")}
                                           for u in res[:_limit(limit)]], next_cursor=cur)

    # ---- local drafts (no network) ----
    def _draft(self, kind, payload):
        d = self.drafts.create(kind, payload)
        out = d.preview()
        out["note"] = "Local draft only. Nothing is written to Notion until apply_draft is approved."
        return out

    def draft_create_page(self, parent_id, parent_type, title, text="", properties=None, title_property="Name"):
        pid = self._wid(parent_id)
        if parent_type not in ("page", "database"):
            raise ValueError("parent_type must be 'page' or 'database'")
        if not isinstance(title, str) or not title.strip():
            raise ValueError("title is required")
        props = {}
        if parent_type == "page":
            props["title"] = {"title": _rt(title)}
        else:
            props[str(title_property)] = {"title": _rt(title)}
            if properties:
                props.update(build_properties(properties))
        payload = {"parent": {parent_type + "_id": pid}, "properties": props}
        if text:
            payload["children"] = text_to_blocks(text)
        return self._draft("create_page", payload)

    def draft_append_blocks(self, page_id, text):
        pid = self._wid(page_id)
        blocks = text_to_blocks(text)
        if not blocks:
            raise ValueError("nothing to append")
        return self._draft("append_blocks", {"page_id": pid, "children": blocks})

    def draft_update_properties(self, page_id, properties):
        pid = self._wid(page_id)
        return self._draft("update_properties", {"page_id": pid, "properties": build_properties(properties)})

    def show_draft(self, draft_id):
        return self.drafts.get(draft_id).preview()

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- the only write path ----
    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        d = self.drafts.get(draft_id)
        p = d.payload
        target = (p.get("parent") or {}).get("page_id") or (p.get("parent") or {}).get("database_id") \
            if d.kind == "create_page" else p.get("page_id")
        self._wid(target)       # re-check the write allow-list before any approval is consumed
        action = "apply_" + d.kind
        if d.kind == "create_page":
            call = lambda: self.http.request("POST", "/v1/pages", body=p, write=True)
        elif d.kind == "append_blocks":
            call = lambda: self.http.request("PATCH", "/v1/blocks/%s/children" % p["page_id"],
                                             body={"children": p["children"]}, write=True)
        elif d.kind == "update_properties":
            call = lambda: self.http.request("PATCH", "/v1/pages/" + p["page_id"],
                                             body={"properties": p["properties"]}, write=True)
        else:
            raise DraftStateError("unknown draft kind")
        res = self._perform(d, action, approval, call)
        return {"ok": True, "action": action, "id": res.get("id"), "url": res.get("url")}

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
                raise DraftStateError("outcome of a previous attempt is unknown; check Notion before drafting again")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except NotionError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result


def _limit_chars(v, default):
    try:
        return max(100, min(int(v), default)) if v is not None else default
    except (TypeError, ValueError):
        return default
