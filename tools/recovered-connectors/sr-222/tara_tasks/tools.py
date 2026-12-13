"""Task tools: read-first (my tasks, project tasks, search, detail, comments, projects, due digest) plus
draft-first, approval-gated writes (create, update status/assignee/due, comment, close)."""
import time

from . import asana as _asana
from . import linear as _linear
from .config import TasksConfig
from .digest import build_digest, local_today
from .drafts import DraftStore
from .errors import (ApprovalRequired, DraftStateError, FeatureDisabled, ProviderNotConfigured, RateLimited,
                     TargetNotAllowed, TasksError, WritesDisabled)
from .model import is_open
from .redact import redact
from .sanitize import clean_line, strip_invisible, wrap

_FACTORY = {"asana": (_asana.make_http, _asana.AsanaProvider), "linear": (_linear.make_http, _linear.LinearProvider)}
_OFF = "none"


def _limit(n, default=25):
    try:
        n = int(n)
    except (TypeError, ValueError):
        n = default
    return max(1, min(n, 100))


def _cursor(c):
    if c is None or c == "":
        return None
    if not isinstance(c, str) or len(c) > 500 or strip_invisible(c) != c:
        raise ValueError("invalid cursor")
    return c


class TaskTools:
    def __init__(self, config=None, providers=None, drafts=None, clock=time.time, transports=None, sleep=time.sleep):
        """providers: optional {name: adapter} (tests); transports: optional {name: fake transport}."""
        self.cfg = config or TasksConfig()
        self._clock, self._sleep = clock, sleep
        self._providers = dict(providers or {})
        self._transports = dict(transports or {})
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds)

    # ---- guards ----
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("Tasks integration is disabled (opt-in: enabled=True)")

    def _provider(self, name):
        self._enabled()
        if name not in _FACTORY or name not in self.cfg.providers:
            raise FeatureDisabled("provider %r is not enabled" % (name if isinstance(name, str) else "?"))
        if name not in self._providers:
            if not callable(self.cfg.token_providers.get(name)):
                raise ProviderNotConfigured("no token provider for " + name)
            mk, cls = _FACTORY[name]
            self._providers[name] = cls(self.cfg, mk(self.cfg, transport=self._transports.get(name), clock=self._clock, sleep=self._sleep))
        return self._providers[name]

    def _allow(self, name, kind):
        c = self.cfg
        return {("asana", "read"): c.read_allow_asana_projects, ("linear", "read"): c.read_allow_linear_teams,
                ("asana", "write"): c.write_allow_asana_projects, ("linear", "write"): c.write_allow_linear_teams}[(name, kind)]

    def _read_ok(self, name, task):
        allow = self._allow(name, "read")
        return not allow or bool(set(task.get("scope") or ()) & set(allow))

    def _wallow(self, name, scope):
        if not (set(str(s).lower() if name == "linear" else str(s) for s in scope or ()) & set(self._allow(name, "write"))):
            raise TargetNotAllowed("target is not on the write allow-list")

    def _filter(self, name, tasks):
        return [t for t in tasks if self._read_ok(name, t)]

    # ---- reads ----
    def info(self):
        self._enabled()
        return {"enabled": True, "writes_enabled": self.cfg.writes_enabled, "providers": sorted(self.cfg.providers),
                "configured": sorted(p for p in self.cfg.providers if callable(self.cfg.token_providers.get(p)))}

    def my_tasks(self, provider, limit=25, cursor=None):
        tasks, nxt = self._provider(provider).my_tasks(_limit(limit), _cursor(cursor))
        return wrap(provider + ":my_tasks", tasks=self._filter(provider, tasks), next_cursor=nxt)

    def project_tasks(self, provider, project_id, include_done=False, limit=25, cursor=None):
        allow = self._allow(provider, "read")
        if provider == "asana" and allow and str(project_id) not in allow:
            raise TargetNotAllowed("project is not on the read allow-list")
        tasks, nxt = self._provider(provider).project_tasks(project_id, _limit(limit), _cursor(cursor), include_done is True)
        return wrap(provider + ":project_tasks", tasks=self._filter(provider, tasks), next_cursor=nxt)

    def search(self, provider, query, include_done=False, limit=25, cursor=None):
        if not isinstance(query, str) or not query.strip():
            raise ValueError("query is required")
        tasks, nxt = self._provider(provider).search(query.strip(), _limit(limit), _cursor(cursor), include_done is True)
        return wrap(provider + ":search", tasks=self._filter(provider, tasks), next_cursor=nxt)

    def get_task(self, provider, task_id):
        t = self._provider(provider).get_task(task_id)
        if not self._read_ok(provider, t):
            raise TargetNotAllowed("task is outside the read allow-list")
        return wrap(provider + ":task", task=t)

    def comments(self, provider, task_id, limit=25, cursor=None):
        p = self._provider(provider)
        if self._allow(provider, "read") and not self._read_ok(provider, p.get_task(task_id)):
            raise TargetNotAllowed("task is outside the read allow-list")
        out, nxt = p.comments(task_id, _limit(limit), _cursor(cursor))
        return wrap(provider + ":comments", comments=out, next_cursor=nxt)

    def projects(self, provider, limit=25, cursor=None):
        out, nxt = self._provider(provider).projects(_limit(limit), _cursor(cursor))
        return wrap(provider + ":projects", projects=out, next_cursor=nxt)

    def due_digest(self, providers=None, include_overdue=True):
        """Open tasks assigned to me that are due today (and overdue). One provider failing (e.g. rate limit)
        does not hide the other: the error is reported in the digest."""
        self._enabled()
        names = [p for p in (providers or sorted(self.cfg.providers)) if p in _FACTORY]
        tasks, errors, truncated = [], [], False
        for name in names:
            try:
                prov, cur, pages, got = self._provider(name), None, 0, []
                while True:
                    page, cur = prov.my_tasks(100, cur)
                    got.extend(self._filter(name, page))
                    pages += 1
                    if not cur:
                        break
                    if len(got) >= self.cfg.max_items or pages >= self.cfg.max_pages:
                        truncated = True
                        break
                tasks.extend(got)
            except TasksError as e:
                err = {"provider": name, "error": e.code, "message": redact(str(e))[:200]}
                if isinstance(e, RateLimited) and e.retry_after is not None:
                    err["retry_after"] = e.retry_after
                errors.append(err)
        d = build_digest(tasks, local_today(self._clock, self.cfg.utc_offset_minutes), include_overdue is True,
                         errors, truncated)
        return wrap("tasks:digest", **d)

    # ---- local drafts (reads only, never writes) ----
    def _text(self, value, what, limit, required=True):
        if value is None or value == "":
            if required:
                raise ValueError(what + " is required")
            return None
        if not isinstance(value, str):
            raise ValueError(what + " must be text")
        v = strip_invisible(value).strip()
        if required and not v:
            raise ValueError(what + " is required")
        if len(v) > limit:
            raise ValueError("%s is too long (max %d characters)" % (what, limit))
        return v

    def _draft(self, provider, op, built, before=None):
        payload = {"provider": provider, "op": op, "target": built["target"], "scope": built["scope"],
                   "summary": built["summary"], "request": built["request"], "before": before}
        if built.get("state_name"):
            payload["state_name"] = built["state_name"]
        out = self.drafts.create(op, payload).preview()
        out["note"] = "Local draft only. Nothing is sent to %s until apply_draft is approved." % provider
        return out

    def _existing(self, provider, task_id):
        t = self._provider(provider).get_task(task_id)
        if not self._read_ok(provider, t):
            raise TargetNotAllowed("task is outside the read allow-list")
        self._wallow(provider, t["scope"])
        before = {k: t.get(k) for k in ("id", "ref", "title", "status", "status_name", "assignee", "due", "url")}
        return t, before

    def draft_create_task(self, provider, container, title, notes=None, assignee=None, due=None, labels=(),
                          project_id=None):
        """container: Asana project gid / Linear team uuid. labels: Asana tag gids / Linear label uuids."""
        p = self._provider(provider)
        title = self._text(title, "title", 500)
        notes = self._text(notes, "notes", self.cfg.max_comment_chars, required=False)
        if not isinstance(labels, (list, tuple)) or len(labels) > 20:
            raise ValueError("labels must be a short list of ids")
        if due is not None and str(due).lower() == _OFF:
            due = None
        built = p.build_create(container, title, notes, None if assignee in (None, "", _OFF) else assignee, due,
                               list(labels), project_id)
        self._wallow(provider, built["scope"])
        return self._draft(provider, "create_task", built)

    def draft_update_task(self, provider, task_id, status=None, assignee=None, due=None):
        """assignee / due: omit = unchanged; 'none' = clear. status: open|in_progress|done|canceled or a Linear state name."""
        if status is None and assignee is None and due is None:
            raise ValueError("nothing to change")
        t, before = self._existing(provider, task_id)
        a = False if assignee is None else (None if str(assignee).lower() == _OFF else assignee)
        d = False if due is None else (None if str(due).lower() == _OFF else due)
        if status is not None and (not isinstance(status, str) or not status.strip() or len(status) > 80):
            raise ValueError("invalid status")
        built = self._provider(provider).build_update(t, status.strip() if status else None, a, d)
        return self._draft(provider, "update_task", built, before)

    def draft_add_comment(self, provider, task_id, text):
        t, before = self._existing(provider, task_id)
        text = self._text(text, "comment", self.cfg.max_comment_chars)
        return self._draft(provider, "add_comment", self._provider(provider).build_comment(t, text), before)

    def draft_close_task(self, provider, task_id):
        t, before = self._existing(provider, task_id)
        if not is_open(t):
            raise ValueError("task is already closed")
        return self._draft(provider, "close_task", self._provider(provider).build_close(t), before)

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
        if not d.intact():
            raise DraftStateError("draft content changed after creation; refusing")
        p = d.payload
        prov = self._provider(p["provider"])
        self._wallow(p["provider"], p["scope"])     # re-check before any approval is consumed
        action = "apply_" + d.kind
        res = self._perform(d, action, approval, lambda: prov.apply(p))
        return {"ok": True, "action": action, "provider": p["provider"], "id": res[0], "url": res[1]}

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
                raise DraftStateError("outcome of a previous attempt is unknown; check the provider before drafting again")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except TasksError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result
