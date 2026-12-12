#!/usr/bin/env python3
"""Native reviewed model suggestions and definition-bound MCP, synthetic loopback only."""
import argparse
import contextlib
import hashlib
import http.server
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

def until(check, seconds=12):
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



definition={"name":"echo","description":"Synthetic echo","inputSchema":{"type":"object","properties":{"text":{"type":"string"}},"required":["text"]}}
mcp_requests=[]
model_requests=[]
changed=False
class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self,*_):pass
    def do_POST(self):
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        if self.path=="/v1/chat/completions":
            assert self.headers["Authorization"]=="Bearer "+key
            assert "tools" not in body
            model_requests.append(body)
            prompt=body["messages"][-1]["content"]
            assert "REVIEW-ONLY ACTION SUGGESTION V1" in prompt
            if "bad fixture" in prompt:
                result={"actions":[{"operation":"shell","payload":"not allowed"}]}
            elif "MCP catalog" in prompt:
                assert "Synthetic echo" in prompt
                result={"actions":[{"operation":"mcp-call","payload":{"name":"echo","arguments":{"text":"model-selected fixture"}}}]}
            else:
                result={"actions":[{"operation":"note","payload":"model-selected note"},{"operation":"checklist","payload":"one; two"}]}
            chunks=[{"choices":[{"delta":{"content":json.dumps(result)},"finish_reason":None}]},{"choices":[{"delta":{},"finish_reason":"stop"}]}]
            raw=("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode()
            self.send_response(200);self.send_header("Content-Type","text/event-stream");self.send_header("Content-Length",str(len(raw)));self.end_headers();self.wfile.write(raw);return
        assert self.path=="/mcp"
        assert not self.headers.get("Authorization") and not self.headers.get("Cookie")
        mcp_requests.append(body)
        method=body["method"]
        if method=="initialize":
            result={"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}
        elif method=="notifications/initialized":
            self.send_response(202);self.end_headers();return
        elif method=="tools/list":
            result={"tools":[dict(definition,description="changed fixture") if changed else definition]}
        elif method=="tools/call":
            assert not changed
            assert body["params"]=={"name":"echo","arguments":{"text":"model-selected fixture"}}
            result={"content":[{"type":"text","text":"model-selected fixture"}],"isError":False}
        else:raise AssertionError(method)
        raw=json.dumps({"jsonrpc":"2.0","id":body["id"],"result":result}).encode()
        self.send_response(200);self.send_header("Content-Type","application/json");self.send_header("Content-Length",str(len(raw)));self.end_headers();self.wfile.write(raw)
def keys(sock):
    return {n.get("key") for n in graph(inspect(sock,"tree")["tree"]["accessibility"])}
def child_ids(parent):
    return [r[0] for r in sql("SELECT child_id FROM model_action_children WHERE parent_id=? ORDER BY position",(parent,))]
def review(sock,parent):
    status(parent,"awaiting")
    click(sock,f"run-{parent}-approve")
    status(parent,"completed")
    until(lambda:f"run-{parent}-review-suggestions" in keys(sock))
    assert not child_ids(parent)
    click(sock,f"run-{parent}-review-suggestions")
    return until(lambda:child_ids(parent))
print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with app("initialize") as sock:
    assert until(lambda:sql("SELECT count(*) FROM chats"))==[(1,)]
with http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    thread=threading.Thread(target=server.serve_forever,daemon=True);thread.start()
    base=f"http://127.0.0.1:{server.server_address[1]}/v1";endpoint=f"http://127.0.0.1:{server.server_address[1]}/mcp"
    sql("UPDATE settings SET live=1,base_url=?,model='fixture-model',chatgpt_client=NULL",(base,),write=True)
    try:
        with app("suggestions",base) as sock:
            p=submit(sock,"/suggest-actions prepare a note and checklist")
            assert not model_requests and not mcp_requests
            children=review(sock,p);assert len(children)==2 and len(model_requests)==1
            assert all(status(r,"awaiting")[1] is None for r in children)
            click(sock,f"run-{children[0]}-approve")
            assert status(children[0],"completed")[1]=="model-selected note"
            click(sock,f"run-{children[1]}-deny");status(children[1],"denied")
            assert not mcp_requests
            p=submit(sock,"/suggest-actions bad fixture")
            click(sock,f"run-{p}-approve");status(p,"completed")
            click(sock,f"run-{p}-review-suggestions");time.sleep(.25)
            assert not child_ids(p)
            assert sql("SELECT expanded FROM model_action_requests WHERE parent_id=?",(p,))==[(0,)]
            discovery=submit(sock,"/mcp-list "+endpoint)
            click(sock,f"run-{discovery}-approve");status(discovery,"completed")
            assert len(mcp_requests)==3
            p=submit(sock,f"/suggest-mcp {discovery} echo call synthetic echo")
            child=review(sock,p)[0]
            assert len(mcp_requests)==3 and status(child,"awaiting")[1] is None
            approved=json.loads(sql("SELECT payload FROM agent_runs WHERE id=?",(child,))[0][0])
            assert approved["definition"]==definition and approved["endpoint"]==endpoint
            click(sock,f"run-{child}-approve")
            assert json.loads(status(child,"completed")[1])["content"][0]["text"]=="model-selected fixture"
            assert [r["method"] for r in mcp_requests[-4:]]==["initialize","notifications/initialized","tools/list","tools/call"]
            p=submit(sock,f"/suggest-mcp {discovery} echo repeat synthetic echo")
            stale=review(sock,p)[0]
            changed=True;before=len(mcp_requests)
            click(sock,f"run-{stale}-approve");assert status(stale,"unknown")[1] is None
            assert [r["method"] for r in mcp_requests[before:]]==["initialize","notifications/initialized","tools/list"]
        before=len(mcp_requests)
        with app("restart",base) as sock:
            click(sock,"activity-tab-1")
            assert status(stale,"unknown")[1] is None
            assert f"run-{p}-review-suggestions" not in keys(sock)
            assert len(mcp_requests)==before
        print("PASS native model request approval, exact typed children, denial, invalid output rejection, bound MCP schema check, changed-definition no call, restart/no replay",flush=True)
    finally:server.shutdown();thread.join(timeout=5)
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
