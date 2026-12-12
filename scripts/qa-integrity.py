#!/usr/bin/env python3
"""Native fault-injection retest for AT-01/02/03; synthetic workspaces only."""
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
                            capture_output=True, text=True, check=True, timeout=45)
    return json.loads(result.stdout) if result.stdout.strip() else None

def until(check, seconds=40):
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
def app(label, base=None, size="1280x900"):
    env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR"}}
    env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
    if base:
        env.update(STILLROOM_API_BASE_URL=base, STILLROOM_API_KEY=key)
    with tempfile.TemporaryDirectory(prefix="tara-qa-") as run, (out / f"{label}.log").open("w") as log:
        sock = Path(run) / "rune.sock"
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "300", "--size", size, "--scale", "1"],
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



def tree(sock):
    return json.dumps(inspect(sock,"tree")["tree"]["accessibility"],ensure_ascii=False)
def type_into(sock,widget,value):
    inspect(sock,"input",json.dumps([{"focus_key":widget},{"t":.15,"type":"type","text":value}]))
print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with app("initialize") as sock:
    assert until(lambda:sql("SELECT count(*) FROM chats"))==[(1,)]
    chat=sql("SELECT id FROM chats")[0][0]
    for label in ("bad timestamp","bad type","healthy reminder"):
        draft(sock,"/schedule 3600 note: "+label)
        until(lambda:sql("SELECT id FROM scheduled_proposals WHERE payload=?",(label,)))
    draft(sock,"/every 7200 note: status label fixture")
    recurring=until(lambda:sql("SELECT id FROM scheduled_proposals WHERE payload='status label fixture'"))[0][0]
sql("UPDATE scheduled_proposals SET due=-1 WHERE payload='bad timestamp'",write=True)
sql("UPDATE scheduled_proposals SET due='bad type' WHERE payload='bad type'",write=True)
sql("UPDATE scheduled_proposals SET due=1 WHERE payload='healthy reminder'",write=True)
env={k:v for k,v in os.environ.items() if k in {"PATH","HOME","LANG","LC_ALL","XDG_RUNTIME_DIR"}}
env.update(STILLROOM_DB_PATH=str(db),STILLROOM_CREDENTIAL_DIR=str(out/"credentials"))
with sqlite3.connect(db) as lock:
    lock.execute("BEGIN IMMEDIATE")
    procs=[subprocess.Popen([str(binary),"--scheduler-worker","--once"],env=env,stdout=subprocess.PIPE,stderr=subprocess.PIPE,text=True) for _ in range(4)]
    time.sleep(1.0)
    lock.commit()
for i,proc in enumerate(procs):
    stdout,stderr=proc.communicate(timeout=60)
    (out/f"worker-{i}.log").write_text(stdout+stderr)
    assert proc.returncode==0,(i,proc.returncode,stderr)
    assert "unreadable schedule record(s) isolated" in stderr,stderr
assert sql("SELECT count(*) FROM schedule_quarantine")==[(2,)]
assert sql("SELECT count(*) FROM scheduled_occurrences")==[(1,)]
assert sql("SELECT payload,status FROM agent_runs")==[("healthy reminder","awaiting")]
assert sql("SELECT due FROM scheduled_proposals WHERE payload='bad timestamp'")==[(-1,)]
assert sql("SELECT due FROM scheduled_proposals WHERE payload='bad type'")==[("bad type",)]
for size in ("390x900","1440x900"):
    with app("labels-"+size,size=size) as sock:
        if "activity-tab-1" not in tree(sock):
            click(sock,"mobile-profile" if size=="390x900" else "show-activity")
        click(sock,"activity-tab-1")
        until(lambda:"2 unreadable schedule record(s) isolated" in tree(sock))
        assert sql("SELECT id FROM chats")==[(chat,)]
        if size=="390x900":
            click(sock,f"schedule-{recurring}-cancel")
            until(lambda:sql("SELECT status FROM scheduled_proposals WHERE id=?",(recurring,))==[("cancelled",)])
        until(lambda:"Cancelled · no future occurrences" in tree(sock))
        assert "due in " not in tree(sock)
        inspect(sock,"snap",str(out/f"schedule-{size}.png"))
        (out/f"schedule-{size}-tree.json").write_text(tree(sock))
