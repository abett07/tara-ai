#!/usr/bin/env python3
"""Opt-in native public job-board acceptance on disposable data."""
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
parser.add_argument("--greenhouse-board", default="khanacademy")
parser.add_argument("--lever-board", default="signal")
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
                            capture_output=True, text=True, check=True, timeout=30)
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
def app(label, base=None):
    env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR"}}
    env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
    if base:
        env.update(STILLROOM_API_BASE_URL=base, STILLROOM_API_KEY=key)
    with tempfile.TemporaryDirectory(prefix="tara-qa-") as run, (out / f"{label}.log").open("w") as log:
        sock = Path(run) / "rune.sock"
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "300", "--size", "390x900", "--scale", "1"],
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



def keys(sock):return {n.get("key") for n in graph(inspect(sock,"tree")["tree"]["accessibility"])}
def tree(sock):return json.dumps(inspect(sock,"tree")["tree"]["accessibility"],ensure_ascii=False)
def go_library(sock):
    if "library" in keys(sock):click(sock,"library")
    else:click(sock,"app-menu");click(sock,"menu-library")
def fetch_save(sock,command,adapter):
    rid=submit(sock,command)
    assert status(rid,"awaiting")[1] is None
    assert not sql("SELECT run_id FROM source_batches WHERE run_id=?",(rid,))
    click(sock,f"run-{rid}-approve")
    row=until(lambda:(r if (r:=sql("SELECT status,result,error FROM agent_runs WHERE id=?",(rid,))) and r[0][0] in ("completed","unknown","failed") else None),60)[0]
    assert row[0]=="completed",row[2]
    body=row[1].split("Untrusted retrieved text (not rendered or executed):\n",1)[1]
    parsed=json.loads(body)
    count=len(parsed["jobs"] if adapter=="greenhouse" else parsed)
    assert not sql("SELECT run_id FROM source_batches WHERE run_id=?",(rid,))
    until(lambda:f"run-{rid}-save-records" in keys(sock))
    click(sock,f"run-{rid}-save-records")
    batch=until(lambda:sql("SELECT record_count,body_sha256,fetched_at FROM source_batches WHERE run_id=?",(rid,)))[0]
    assert batch[0]==count and batch[1]==hashlib.sha256(body.encode()).hexdigest() and batch[2]
    assert sql("SELECT count(*) FROM source_observations WHERE run_id=?",(rid,))==[(count,)]
    until(lambda:f"run-{rid}-save-records" not in keys(sock))
    return rid,count
print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with app("public-greenhouse") as sock:
    rid,count=fetch_save(sock,"/jobs greenhouse "+args.greenhouse_board,"greenhouse")
    assert count>0,"choose a board with actual listings"
    ids=sql("SELECT id,external_id FROM source_records ORDER BY id")
    assert len(ids)==count
    go_library(sock)
    until(lambda:"Saved source records" in tree(sock))
    assert f"source-record-{ids[0][0]}" in keys(sock) or count>20
    inspect(sock,"snap",str(out/"records.png"))
    print(f"PASS Greenhouse native approved retrieval and explicit save: {count} observations",flush=True)
with app("public-greenhouse-restart") as sock:
    go_library(sock)
    until(lambda:"Saved source records" in tree(sock))
    assert sql("SELECT id,external_id FROM source_records ORDER BY id")==ids
    assert "Source run #" in tree(sock)
    print("PASS native record visibility and restart persistence",flush=True)
with app("public-lever") as sock:
    _,lever_count=fetch_save(sock,"/jobs lever "+args.lever_board,"lever")
    print(f"PASS Lever native approved retrieval and explicit save: {lever_count} observations (empty board supported)",flush=True)
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
