"""Shared mocked-world helpers. No network: every Box call goes to World.__call__ (fake transport)."""
import hashlib
import json
import os
import atexit
import re
import shutil
import socket
import sys
import tempfile
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_box import (ApprovalGate, BoxConfig, BoxHTTP, BoxTools, BoxWriter, TransportError)  # noqa: E402



def _blocked(*a, **k):
    raise AssertionError("tests must never open a network connection")


socket.socket.connect = _blocked          # any real connection attempt fails the test run
socket.create_connection = _blocked
TOKEN = "FAKE-TEST-TOKEN-abc123XYZ"
LINK = "https://app.box.com/s/fakelinkabc123"
CONTENT = b"hello from the fake box\n"


def ok(obj, status=200, headers=None):
    return status, headers or {}, json.dumps(obj).encode()


def err(status, code="some_code", message="boom", headers=None):
    return status, headers or {}, json.dumps({"type": "error", "status": status, "code": code, "message": message}).encode()


def pc(*pairs):
    return {"total_count": len(pairs), "entries": [{"id": i, "type": "folder", "name": n} for i, n in pairs]}


def item(kind, i, name, parent, parent_name, path, etag="e1", **kw):
    d = {"id": i, "type": kind, "name": name, "etag": etag, "size": 24, "modified_at": "2026-01-01T00:00:00-06:00",
         "item_status": "active", "parent": {"id": parent, "type": "folder", "name": parent_name},
         "path_collection": pc(*path), "sha1": hashlib.sha1(CONTENT).hexdigest()}
    d.update(kw)
    return d


class World:
    """In-memory Box. Folder 10 'Docs' is allow-listed in the default config; folder 20 'Private' is not."""

    def __init__(self):
        root = (("0", "All Files"),)
        self.items = {
            ("folder", "10"): item("folder", "10", "Docs", "0", "All Files", root),
            ("folder", "11"): item("folder", "11", "Sub", "10", "Docs", root + (("10", "Docs"),)),
            ("folder", "12"): item("folder", "12", "Dest", "10", "Docs", root + (("10", "Docs"),)),
            ("folder", "20"): item("folder", "20", "Private", "0", "All Files", root),
            ("file", "100"): item("file", "100", "report.txt", "10", "Docs", root + (("10", "Docs"),)),
            ("file", "101"): item("file", "101", "image.png", "10", "Docs", root + (("10", "Docs"),)),
            ("file", "200"): item("file", "200", "secret.txt", "20", "Private", root + (("20", "Private"),)),
            ("folder", "0"): {"id": "0", "type": "folder", "name": "All Files", "etag": None,
                              "path_collection": pc(), "parent": None},
        }
        self.content = {"100": CONTENT, "101": b"\x89PNG", "200": b"nope"}
        self.calls, self.overrides, self.queue = [], [], []
        self.list_entries, self.search_entries, self.events, self.comments = [], [], [], []
        self.write_response = None

    def writes(self):
        return [c for c in self.calls if c["method"] != "GET"]

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        u = urlsplit(url)
        self.calls.append({"method": method, "url": url, "path": u.path, "host": u.netloc, "q": parse_qs(u.query),
                           "headers": dict(headers), "body": body, "max_bytes": max_bytes})
        if self.queue:
            r = self.queue.pop(0)
            if isinstance(r, Exception):
                raise r
            return r
        for m, rx, resp in self.overrides:
            if m == method and re.search(rx, url):
                r = resp(method, url, headers, body) if callable(resp) else resp
                if isinstance(r, Exception):
                    raise r
                return r
        if u.netloc.endswith("boxcloud.com"):
            fid = u.path.rsplit("/", 1)[-1]
            return 200, {}, self.content[fid][:max_bytes]
        p = u.path
        m = re.match(r"^/2\.0/(files|folders)/(\d+)$", p)
        if m and method == "GET":
            it = self.items.get((m.group(1)[:-1], m.group(2)))
            return ok(it) if it else err(404, "not_found", "Not Found")
        m = re.match(r"^/2\.0/files/(\d+)/content$", p)
        if m and method == "GET":
            return 302, {"Location": "https://dl.boxcloud.com/d/1/%s" % m.group(1)}, b""
        if re.match(r"^/2\.0/folders/\d+/items$", p):
            return ok({"entries": self.list_entries, "next_marker": "MARK2", "limit": 100})
        if p == "/2.0/search":
            return ok({"entries": self.search_entries, "total_count": len(self.search_entries)})
        if p == "/2.0/events":
            return ok({"entries": self.events, "next_stream_position": "999"})
        if p.endswith("/comments"):
            return ok({"entries": self.comments, "total_count": len(self.comments)})
        if method != "GET":
            return self.write_response or ok({"id": "100", "type": "file", "name": "new", "etag": "e2",
                                                "parent": {"id": "10", "name": "Docs"},
                                                "shared_link": {"url": LINK, "access": "collaborators",
                                                                "effective_access": "collaborators"}})
        return err(404, "not_found", "no route in fake: " + p)


def make(world=None, allowed=("10",), writes=False, enabled=True, token=TOKEN, **cfgkw):
    """Return (world, tools, writer-or-None, config, gate, sleeps)."""
    world = world or World()
    sleeps = []
    cfg = BoxConfig(enabled=enabled, writes_enabled=writes, allowed_folder_ids=allowed, **cfgkw)
    http = BoxHTTP(lambda refresh=False: token, transport=world, sleep=sleeps.append, rand=lambda: 0.0)
    tools = BoxTools(http, cfg)
    gate = ApprovalGate()
    return world, tools, BoxWriter(tools, cfg, gate) if writes else None, cfg, gate, sleeps


def approve(gate, draft_result, action="apply"):
    return gate.grant(draft_result["draft_id"], draft_result["payload_sha256"], action)


def tmpdir():
    d = tempfile.mkdtemp(prefix="tara_box_test_")
    atexit.register(shutil.rmtree, d, True)
    return os.path.realpath(d)
