"""Test helpers: fake transports (no network) and fixtures. All tokens here are FAKE."""
import calendar
import json
import socket
from urllib.parse import parse_qs, urlsplit

from tara_tasks import ApprovalGate, TaskTools, TasksConfig



def _no_network(*args, **kwargs):
    raise AssertionError("tests must never touch the network")


socket.socket.connect = _no_network          # global guard: every test runs offline
socket.create_connection = _no_network

ASANA_TOKEN = "2/1200000000000001/1200000000000002:fakefakefakefake0123456789abcd"
LINEAR_KEY = "lin_api_FAKEFAKEFAKE0123456789"
TEAM = "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee"
ISSUE = "11111111-2222-3333-4444-555555555555"
USER = "99999999-8888-7777-6666-555555555555"
S_TODO, S_DOING, S_DONE = ("00000000-0000-0000-0000-00000000000%d" % i for i in (1, 2, 3))


class Clock:
    """2026-12-13 18:00 UTC (12:00 in UTC-6)."""

    def __init__(self):
        self.t = calendar.timegm((2026, 12, 13, 18, 0, 0))

    def __call__(self):
        return self.t


class Sleeper:
    def __init__(self):
        self.calls = []

    def __call__(self, s):
        self.calls.append(s)


class FakeTransport:
    """script: list of (status, headers, body) / Exception / callable(call) consumed in order, or
    router: callable(call) -> (status, headers, body). body may be dict (JSON-encoded) or bytes."""

    def __init__(self, script=(), router=None):
        self.script, self.router, self.calls = list(script), router, []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        u = urlsplit(url)
        call = {"method": method, "url": url, "host": u.netloc, "path": u.path,
                "query": {k: v[0] for k, v in parse_qs(u.query).items()}, "headers": headers,
                "body": json.loads(body) if body else None}
        self.calls.append(call)
        if self.router:
            item = self.router(call)
        else:
            if not self.script:
                raise AssertionError("unexpected request %s %s" % (method, url))
            item = self.script.pop(0)
        if isinstance(item, Exception):
            raise item
        if callable(item):
            item = item(call)
        status, hdrs, data = item
        if not isinstance(data, (bytes, bytearray)):
            data = json.dumps(data).encode("utf-8")
        return status, hdrs, data


def ok(data, status=200, headers=None):
    return (status, headers or {}, data)


def asana_ok(data, next_offset=None):
    return ok({"data": data, "next_page": {"offset": next_offset} if next_offset else None})


def a_task(gid="1001", name="Write report", completed=False, due="2026-12-13", project="555", assignee=True, notes="n"):
    return {"gid": gid, "name": name, "notes": notes, "completed": completed, "due_on": due,
            "assignee": {"gid": "11", "name": "Abett"} if assignee else None,
            "projects": [{"gid": project, "name": "Ops"}], "tags": [{"name": "urgent"}],
            "permalink_url": "https://app.asana.com/0/%s/%s" % (project, gid)}


def l_issue(iid=ISSUE, ref="ENG-1", title="Fix login", state=("Todo", "unstarted"), due="2026-12-13", team=TEAM):
    return {"id": iid, "identifier": ref, "title": title, "dueDate": due, "url": "https://linear.app/x/issue/" + ref,
            "createdAt": "2026-12-01T00:00:00Z", "updatedAt": "2026-12-02T00:00:00Z",
            "state": {"id": S_TODO, "name": state[0], "type": state[1]}, "assignee": {"id": USER, "name": "Abett"},
            "team": {"id": team, "key": "ENG"}, "project": None, "labels": {"nodes": [{"name": "bug"}]},
            "description": "d"}


def gql_ok(data):
    return ok({"data": data})


def op_name(call):
    return call["body"]["query"].split()[1].split("(")[0]


STATES = [{"id": S_TODO, "name": "Todo", "type": "unstarted", "position": 1},
          {"id": S_DOING, "name": "In Progress", "type": "started", "position": 2},
          {"id": S_DONE, "name": "Done", "type": "completed", "position": 3}]


def linear_router(routes):
    """routes: {operation name: response tuple | callable(call)}; unknown operations fail the test."""
    def router(call):
        name = op_name(call)
        if name not in routes:
            raise AssertionError("unexpected Linear operation " + name)
        return routes[name]
    return router


def make_tools(asana=None, linear=None, writes=False, approver=None, clock=None, **cfg):
    """Returns (tools, asana_transport, linear_transport, sleeper, gate)."""
    clock, gate, sl = clock or Clock(), ApprovalGate(clock=clock or Clock()), Sleeper()
    gate = ApprovalGate(clock=clock)
    kw = dict(enabled=True, writes_enabled=writes, approver=approver if approver is not None else gate,
              token_providers={"asana": lambda: ASANA_TOKEN, "linear": lambda: LINEAR_KEY},
              base_delay=0, max_retries=2, utc_offset_minutes=-360)
    kw.update(cfg)
    at, lt = asana or FakeTransport(), linear or FakeTransport()
    tools = TaskTools(TasksConfig(**kw), clock=clock, transports={"asana": at, "linear": lt}, sleep=sl)
    return tools, at, lt, sl, gate
