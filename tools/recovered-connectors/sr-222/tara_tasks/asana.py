"""Asana adapter (REST API 1.0, https://app.asana.com/api/1.0). ASSUMPTION: field names follow the public docs
and are unverified against the live API. Read-first; writes are built as request dicts for local drafts and
only executed by apply() after the approval gate in tools.py."""
import re

from .errors import BadRequest, TasksError
from .http import JsonHttp
from .model import make_comment, make_task, person, strict_date

HOST, BASE = "app.asana.com", "/api/1.0"
_G = r"([0-9]{1,24})"
ENDPOINTS = [
    ("GET", re.compile(r"^/users/me$"), "read"),
    ("GET", re.compile(r"^/projects$"), "read"),
    ("GET", re.compile(r"^/projects/" + _G + "$"), "read"),
    ("GET", re.compile(r"^/projects/" + _G + "/tasks$"), "read"),
    ("GET", re.compile(r"^/tasks$"), "read"),
    ("GET", re.compile(r"^/tasks/" + _G + "$"), "read"),
    ("GET", re.compile(r"^/tasks/" + _G + "/stories$"), "read"),
    ("GET", re.compile(r"^/workspaces/" + _G + "/tasks/search$"), "read"),
    ("POST", re.compile(r"^/tasks$"), "write"),
    ("PUT", re.compile(r"^/tasks/" + _G + "$"), "write"),
    ("POST", re.compile(r"^/tasks/" + _G + "/stories$"), "write"),
]
TASK_FIELDS = ("name,notes,completed,completed_at,due_on,due_at,assignee.gid,assignee.name,projects.gid,"
               "projects.name,tags.name,permalink_url,created_at,modified_at")
STATUS_WORDS = ("open", "done")


def gid(value):
    v = str(value).strip() if isinstance(value, (str, int)) and not isinstance(value, bool) else ""
    if not re.match(r"^[0-9]{1,24}$", v):
        raise ValueError("invalid Asana gid (digits only)")
    return v


def make_http(cfg, transport=None, **kw):
    return JsonHttp(cfg, "Asana", HOST, BASE, ENDPOINTS, cfg.token_providers.get("asana"),
                    lambda tok: {"Authorization": "Bearer " + tok}, transport=transport, **kw)


