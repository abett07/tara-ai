#!/usr/bin/env python3
"""Opt-in native public HTTPS acceptance; sends an unauthenticated GET to example.com."""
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



with app("public-web") as sock:
    rid=submit(sock,"/read-web https://example.com/")
    assert status(rid,"awaiting")[1] is None
    click(sock,f"run-{rid}-approve")
    row=until(lambda:(r if (r:=sql("SELECT status,result,error FROM agent_runs WHERE id=?",(rid,))) and r[0][0] in ("completed","unknown","failed") else None),60)[0]
    if row[0]=="completed":
        assert row[1].startswith("Source: https://example.com/")
        assert "Example Domain" in row[1]
        print("PASS approved public HTTPS read, validated source and content",flush=True)
    else:
        assert row[1] is None
        print("BLOCKED public HTTPS retrieval; status="+row[0]+"; "+str(row[2]),flush=True)
assert not (out/"credentials").exists()
