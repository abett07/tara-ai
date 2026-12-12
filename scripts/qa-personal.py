#!/usr/bin/env python3
"""Native personal context and ordered-plan acceptance on isolated synthetic data."""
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

def submit(sock, command):
    inspect(sock, "input", json.dumps([{"focus_key": "message-input"}, {"t": .15, "type": "type", "text": command}]))
    click(sock, "send")
    return until(lambda: sql("SELECT id FROM agent_runs WHERE payload=? ORDER BY id DESC LIMIT 1", (command.split(" ", 1)[1],)))[0][0]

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

class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        assert self.headers["Authorization"] == "Bearer " + key
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append(body)
        chunks = [{"choices":[{"delta":{"content":"Completed synthetic reasoning."},"finish_reason":None}]},
                  {"choices":[{"delta":{},"finish_reason":"stop"}]}]
        data = ("".join("data: " + json.dumps(c) + "\n\n" for c in chunks) + "data: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type","text/event-stream")
        self.send_header("Content-Length",str(len(data)))
        self.end_headers()
        self.wfile.write(data)


def type_into(sock, widget, value):
    inspect(sock, "input", json.dumps([{"focus_key":widget},{"t":.15,"type":"type","text":value}]))

def visible(sock, widget):
    inspect(sock, "wait", "--key", widget, "--timeout", "8")

print("binary_sha256=" + hashlib.file_digest(binary.open("rb"), "sha256").hexdigest(), flush=True)
with app("personal") as sock:
    click(sock,"goals")
    click(sock,"goal-category-3")
    type_into(sock,"goal-input","Synthetic portfolio goal")
    click(sock,"goal-save")
    goal=until(lambda:sql("SELECT id FROM personal_context WHERE kind='goal'"))[0][0]
    assert sql("SELECT COUNT(*) FROM context_read_grants")==[(0,)]
    click(sock,f"personal-share-{goal}")
    until(lambda:sql("SELECT grant_id FROM context_read_grants WHERE kind='goal' AND resource_id=? AND bot_id=0",(goal,)))
    click(sock,"preference-add")
    type_into(sock,"personal-input","Synthetic concise preference")
    click(sock,"personal-save")
    pref=until(lambda:sql("SELECT id FROM personal_context WHERE kind='preference'"))[0][0]
    click(sock,f"personal-share-{pref}")
    until(lambda:sql("SELECT grant_id FROM context_read_grants WHERE kind='preference' AND resource_id=? AND bot_id=0",(pref,)))
print("PASS native goal and preference creation, private by default and explicit sharing",flush=True)

with http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    t=threading.Thread(target=server.serve_forever,daemon=True)
    t.start()
    try:
        base=f"http://127.0.0.1:{server.server_address[1]}/v1"
        sql("UPDATE settings SET live=1,base_url=?,model='fixture-model',chatgpt_client=NULL",(base,),write=True)
        with app("plan",base) as sock:
            click(sock,"goals")
            click(sock,f"goal-plan-{goal}")
            type_into(sock,"personal-input","note: gather fixture sources | reason: summarize the fixture")
            click(sock,"personal-save")
            pid=until(lambda:sql("SELECT id FROM task_plans"))[0][0]
            first=until(lambda:sql("SELECT run_id FROM task_plan_steps WHERE plan_id=? AND position=0 AND run_id IS NOT NULL",(pid,)))[0][0]
            assert sql("SELECT run_id FROM task_plan_steps WHERE plan_id=? AND position=1",(pid,))==[(None,)]
            assert not requests
            visible(sock,f"run-{first}-approve")
            click(sock,f"run-{first}-approve")
            assert status(first,"completed")[1]=="gather fixture sources"
            second=until(lambda:sql("SELECT run_id FROM task_plan_steps WHERE plan_id=? AND position=1 AND run_id IS NOT NULL",(pid,)))[0][0]
            status(second,"awaiting")
            assert not requests
            visible(sock,f"run-{second}-approve")
            click(sock,f"run-{second}-approve")
            assert status(second,"completed")[1]=="Completed synthetic reasoning."
            assert sql("SELECT status FROM task_plans WHERE id=?",(pid,))==[("completed",)]
            assert len(requests)==1
            text=requests[0]["messages"][-1]["content"]
            assert "Synthetic portfolio goal" in text and "Synthetic concise preference" in text and "gather fixture sources" in text
            assert not requests[0].get("tools")
        with app("reopen",base) as sock:
            assert sql("SELECT status FROM task_plans WHERE id=?",(pid,))==[("completed",)]
            assert len(requests)==1
            click(sock,"goals")
            click(sock,f"personal-share-{pref}")
            until(lambda:sql("SELECT COUNT(*) FROM context_read_grants WHERE kind='preference' AND resource_id=?",(pref,))==[(0,)])
            click(sock,"quick-new")
            type_into(sock,"message-input","Ordinary primary fixture request")
            click(sock,"send")
            until(lambda:len(requests)==2)
            text=requests[1]["messages"][-1]["content"]
            assert "Synthetic portfolio goal" in text and "Synthetic concise preference" not in text
        # Second bot fixture: only synthetic rows; neither personal grant is for this bot.
        sql("INSERT INTO bots(id,name,avatar,instructions,notifications,routine) SELECT 1,'Second fixture agent',avatar,'Independent bot',0,'' FROM bots WHERE id=0",write=True)
        chat=sql("SELECT MAX(id)+1 FROM chats")[0][0]
        sql("INSERT INTO chats(id,title,draft,named,reply_to,bot_id) VALUES(?,'Second fixture chat','',1,NULL,1)",(chat,),write=True)
        sql("UPDATE settings SET active=?",(chat,),write=True)
        with app("second-agent",base) as sock:
            type_into(sock,"message-input","Ordinary second fixture request")
            click(sock,"send")
            until(lambda:len(requests)==3)
            text=json.dumps(requests[2])
            assert "Synthetic portfolio goal" not in text and "Synthetic concise preference" not in text
            assert "Independent bot" in text
        print("PASS ordered native approvals, exact scoped request, persisted plan, revoke and second-agent isolation",flush=True)
    finally:
        server.shutdown()
print("PASS native personal-context and plan journey",flush=True)