sql("UPDATE scheduled_proposals SET due=1 WHERE id=?",(recurring,),write=True)
proc=subprocess.run([str(binary),"--scheduler-worker","--once"],env=env,capture_output=True,text=True,timeout=20)
assert proc.returncode==0 and sql("SELECT count(*) FROM scheduled_occurrences")==[(1,)]
print("PASS corrupt timestamp/type isolation, four workers, retained records, saved chat, exactly one review, cancelled labels both sizes, no post-cancel proposal",flush=True)

class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self,*_):pass
    def do_POST(self):
        assert self.path=="/mcp"
        assert not self.headers.get("Authorization") and not self.headers.get("Cookie")
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append(body)
        method=body["method"]
        media="application/json"
        if method=="initialize":
            result={"protocolVersion":"2025-11-25","capabilities":{"tools":{}},"serverInfo":{"name":"fixture","version":"1"}}
        elif method=="notifications/initialized":
            self.send_response(202);self.end_headers();return
        elif method=="tools/call":
            name=body["params"]["name"]
            case,transport=name.rsplit("_",1)
            if transport=="sse":media="text/event-stream"
            if case=="bad_error":result={"content":[],"isError":"false"}
            elif case=="bad_content":result={"content":[{"type":"text","text":42}]}
            elif case=="bad_structured":result={"content":[],"structuredContent":[]}
            elif case=="good_omitted":result={"content":[{"type":"text","text":"valid unicode ✓"}]}
            elif case=="good_false":result={"content":[{"type":"text","text":"valid unicode ✓"}],"isError":False}
            else:raise AssertionError(case)
        else:raise AssertionError(method)
        raw=json.dumps({"jsonrpc":"2.0","id":body["id"],"result":result},ensure_ascii=False)
        if media=="text/event-stream":raw="data: "+raw+"\r\n\r\n"
        data=raw.encode()
        self.send_response(200);self.send_header("Content-Type",media);self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)
with http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    worker=threading.Thread(target=server.serve_forever,daemon=True);worker.start()
    endpoint=f"http://127.0.0.1:{server.server_address[1]}/mcp"
    def payload(name):return json.dumps({"endpoint":endpoint,"name":name,"arguments":{}},separators=(",",":"))
    try:
        with app("mcp") as sock:
            for media in ("json","sse"):
                for case in ("bad_error","bad_content","bad_structured","good_omitted","good_false"):
                    before=len(requests)
                    rid=submit(sock,"/mcp-call "+payload(case+"_"+media))
                    assert status(rid,"awaiting")[1] is None and len(requests)==before
                    click(sock,f"run-{rid}-approve")
                    result=status(rid,"unknown" if case.startswith("bad") else "completed")[1]
                    if case.startswith("bad"):
                        assert result is None
                        assert sql("SELECT count(*) FROM agent_run_events WHERE run_id=? AND event='completed'",(rid,))==[(0,)]
                    else:assert json.loads(result)["content"][0]["text"]=="valid unicode ✓"
                    assert len(requests)==before+3
            # Use the actual native goal-plan editor, not inserted execution rows.
            click(sock,"goals");click(sock,"goal-category-3")
            type_into(sock,"goal-input","Synthetic MCP validation plan")
            click(sock,"goal-save")
            goal=until(lambda:sql("SELECT id FROM personal_context WHERE kind='goal'"))[0][0]
            click(sock,f"personal-share-{goal}")
            until(lambda:sql("SELECT grant_id FROM context_read_grants WHERE kind='goal' AND resource_id=? AND bot_id=0",(goal,)))
            click(sock,f"goal-plan-{goal}")
            type_into(sock,"personal-input","mcp-call: "+payload("bad_error_sse")+" | note: must not advance")
            click(sock,"personal-save")
            pid=until(lambda:sql("SELECT id FROM task_plans"))[0][0]
            rid=until(lambda:sql("SELECT run_id FROM task_plan_steps WHERE plan_id=? AND position=0 AND run_id IS NOT NULL",(pid,)))[0][0]
            inspect(sock,"wait","--key",f"run-{rid}-approve","--timeout","15")
            click(sock,f"run-{rid}-approve");assert status(rid,"unknown")[1] is None
            assert sql("SELECT status FROM task_plans WHERE id=?",(pid,))==[("blocked",)]
            assert sql("SELECT run_id FROM task_plan_steps WHERE plan_id=? AND position=1",(pid,))==[(None,)]
        before=len(requests)
        with app("restart") as sock:
            assert status(rid,"unknown")[1] is None
            assert len(requests)==before
        print("PASS native malformed JSON/SSE rejected, valid omitted/false accepted, no preapproval requests, plan blocked, no restart replay",flush=True)
    finally:server.shutdown();worker.join(timeout=5)
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