class AsanaProvider:
    name = "asana"

    def __init__(self, cfg, http):
        self.cfg, self.http = cfg, http

    # ---- normalization ----
    def norm_task(self, r):
        projects = [{"id": p.get("gid"), "name": p.get("name")} for p in r.get("projects") or [] if isinstance(p, dict)]
        a = r.get("assignee") if isinstance(r.get("assignee"), dict) else None
        return make_task(
            "asana", r.get("gid"), r.get("name"), "done" if r.get("completed") is True else "open",
            "completed" if r.get("completed") is True else "incomplete", r.get("notes"),
            person(a.get("gid"), a.get("name")) if a else None, r.get("due_on") or r.get("due_at"),
            [t.get("name") for t in r.get("tags") or [] if isinstance(t, dict)], projects,
            r.get("permalink_url"), r.get("created_at"), r.get("modified_at"), None,
            [p["id"] for p in projects], self.cfg.max_text_chars)

    # ---- reads ----
    def _page(self, path, params, limit, cursor):
        p = dict(params, limit=max(1, min(int(limit), 100)))
        if cursor:
            p["offset"] = str(cursor)
        out = self.http.request("GET", path, params=p)
        data = out.get("data")
        if not isinstance(data, list):
            raise TasksError("unexpected Asana response")
        nxt = out.get("next_page")
        return data, (nxt.get("offset") if isinstance(nxt, dict) else None)

    def viewer(self):
        out = self.http.request("GET", "/users/me", params={"opt_fields": "name,workspaces.gid,workspaces.name"})
        d = out.get("data") or {}
        return {"id": d.get("gid"), "name": d.get("name"), "workspaces": d.get("workspaces") or []}

    def workspace(self):
        if self.cfg.asana_workspace:
            return gid(self.cfg.asana_workspace)
        ws = self.viewer()["workspaces"]
        if len(ws) != 1:
            raise BadRequest("several Asana workspaces: set asana_workspace in the config")
        return gid(ws[0].get("gid"))

    def my_tasks(self, limit=25, cursor=None):
        data, nxt = self._page("/tasks", {"assignee": "me", "workspace": self.workspace(),
                                          "completed_since": "now", "opt_fields": TASK_FIELDS}, limit, cursor)
        return [self.norm_task(r) for r in data], nxt

    def project_tasks(self, project_id, limit=25, cursor=None, include_done=False):
        p = {"opt_fields": TASK_FIELDS}
        if not include_done:
            p["completed_since"] = "now"
        data, nxt = self._page("/projects/%s/tasks" % gid(project_id), p, limit, cursor)
        return [self.norm_task(r) for r in data], nxt

    def search(self, query, limit=25, cursor=None, include_done=False):
        """Workspace search (an Asana premium feature: a 402/403 surfaces as access_denied). No paging."""
        p = {"text": str(query)[:500], "opt_fields": TASK_FIELDS, "sort_by": "modified_at",
             "limit": max(1, min(int(limit), 100))}
        if not include_done:
            p["completed"] = "false"
        out = self.http.request("GET", "/workspaces/%s/tasks/search" % self.workspace(), params=p)
        return [self.norm_task(r) for r in out.get("data") or []], None

    def get_task(self, task_id):
        out = self.http.request("GET", "/tasks/" + gid(task_id), params={"opt_fields": TASK_FIELDS})
        return self.norm_task(out.get("data") or {})

    def comments(self, task_id, limit=25, cursor=None):
        data, nxt = self._page("/tasks/%s/stories" % gid(task_id),
                               {"opt_fields": "created_at,created_by.name,resource_subtype,text"}, limit, cursor)
        out = [make_comment(r.get("gid"), (r.get("created_by") or {}).get("name"), r.get("text"),
                            r.get("created_at"), self.cfg.max_text_chars)
               for r in data if r.get("resource_subtype") == "comment_added"]
        return out, nxt

    def projects(self, limit=25, cursor=None):
        data, nxt = self._page("/projects", {"workspace": self.workspace(), "archived": "false",
                                             "opt_fields": "name,permalink_url"}, limit, cursor)
        return [{"id": r.get("gid"), "name": r.get("name"), "url": r.get("permalink_url")} for r in data], nxt

    # ---- draft builders (no network writes; at most reads) ----
    def _assignee(self, v):
        if v is None or str(v).lower() == "none":
            return None
        return "me" if str(v).lower() == "me" else gid(v)

    def build_create(self, container, title, notes=None, assignee=None, due=None, labels=(), project_id=None):
        pg = gid(container)
        data = {"name": title, "projects": [pg]}
        if notes:
            data["notes"] = notes
        if assignee:
            data["assignee"] = self._assignee(assignee)
        if due:
            data["due_on"] = strict_date(due)
        if labels:
            data["tags"] = [gid(x) for x in labels]
        return {"target": pg, "scope": [pg], "request": {"method": "POST", "path": "/tasks", "body": {"data": data}},
                "summary": "create Asana task %r in project %s" % (title[:80], pg)}

    def build_update(self, task, status=None, assignee=False, due=False):
        """assignee/due: False = leave unchanged; None = clear; value = set."""
        data = {}
        if status is not None:
            if status not in STATUS_WORDS:
                raise BadRequest("Asana supports status 'open' or 'done' only (section moves are not supported)")
            data["completed"] = status == "done"
        if assignee is not False:
            data["assignee"] = self._assignee(assignee)
        if due is not False:
            data["due_on"] = None if due is None else strict_date(due)
        if not data:
            raise ValueError("nothing to change")
        return {"target": task["id"], "scope": task["scope"],
                "request": {"method": "PUT", "path": "/tasks/" + gid(task["id"]), "body": {"data": data}},
                "summary": "update Asana task %s: %s" % (task["id"], ", ".join(sorted(data)))}

    def build_close(self, task):
        return self.build_update(task, status="done")

    def build_comment(self, task, text):
        return {"target": task["id"], "scope": task["scope"],
                "request": {"method": "POST", "path": "/tasks/%s/stories" % gid(task["id"]),
                            "body": {"data": {"text": text}}},
                "summary": "add comment to Asana task %s" % task["id"]}

    def apply(self, payload):
        """Execute ONE approved request (allow-listed by path). Returns (id, url)."""
        rq = payload["request"]
        out = self.http.request(rq["method"], rq["path"], body=rq["body"], write=True)
        d = out.get("data") or {}
        return d.get("gid"), d.get("permalink_url")
