"""Linear adapter (GraphQL, https://api.linear.app/graphql). ASSUMPTION: the documents below follow Linear's public
schema as I remember it and are unverified against the live API. Only the fixed documents in DOCS can be sent;
read documents are queries, write documents are mutations (checked in code and in tests)."""
import re

from .errors import BadRequest, DisallowedRequest, NotFound, TasksError
from .http import JsonHttp, map_error
from .model import make_comment, make_task, person, strict_date

HOST, BASE = "api.linear.app", ""
ENDPOINTS = [("POST", re.compile(r"^/graphql$"), "any")]
UUID = re.compile(r"^[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}$")
ISSUE_REF = re.compile(r"^(?:[A-Za-z][A-Za-z0-9]{0,9}-[0-9]{1,9}|[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-"
                       r"[0-9a-fA-F]{4}-[0-9a-fA-F]{12})$")
SLUG = re.compile(r"^[A-Za-z0-9_\-]{1,100}$")
OPEN_FILTER = {"state": {"type": {"nin": ["completed", "canceled"]}}}
_F = ("id identifier title dueDate url createdAt updatedAt state { id name type } assignee { id name } "
      "team { id key } project { id name } labels { nodes { name } }")
_PI = "pageInfo { hasNextPage endCursor }"
_PG = "$first: Int!, $after: String"
# name -> (is_write, document)
DOCS = {
    "viewer": (False, "query Viewer { viewer { id name } }"),
    "my_issues": (False, "query MyIssues(%s, $filter: IssueFilter) { viewer { assignedIssues(first: $first, after: $after, "
                         "filter: $filter) { nodes { %s } %s } } }" % (_PG, _F, _PI)),
    "project_issues": (False, "query ProjectIssues($id: String!, %s, $filter: IssueFilter) { project(id: $id) { "
                              "issues(first: $first, after: $after, filter: $filter) { nodes { %s } %s } } }" % (_PG, _F, _PI)),
    "search_issues": (False, "query SearchIssues(%s, $filter: IssueFilter) { issues(first: $first, after: $after, "
                             "filter: $filter) { nodes { %s } %s } }" % (_PG, _F, _PI)),
    "issue": (False, "query Issue($id: String!) { issue(id: $id) { %s description } }" % _F),
    "comments": (False, "query Comments($id: String!, %s) { issue(id: $id) { comments(first: $first, after: $after) { "
                        "nodes { id body createdAt user { name } } %s } } }" % (_PG, _PI)),
    "projects": (False, "query Projects(%s) { projects(first: $first, after: $after) { nodes { id name url } %s } }" % (_PG, _PI)),
    "states": (False, "query States($id: String!) { team(id: $id) { states { nodes { id name type position } } } }"),
    "issue_create": (True, "mutation IssueCreate($input: IssueCreateInput!) { issueCreate(input: $input) { success "
                           "issue { id url } } }"),
    "issue_update": (True, "mutation IssueUpdate($id: String!, $input: IssueUpdateInput!) { issueUpdate(id: $id, "
                           "input: $input) { success issue { id url } } }"),
    "comment_create": (True, "mutation CommentCreate($input: CommentCreateInput!) { commentCreate(input: $input) { "
                             "success comment { id } } }"),
}
STATE_TYPE_OF = {"backlog": "open", "unstarted": "open", "triage": "open", "started": "in_progress",
                 "completed": "done", "canceled": "canceled"}
ALIASES = {"open": "unstarted", "todo": "unstarted", "backlog": "backlog", "in_progress": "started",
           "done": "completed", "canceled": "canceled"}


def _limited(status, parsed):
    errs = (parsed or {}).get("errors")
    return isinstance(errs, list) and any(
        isinstance(e, dict) and isinstance(e.get("extensions"), dict) and e["extensions"].get("code") == "RATELIMITED"
        for e in errs)


def make_http(cfg, transport=None, **kw):
    def auth(tok):      # personal API keys are sent raw; OAuth access tokens as Bearer
        return {"Authorization": ("Bearer " + tok) if cfg.linear_auth == "oauth" else tok}
    return JsonHttp(cfg, "Linear", HOST, BASE, ENDPOINTS, cfg.token_providers.get("linear"), auth,
                    transport=transport, rate_limit_hook=_limited, reset_header="x-ratelimit-requests-reset", **kw)


