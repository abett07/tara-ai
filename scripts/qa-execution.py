#!/usr/bin/env python3
"""Exercise native approvals, durable recovery and provider scope on disposable data."""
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

print("binary_sha256=" + hashlib.file_digest(binary.open("rb"), "sha256").hexdigest(), flush=True)
with app("fresh") as sock:
    assert until(lambda: sql("SELECT COUNT(*) FROM chats")) == [(1,)]
    assert sql("SELECT COUNT(*) FROM messages") == [(0,)]
    rid = submit(sock, "/checklist inspect; verify")
    status(rid, "awaiting")
    assert sql("SELECT draft FROM chats") == [("",)]
    click(sock, f"run-{rid}-approve")
    assert "inspect" in status(rid, "completed")[1]
    assert sql("SELECT COUNT(*) FROM agent_run_events WHERE run_id=? AND event='completed'", (rid,)) == [(1,)]
    denied = submit(sock, "/note do not create this")
    click(sock, f"run-{denied}-deny")
    assert status(denied, "denied")[1] is None
    click(sock, "settings")
    click(sock, "provider-settings")
    click(sock, "provider-chatgpt")
    inspect(sock, "wait", "--key", "chatgpt-connect", "--timeout", "5")
    inspect(sock, "snap", str(out / "provider-settings.png"))
    click(sock, "dialog-cancel")
print("PASS empty workspace, native approval and denial, persisted draft consumption, OAuth settings entry", flush=True)

with http.server.ThreadingHTTPServer(("127.0.0.1", 0), Fixture) as server:
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        base = f"http://127.0.0.1:{server.server_address[1]}/v1"
        sql("UPDATE settings SET live=1,base_url=?,model='fixture-model',chatgpt_client=NULL", (base,), write=True)
        # Seed both the authoritative versioned Soul and its compatibility projection.
        sql("UPDATE bots SET instructions='Synthetic scoped instructions' WHERE id=0", write=True)
        sql("UPDATE agent_souls SET instructions='Synthetic scoped instructions' WHERE bot=0", write=True)
        with app("reasoning", base) as sock:
            reason = submit(sock, "/reason summarize the synthetic test")
            status(reason, "awaiting")
            assert requests == []
            click(sock, f"run-{reason}-approve")
            assert status(reason, "completed")[1] == "Completed synthetic reasoning."
            assert len(requests) == 1
            approved=json.loads(sql("SELECT context FROM agent_runs WHERE id=?",(reason,))[0][0])
            system=approved["instructions"]
            prefix, soul=system.split("\nUSER_CONFIGURED_SOUL ",1)
            assert "No memory grants tool permissions." in prefix
            assert json.loads(soul)["instructions"]=="Synthetic scoped instructions"
            assert requests[0]["messages"]==[{"role":"system","content":system},{"role":"user","content":"summarize the synthetic test"}]
            assert not requests[0].get("tools")
            pending = submit(sock, "/reason recover expired claim")
            status(pending, "awaiting")
            inspect(sock, "snap", str(out / "approval.png"))
        # Simulate a previously persisted, expired claim in the fixture only.
        sql("UPDATE agent_runs SET status='running',claim='synthetic-expired-claim',lease_until=1 WHERE id=?", (pending,), write=True)
        with app("restart", base) as sock:
            assert status(reason, "completed")[1] == "Completed synthetic reasoning."
            assert status(pending, "unknown")[1] is None
            assert len(requests) == 1
            assert sql("SELECT COUNT(*) FROM agent_run_events WHERE run_id=? AND event='completed'", (reason,)) == [(1,)]
            assert sql("SELECT COUNT(*) FROM agent_run_events WHERE run_id=? AND event='unknown'", (pending,)) == [(1,)]
        print("PASS scoped loopback reasoning, one request, durable result, expired claim recovery without replay", flush=True)
    finally:
        server.shutdown()
print("PASS native execution journey", flush=True)
