#!/usr/bin/env python3
"""GUI-only schedule fault and keyboard accessibility retest."""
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
with app("prepare") as sock:
    assert until(lambda:sql("SELECT count(*) FROM chats"))==[(1,)]
    chat=sql("SELECT id FROM chats")[0][0]
    for label in ("corrupt GUI fixture","healthy GUI fixture"):
        draft(sock,"/schedule 3600 note: "+label)
        until(lambda:sql("SELECT id FROM scheduled_proposals WHERE payload=?",(label,)))
sql("UPDATE scheduled_proposals SET due=-1 WHERE payload='corrupt GUI fixture'",write=True)
sql("UPDATE scheduled_proposals SET due=1 WHERE payload='healthy GUI fixture'",write=True)
with app("gui-only",size="390x900") as sock:
    until(lambda:"mobile-profile" in tree(sock))
    click(sock,"mobile-profile");click(sock,"activity-tab-1")
    until(lambda:"1 unreadable schedule record(s) isolated" in tree(sock))
    until(lambda:sql("SELECT count(*) FROM schedule_quarantine")==[(1,)])
    until(lambda:sql("SELECT payload,status FROM agent_runs")==[("healthy GUI fixture","awaiting")])
    assert sql("SELECT id FROM chats")==[(chat,)]
    inspect(sock,"snap",str(out/"gui-quarantine.png"))
    assert sql("SELECT count(*) FROM scheduled_occurrences")==[(1,)]
print("PASS GUI-only startup, quarantine warning and healthy due review without worker",flush=True)
def cancel_keyboard(sock,sid):
    key=f"schedule-{sid}-cancel"
    focus=[]
    for _ in range(50):
        inspect(sock,"input",json.dumps([{"type":"key","name":"Tab"},{"t":.1,"type":"key-up","name":"Tab"}]))
        def focused_elements(obj):
            if isinstance(obj,dict):
                if obj.get("focused") is True:yield obj.get("key")
                for child in obj.values():yield from focused_elements(child)
            elif isinstance(obj,list):
                for child in obj:yield from focused_elements(child)
        focused=list(focused_elements(inspect(sock,"tree")["tree"]["elements"]))
        focus.extend(focused)
        if key in focused:break
    print("Keyboard focus keys: "+repr(focus),flush=True)
    assert key in focus,"schedule cancel unreachable using Tab"
    inspect(sock,"input",json.dumps([{"type":"key","name":"Enter"},{"t":.1,"type":"key-up","name":"Enter"}]))
    until(lambda:sql("SELECT status FROM scheduled_proposals WHERE id=?",(sid,))==[("cancelled",)])
    until(lambda:"Cancelled · no future occurrences" in tree(sock))
    assert "due in " not in tree(sock)
for size in ("390x900","1440x900"):
    with app("keyboard-"+size,size=size) as sock:
        draft(sock,"/every 7200 note: keyboard fixture "+size)
        sid=until(lambda:sql("SELECT id FROM scheduled_proposals WHERE payload=?",("keyboard fixture "+size,)))[0][0]
        cancel_keyboard(sock,sid)
        inspect(sock,"snap",str(out/f"keyboard-{size}.png"))
        print("PASS keyboard-only schedule cancellation at "+size,flush=True)
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
