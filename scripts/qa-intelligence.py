#!/usr/bin/env python3
"""Exercise native Soul/memory lifecycle, extraction and provider context on disposable data."""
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
    env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"}}
    env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
    if base:
        env.update(STILLROOM_API_BASE_URL=base, STILLROOM_API_KEY=key)
    with tempfile.TemporaryDirectory(prefix="tara-qa-") as run, (out / f"{label}.log").open("w") as log:
        sock = Path(run) / "rune.sock"
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "300", "--size", "1440x1050", "--scale", "1"],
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


def capture(sock,name):
    time.sleep(.6)
    inspect(sock,"wait","--idle","--timeout","5")
    inspect(sock,"snap",str(out/name))

def fill(sock, key, value):
    inspect(sock, "input", json.dumps([{"focus_key":key},{"t":.1,"type":"type","text":value}]))

def open_identity(sock):
    click(sock,"activity-tab-2")

class Fixture(http.server.BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def do_POST(self):
        assert self.path == "/v1/chat/completions"
        body=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        requests.append(body)
        if "Extract at most five" in body["messages"][0]["content"]:
            reply=json.dumps([{"topic":"garden preference","body":"May enjoy herb gardens","confidence":70}])
        else: reply="Synthetic scoped response."
        chunks=[{"choices":[{"delta":{"content":reply},"finish_reason":None}]},{"choices":[{"delta":{},"finish_reason":"stop"}]}]
        data=("".join("data: "+json.dumps(c)+"\n\n" for c in chunks)+"data: [DONE]\n\n").encode()
        self.send_response(200);self.send_header("Content-Type","text/event-stream");self.send_header("Content-Length",str(len(data)));self.end_headers();self.wfile.write(data)

print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with app("identity-memory") as sock:
    until(lambda: sql("SELECT count(*) FROM chats"))
    open_identity(sock);click(sock,"identity-soul")
    fill(sock,"soul-field-3","Patient, precise and practical")
    fill(sock,"soul-field-4","Use short clear sentences")
    click(sock,"soul-save")
    until(lambda: sql("SELECT personality FROM agent_souls WHERE bot=0")==[("Patient, precise and practical",)])
    click(sock,"identity-memory")
    fill(sock,"memory-topic","garden");fill(sock,"memory-body","I grow basil on my balcony")
    click(sock,"memory-save")
    mid=until(lambda: sql("SELECT id FROM memories WHERE topic='garden'"))[0][0]
    assert sql("SELECT owner,status,origin FROM memories WHERE id=?",(mid,))==[("agent:0","accepted","user")]
    capture(sock,"memory.png");(out/"memory-tree.json").write_text(json.dumps(inspect(sock,"tree")))
    click(sock,"intelligence-back");click(sock,"identity-context")
    capture(sock,"context-preview.png");click(sock,"intelligence-back")
print("PASS native Soul edit/save, explicit private memory and request trace",flush=True)

with http.server.ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    threading.Thread(target=server.serve_forever,daemon=True).start()
    base=f"http://127.0.0.1:{server.server_address[1]}/v1"
    sql("UPDATE settings SET live=1,base_url=?,model='fixture-model',chatgpt_client=NULL",(base,),True)
    with app("retrieval-extraction",base) as sock:
        open_identity(sock);click(sock,"identity-soul")
        assert sql("SELECT personality FROM agent_souls WHERE bot=0")==[("Patient, precise and practical",)]
        capture(sock,"soul-restart.png");click(sock,"soul-cancel")
        click(sock,"quick-new")
        fill(sock,"message-input","What should I plant in my garden?");click(sock,"send")
        until(lambda: len(requests)==1)
        assert "I grow basil on my balcony" in json.dumps(requests[0])
        assert "Patient, precise and practical" in requests[0]["messages"][0]["content"]
        assert "I grow basil" not in requests[0]["messages"][0]["content"]
        assert not requests[0].get("tools")
        until(lambda: sql("SELECT count(*) FROM messages WHERE role='assistant'")[0][0]>0)
        open_identity(sock);click(sock,"identity-memory");click(sock,"memory-extract")
        sid=until(lambda: sql("SELECT id FROM memories WHERE status='pending'"))[0][0]
        assert sql("SELECT origin,confidence FROM memories WHERE id=?",(sid,))==[("inference",70)]
        click(sock,f"memory-{sid}-accept")
        until(lambda: sql("SELECT status,origin FROM memories WHERE id=?",(sid,))==[("accepted","inference")])
        capture(sock,"extraction-review.png")
        click(sock,f"memory-{sid}-forget")
        until(lambda: sql("SELECT body,status FROM memories WHERE id=?",(sid,))==[("","deleted")])
        assert sql("SELECT count(*) FROM memory_versions WHERE id=? AND body!=''",(sid,))==[(0,)]
        before=len(requests);click(sock,"memory-extract")
        # Source suppression leaves no eligible old user text. No second extraction request.
        time.sleep(.5);assert len(requests)==before
        click(sock,f"memory-{mid}-forget")
        until(lambda: sql("SELECT status FROM memories WHERE id=?",(mid,))==[("deleted",)])
    with app("final-restart",base) as sock:
        assert sql("SELECT count(*) FROM memories WHERE status='accepted'")==[(0,)]
        open_identity(sock);click(sock,"identity-memory")
        capture(sock,"forgotten-restart.png")
    server.shutdown()
print("PASS restart, cross-conversation live-loopback payload, AI extraction review, accept, redacted forget and source suppression",flush=True)
(out/"result.json").write_text(json.dumps({"result":"passed","requests":len(requests),"binary_sha256":hashlib.file_digest(binary.open("rb"),"sha256").hexdigest()},indent=2))
