#!/usr/bin/env python3
"""Native tool, MCP, scheduling and delegation acceptance on disposable data."""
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


class LocalMCP(http.server.BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def do_POST(self):
        assert self.path=="/mcp"
        assert not self.headers.get("Authorization")
        assert not self.headers.get("Cookie")
        assert self.headers.get("MCP-Protocol-Version")=="2025-11-25"
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append(body)
        method=body["method"]
        if method=="initialize":
            assert self.headers.get("Mcp-Session-Id") is None
            result={"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"synthetic fixture","version":"1"}}
        else:
            assert self.headers.get("Mcp-Session-Id")=="synthetic-session"
            if method=="notifications/initialized":
                self.send_response(202);self.end_headers();return
            if method=="tools/list":
                result={"tools":[{"name":"echo","description":"Synthetic echo","inputSchema":{"type":"object"}}]}
            elif method=="tools/call":
                params=body["params"]
                if params["name"]=="truncated":
                    raw=b'data: {"jsonrpc":"2.0","id":2,"result":{"content":[]}}'
                    self.send_response(200);self.send_header("Content-Type","text/event-stream");self.send_header("Content-Length",str(len(raw)));self.end_headers();self.wfile.write(raw);return
                assert params=={"name":"echo","arguments":{"text":"synthetic approved argument"}}
                result={"content":[{"type":"text","text":params["arguments"]["text"]}],"isError":False}
            else: raise AssertionError(method)
        packet={"jsonrpc":"2.0","id":body["id"],"result":result}
        raw=json.dumps(packet).encode()
        self.send_response(200)
        self.send_header("Content-Type","application/json")
        self.send_header("Content-Length",str(len(raw)))
        if method=="initialize":self.send_header("Mcp-Session-Id","synthetic-session")
        self.end_headers();self.wfile.write(raw)

print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with http.server.ThreadingHTTPServer(("127.0.0.1",0),LocalMCP) as server:
    worker=threading.Thread(target=server.serve_forever,daemon=True);worker.start()
    endpoint=f"http://127.0.0.1:{server.server_address[1]}/mcp"
    def call(name,args):
        return "/mcp-call "+json.dumps({"endpoint":endpoint,"name":name,"arguments":args},separators=(",",":"))
    try:
        with app("tools") as sock:
            assert until(lambda:sql("SELECT count(*) FROM chats"))==[(1,)]
            rid=submit(sock,"/mcp-list "+endpoint)
            assert status(rid,"awaiting")[1] is None and not requests
            click(sock,f"run-{rid}-deny");status(rid,"denied");assert not requests
            rid=submit(sock,"/mcp-list "+endpoint)
            click(sock,f"run-{rid}-approve")
            assert json.loads(status(rid,"completed")[1])["tools"][0]["name"]=="echo"
            assert [r["method"] for r in requests]==["initialize","notifications/initialized","tools/list"]
            rid=submit(sock,call("echo",{"text":"synthetic approved argument"}))
            assert len(requests)==3
            click(sock,f"run-{rid}-approve")
            assert json.loads(status(rid,"completed")[1])["content"][0]["text"]=="synthetic approved argument"
            assert len(requests)==6
            click(sock,f"run-{rid}-export")
            target=out/"exported-result.txt"
            inspect(sock,"input",json.dumps([{"type":"file-dialog","path":str(target)}]))
            until(lambda:target.exists() and target.stat().st_size>0)
            assert json.loads(target.read_text())["content"][0]["text"]=="synthetic approved argument"
            original=target.read_bytes()
            click(sock,f"run-{rid}-export")
            inspect(sock,"input",json.dumps([{"type":"file-dialog","path":str(target)}]))
            time.sleep(.3);assert target.read_bytes()==original
            bad=submit(sock,call("truncated",{}))
            click(sock,f"run-{bad}-approve")
            assert status(bad,"unknown")[1] is None
            assert len(requests)==9
            draft(sock,"/schedule 3600 note: durable scheduled fixture")
            sid=until(lambda:sql("SELECT id FROM scheduled_proposals WHERE status='pending'"))[0][0]
            assert sql("SELECT run_id FROM scheduled_proposals WHERE id=?",(sid,))==[(None,)]
        # Simulate time passage only in disposable fixture, then use two real
        # independently launched headless proposal workers.
        sql("UPDATE scheduled_proposals SET due=1 WHERE id=?",(sid,),write=True)
        env={k:v for k,v in os.environ.items() if k in {"PATH","HOME","LANG","LC_ALL","XDG_RUNTIME_DIR"}}
        env.update(STILLROOM_DB_PATH=str(db),STILLROOM_CREDENTIAL_DIR=str(out/"credentials"))
        procs=[subprocess.Popen([str(binary),"--scheduler-worker","--once"],env=env,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL) for _ in range(2)]
        assert all(p.wait(timeout=12)==0 for p in procs)
        scheduled=sql("SELECT run_id FROM scheduled_proposals WHERE id=? AND status='proposed'",(sid,))[0][0]
        assert status(scheduled,"awaiting")[1] is None
        assert sql("SELECT count(*) FROM scheduled_occurrences WHERE schedule_id=?",(sid,))==[(1,)]
        with app("restart") as sock:
            assert status(bad,"unknown")[1] is None and len(requests)==9
            click(sock,"activity-tab-1")
            click(sock,f"run-{scheduled}-approve")
            assert status(scheduled,"completed")[1]=="durable scheduled fixture"
            draft(sock,"/every 60 note: recurring fixture")
            recurring=until(lambda:sql("SELECT id FROM scheduled_proposals WHERE interval_secs=60"))[0][0]
            click(sock,f"schedule-{recurring}-pause")
            assert until(lambda:sql("SELECT status FROM scheduled_proposals WHERE id=?",(recurring,))==[("paused",)])
            click(sock,f"schedule-{recurring}-pause")
            assert until(lambda:sql("SELECT status FROM scheduled_proposals WHERE id=?",(recurring,))==[("pending",)])
            click(sock,f"schedule-{recurring}-cancel")
            assert until(lambda:sql("SELECT status FROM scheduled_proposals WHERE id=?",(recurring,))==[("cancelled",)])
        print("PASS native MCP denial, exact approved JSON-RPC/session, export/no-overwrite, truncated result unknown without replay, one-shot worker race, recurring pause/resume/cancel",flush=True)
    finally:server.shutdown();worker.join(timeout=5)
# Separate recipient fixture; native source and recipient each require approval.
source_chat=sql("SELECT id FROM chats WHERE bot_id=0 ORDER BY id LIMIT 1")[0][0]
sql("INSERT INTO bots(id,name,avatar,instructions,notifications,routine) SELECT 1,'Recipient fixture',avatar,'Recipient only',0,'' FROM bots WHERE id=0",write=True)
target_chat=sql("SELECT MAX(id)+1 FROM chats")[0][0]
sql("INSERT INTO chats(id,title,draft,named,reply_to,bot_id) VALUES(?,'Recipient fixture chat','',1,NULL,1)",(target_chat,),write=True)
sql("UPDATE settings SET active=?",(source_chat,),write=True)
with app("delegate-source") as sock:
    parent=submit(sock,f"/delegate 1/{target_chat} synthetic handoff")
    click(sock,f"run-{parent}-approve")
    assert "awaits separate approval" in status(parent,"completed")[1]
    child=sql("SELECT id FROM agent_runs WHERE bot_id=1 AND chat_id=? AND operation='reason'",(target_chat,))[0][0]
    assert status(child,"awaiting")[1] is None
    assert sql("SELECT payload FROM agent_runs WHERE id=?",(child,))==[("synthetic handoff",)]
    assert f"run-{child}-approve" not in {n.get("key") for n in graph(inspect(sock,"tree")["tree"]["accessibility"])}
sql("UPDATE settings SET active=?",(target_chat,),write=True)
with app("delegate-recipient") as sock:
    click(sock,"activity-tab-1")
    click(sock,f"run-{child}-deny");status(child,"denied")
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
print("PASS recipient-scoped native delegation, independent approval, SQLite integrity, no credential vault",flush=True)
