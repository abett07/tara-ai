#!/usr/bin/env python3
"""Native shared search and browser fixture acceptance on disposable data."""
import argparse
import contextlib
import hashlib
import http.server
import importlib.util
import socket
import urllib.parse
import sys
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import threading
import time

parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
parser.add_argument("--live-search", action="store_true", help="also query the running SearXNG instance with a nonprivate fixture query")
args = parser.parse_args()
binary, out = args.binary.resolve(), args.out.resolve()
out.mkdir(parents=True, exist_ok=False)
db = out / "synthetic.sqlite3"
requests = []
key = "synthetic-local-fixture-not-a-credential"

def sql(query, params=(), write=False):
    with contextlib.closing(sqlite3.connect(db)) as conn:
        result = conn.execute(query, params).fetchall()
        if write:
            conn.commit()
        return result

def inspect(sock, *params):
    result = subprocess.run(["rune", "inspect", *params, "--socket", str(sock)],
                            capture_output=True, text=True, check=True, timeout=15)
    return json.loads(result.stdout) if result.stdout.strip() else None

def until(check, seconds=30):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        try:
            result = check()
            if result:
                return result
        except (sqlite3.OperationalError, subprocess.CalledProcessError):
            pass
        time.sleep(.15)
    raise AssertionError(f"Timed out: {check}")

def graph(root):
    yield root
    for child in root.get("children", []):
        yield from graph(child)

def click(sock, widget):
    for _ in range(5):
        tree = inspect(sock, "tree")
        assert widget in {n.get("key") for n in graph(tree["tree"]["accessibility"])}, widget
        try:
            action = inspect(sock, "action", "--revision", str(tree["revision"]), "--key", widget, "click")
        except subprocess.CalledProcessError as e:
            if "revision" not in (e.stderr + e.stdout).lower():
                raise
            continue
        assert action["dispatched"], action
        return
    raise AssertionError(f"unstable revision for {widget}")

def draft(sock,command):
    inspect(sock,"input",json.dumps([{"focus_key":"message-input"},{"t":.15,"type":"type","text":command}]))
    click(sock,"send")
def submit(sock,command):
    previous=sql("SELECT COALESCE(MAX(id),0) FROM agent_runs")[0][0]
    draft(sock,command)
    return until(lambda:sql("SELECT id FROM agent_runs WHERE id>? ORDER BY id LIMIT 1",(previous,)))[0][0]
def status(id, expected):
    return until(lambda: (r if (r := sql("SELECT status,result FROM agent_runs WHERE id=?", (id,))) and r[0][0] == expected else None))[0]

@contextlib.contextmanager
def app(label, base=None):
    env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR"}}
    env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
    if base:
        env.update(STILLROOM_API_BASE_URL=base, STILLROOM_API_KEY=key)
    with tempfile.TemporaryDirectory(prefix="tara-qa-") as run, (out / f"{label}.log").open("w") as log:
        sock = Path(run) / "rune.sock"
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "180", "--size", "1280x900", "--scale", "1"],
                                env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            until(lambda: sock.exists() and inspect(sock, "hello"), 65)
            yield sock
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