def uuid(value):
    v = value.strip() if isinstance(value, str) else ""
    if not UUID.match(v):
        raise ValueError("invalid Linear id (uuid expected)")
    return v.lower()


class LinearProvider:
    name = "linear"

    def __init__(self, cfg, http):
        self.cfg, self.http = cfg, http

    def _gql(self, doc, variables=None, write=False):
        is_write, text = DOCS[doc]
        if is_write != (write is True) or text.split()[0] != ("mutation" if is_write else "query"):
            raise DisallowedRequest("document kind does not match the call")
        out = self.http.request("POST", "/graphql", body={"query": text, "variables": variables or {}}, write=write)
        errs = out.get("errors")
        if errs:
            first = errs[0] if isinstance(errs, list) and errs and isinstance(errs[0], dict) else {}
            ext = first.get("extensions") if isinstance(first.get("extensions"), dict) else {}
            raise map_error(200, ext.get("code"), "Linear GraphQL error: " + self.http._safe(first.get("message") or "failed"))
        data = out.get("data")
        if not isinstance(data, dict):
            raise TasksError("unexpected Linear response")
        return data

    def norm_task(self, r):
        st = r.get("state") if isinstance(r.get("state"), dict) else {}
        a = r.get("assignee") if isinstance(r.get("assignee"), dict) else None
        team = r.get("team") if isinstance(r.get("team"), dict) else {}
        pr = r.get("project") if isinstance(r.get("project"), dict) else None
        labels = ((r.get("labels") or {}).get("nodes") or []) if isinstance(r.get("labels"), dict) else []
        return make_task(
            "linear", r.get("id"), r.get("title"), STATE_TYPE_OF.get(st.get("type"), "unknown"), st.get("name"),
            r.get("description"), person(a.get("id"), a.get("name")) if a else None, r.get("dueDate"),
            [l.get("name") for l in labels if isinstance(l, dict)],
            [{"id": pr.get("id"), "name": pr.get("name")}] if pr else [], r.get("url"), r.get("createdAt"),
            r.get("updatedAt"), r.get("identifier"), [team.get("id"), team.get("key")], self.cfg.max_text_chars)

    def _issues(self, doc, variables, pick, limit, cursor, flt):
        v = dict(variables, first=max(1, min(int(limit), 100)), filter=flt or None)
        if cursor:
            v["after"] = str(cursor)
        conn = pick(self._gql(doc, v))
        if not isinstance(conn, dict):
            raise NotFound("not found")
        pi = conn.get("pageInfo") or {}
        return ([self.norm_task(r) for r in conn.get("nodes") or []],
                pi.get("endCursor") if pi.get("hasNextPage") else None)

    def viewer(self):
        return (self._gql("viewer").get("viewer") or {})

    def my_tasks(self, limit=25, cursor=None):
        return self._issues("my_issues", {}, lambda d: (d.get("viewer") or {}).get("assignedIssues"), limit, cursor, OPEN_FILTER)

    def project_tasks(self, project_id, limit=25, cursor=None, include_done=False):
        pid = project_id if isinstance(project_id, str) and SLUG.match(project_id) else None
        if pid is None:
            raise ValueError("invalid Linear project id")
        return self._issues("project_issues", {"id": pid}, lambda d: (d.get("project") or {}).get("issues"),
                            limit, cursor, None if include_done else OPEN_FILTER)

    def search(self, query, limit=25, cursor=None, include_done=False):
        flt = {} if include_done else dict(OPEN_FILTER)
        flt["title"] = {"containsIgnoreCase": str(query)[:200]}   # title match only (ASSUMPTION: full-text needs another API)
        return self._issues("search_issues", {}, lambda d: d.get("issues"), limit, cursor, flt)

    def get_task(self, task_id):
        if not isinstance(task_id, str) or not ISSUE_REF.match(task_id.strip()):
            raise ValueError("invalid Linear issue id (uuid or ENG-123)")
        r = self._gql("issue", {"id": task_id.strip()}).get("issue")
        if not isinstance(r, dict):
            raise NotFound("issue not found")
        return self.norm_task(r)

    def comments(self, task_id, limit=25, cursor=None):
        if not isinstance(task_id, str) or not ISSUE_REF.match(task_id.strip()):
            raise ValueError("invalid Linear issue id (uuid or ENG-123)")
        v = {"id": task_id.strip(), "first": max(1, min(int(limit), 100))}
        if cursor:
            v["after"] = str(cursor)
        conn = (self._gql("comments", v).get("issue") or {}).get("comments")
        if not isinstance(conn, dict):
            raise NotFound("issue not found")
        pi = conn.get("pageInfo") or {}
        return ([make_comment(r.get("id"), (r.get("user") or {}).get("name"), r.get("body"), r.get("createdAt"),
                              self.cfg.max_text_chars) for r in conn.get("nodes") or []],
                pi.get("endCursor") if pi.get("hasNextPage") else None)

    def projects(self, limit=25, cursor=None):
        v = {"first": max(1, min(int(limit), 100))}
        if cursor:
            v["after"] = str(cursor)
        conn = self._gql("projects", v).get("projects") or {}
        pi = conn.get("pageInfo") or {}
        return ([{"id": r.get("id"), "name": r.get("name"), "url": r.get("url")} for r in conn.get("nodes") or []],
                pi.get("endCursor") if pi.get("hasNextPage") else None)

    def states(self, team_id):
        t = self._gql("states", {"id": team_id}).get("team") or {}
        return [s for s in (t.get("states") or {}).get("nodes") or [] if isinstance(s, dict)]

    def _resolve_state(self, team_id, status):
        states = self.states(team_id)
        want = ALIASES.get(str(status).lower())
        if want:
            pool = sorted((s for s in states if s.get("type") == want), key=lambda s: s.get("position") or 0)
        else:
            pool = [s for s in states if str(s.get("name", "")).lower() == str(status).lower()]
        if not pool:
            names = ", ".join(sorted({str(s.get("name"))[:40] for s in states}))[:300]
            raise BadRequest("no matching workflow state; available: " + names)
        return pool[0]["id"], pool[0].get("name")

    def _assignee(self, v):
        if v is None or str(v).lower() == "none":
            return None
        return self.viewer().get("id") if str(v).lower() == "me" else uuid(v)

    # ---- draft builders ----
    def build_create(self, container, title, notes=None, assignee=None, due=None, labels=(), project_id=None):
        team = uuid(container)
        inp = {"teamId": team, "title": title}
        if notes:
            inp["description"] = notes
        if assignee:
            inp["assigneeId"] = self._assignee(assignee)
        if due:
            inp["dueDate"] = strict_date(due)
        if labels:
            inp["labelIds"] = [uuid(x) for x in labels]
        if project_id:
            inp["projectId"] = uuid(project_id)
        return {"target": team, "scope": [team], "request": {"doc": "issue_create", "variables": {"input": inp}},
                "summary": "create Linear issue %r in team %s" % (title[:80], team)}

    def build_update(self, task, status=None, assignee=False, due=False):
        inp, state_name = {}, None
        if status is not None:
            tid = next((s for s in task["scope"] if UUID.match(s)), None)
            if not tid:
                raise BadRequest("team of the issue is unknown")
            inp["stateId"], state_name = self._resolve_state(tid, status)
        if assignee is not False:
            inp["assigneeId"] = self._assignee(assignee)
        if due is not False:
            inp["dueDate"] = None if due is None else strict_date(due)
        if not inp:
            raise ValueError("nothing to change")
        return {"target": task["id"], "scope": task["scope"],
                "request": {"doc": "issue_update", "variables": {"id": task["id"], "input": inp}},
                "state_name": state_name, "summary": "update Linear issue %s: %s" % (task.get("ref") or task["id"], ", ".join(sorted(inp)))}

    def build_close(self, task):
        return self.build_update(task, status="done")

    def build_comment(self, task, text):
        return {"target": task["id"], "scope": task["scope"],
                "request": {"doc": "comment_create", "variables": {"input": {"issueId": task["id"], "body": text}}},
                "summary": "add comment to Linear issue %s" % (task.get("ref") or task["id"])}

    def apply(self, payload):
        """Execute ONE approved mutation. A GraphQL success flag of false is reported as failure."""
        rq = payload["request"]
        if rq["doc"] not in DOCS or not DOCS[rq["doc"]][0]:
            raise DisallowedRequest("not a write document")
        data = self._gql(rq["doc"], rq["variables"], write=True)
        res = next(iter(data.values()), None) if data else None
        if not isinstance(res, dict) or res.get("success") is not True:
            raise TasksError("Linear did not confirm success")
        obj = res.get("issue") or res.get("comment") or {}
        return obj.get("id"), obj.get("url")