root=Path(__file__).resolve().parent.parent
spec=importlib.util.spec_from_file_location("search_bridge",root/"scripts/search-mcp.py")
bridge=importlib.util.module_from_spec(spec)
spec.loader.exec_module(bridge)
class FixtureUpstream(http.server.BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def do_GET(self):
        parsed=urllib.parse.urlsplit(self.path)
        args=urllib.parse.parse_qs(parsed.query)
        assert parsed.path=="/search" and args["format"]==["json"]
        requests.append(args["q"][0])
        data=json.dumps({"results":[
          {"title":"Rust Engineer","url":"https://jobs.lever.co/synthetic/fixture","content":"Synthetic vacancy"},
          {"title":"duplicate","url":"https://jobs.lever.co/synthetic/fixture","content":"duplicate"},
          {"title":"Private target","url":"http://127.0.0.1:22","content":"not allowed"},
          {"title":"Company research","url":"https://example.com/company","content":"Synthetic company"}
        ],"unresponsive_engines":[]}).encode()
        self.send_response(200);self.send_header("Content-Type","application/json");self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
def start(server):
    worker=threading.Thread(target=server.serve_forever,daemon=True)
    worker.start()
    return worker
def reachable(port):
    try:
        with socket.create_connection(("127.0.0.1",port),timeout=0.3):return True
    except OSError:return False
def completed(rid):
    def get():
        rows=sql("SELECT status,result,error FROM agent_runs WHERE id=?",(rid,))
        if rows and rows[0][0] in ("completed","failed","unknown","cancelled"):
            assert rows[0][0]=="completed",rows[0]
            return json.loads(rows[0][1])
    return until(get,35)
print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
assert not reachable(8766) and not reachable(8767), "QA requires unused local bridge ports; stop other bridge instances yourself"
with http.server.HTTPServer(("127.0.0.1",0),FixtureUpstream) as upstream, http.server.HTTPServer(("127.0.0.1",8766),bridge.Handler) as search:
    live_source=bridge.SOURCE
    bridge.SOURCE=f"http://127.0.0.1:{upstream.server_port}/search"
    a,b=start(upstream),start(search)
    with (out/"browser-bridge.log").open("w") as browser_log:
        browser=subprocess.Popen(["node",str(root/"tools/browser/server.mjs")],stdout=browser_log,stderr=browser_log,env={k:v for k,v in os.environ.items() if k in {"PATH","HOME","LANG","LC_ALL"}})
        try:
            until(lambda:reachable(8767),10)
            with app("search-browser") as sock:
                denied=submit(sock,"/jobs search denied fixture")
                assert status(denied,"awaiting")[1] is None and not requests
                click(sock,f"run-{denied}-deny")
                status(denied,"denied")
                assert not requests
                rid=submit(sock,"/jobs search Rust engineer")
                assert status(rid,"awaiting")[1] is None and not requests
                click(sock,f"run-{rid}-approve")
                result=completed(rid)["structuredContent"]
                assert result["mode"]=="jobs" and result["query"]=="Rust engineer"
                assert len(result["results"])==1 and requests==[result["effective_query"]]
                assert "site:jobs.lever.co" in requests[0]
                until(lambda:f"search-board-{rid}-0" in {n.get("key") for n in graph(inspect(sock,"tree")["tree"]["accessibility"])})
                click(sock,f"search-board-{rid}-0")
                # Separate board retrieval is only prepared in the chat draft.
                assert sql("SELECT count(*) FROM agent_runs")==[(2,)]
                assert until(lambda:sql("SELECT draft FROM chats WHERE bot_id=0")==[("/jobs lever synthetic",)])
                click(sock,"new-chat")
                until(lambda:sql("SELECT count(*) FROM chats")==[(2,)])
                scout=submit(sock,"/scout search synthetic business")
                click(sock,f"run-{scout}-approve")
                found=completed(scout)["structuredContent"]
                assert found["mode"]=="scout" and len(found["results"])==2
                assert requests[-1]=="synthetic business"
                print("PASS native search denial, approved scoped job and Scout results, dedup and board proposal handoff",flush=True)
                fixture=submit(sock,"/browser fixture")
                assert status(fixture,"awaiting")[1] is None
                click(sock,f"run-{fixture}-approve")
                evidence=completed(fixture)["structuredContent"]
                assert evidence["fixture"]=="job-application-v1" and evidence["missing_before"] is True
                assert evidence["receipt"]=="fixture-validation-only" and evidence["external_submission"] is False
                assert [f["kind"] for f in evidence["fields"]]==["text","select","checkbox"]
                print("PASS native reviewed Playwright fixture detection, filling and local receipt",flush=True)
                if args.live_search:
                    bridge.SOURCE=live_source
                    live=submit(sock,"/search-web Rust programming language official documentation")
                    click(sock,f"run-{live}-approve")
                    actual=completed(live)["structuredContent"]
                    assert actual["source"]=="local SearXNG" and actual["results"]
                    print("PASS live SearXNG through native approval; result count",len(actual["results"]),flush=True)
            with app("restart") as sock:
                assert completed(rid)["structuredContent"]==result
                assert completed(fixture)["structuredContent"]==evidence
                assert status(denied,"denied")[1] is None
                bridge.SOURCE=f"http://127.0.0.1:{upstream.server_port}/search"
                before=len(requests)
                repeat=submit(sock,"/jobs search Rust engineer")
                assert status(repeat,"awaiting")[1] is None and len(requests)==before
                click(sock,f"run-{repeat}-approve")
                cached=completed(repeat)
                assert cached["structuredContent"]==result
                assert cached["tara_cache"]["origin_run"]==rid and len(requests)==before
                fresh=submit(sock,"/jobs refresh Rust engineer")
                click(sock,f"run-{fresh}-approve")
                assert completed(fresh)["structuredContent"]["query"]=="Rust engineer"
                assert len(requests)==before+1 and "tara_cache" not in completed(fresh)
                assert sql("SELECT origin_run FROM job_search_cache")==[(fresh,)]
                print("PASS approved durable six-hour job cache, zero upstream on reuse, explicit fresh search",flush=True)
            print("PASS durable results and denial across restart",flush=True)
        finally:
            browser.terminate()
            try:browser.wait(timeout=5)
            except subprocess.TimeoutExpired:browser.kill();browser.wait(timeout=5)
            search.shutdown();upstream.shutdown();a.join(timeout=5);b.join(timeout=5)
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
print("PASS database integrity; no model credentials or external application actions",flush=True)
