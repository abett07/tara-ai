#!/usr/bin/env python3
"""Native candidate/draft journey on a disposable copy of qa-records' synthetic DB.

No network, credentials, or user workspace. Supply the synthetic.sqlite3 emitted
by qa-records.py, with at least one saved source observation.
"""
import argparse
import contextlib
import hashlib
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

parser = argparse.ArgumentParser()
parser.add_argument("--binary", type=Path, required=True)
parser.add_argument("--fixture", type=Path, required=True)
parser.add_argument("--out", type=Path, required=True)
parser.add_argument("--field-review", action="store_true", help="exercise durable manual application fields")
args = parser.parse_args()
binary, fixture, out = args.binary.resolve(), args.fixture.resolve(), args.out.resolve()
if fixture.name != "synthetic.sqlite3":
    parser.error("Use only the disposable synthetic database from qa-records.py")
out.mkdir(parents=True, exist_ok=False)
db = out / "synthetic.sqlite3"
with contextlib.closing(sqlite3.connect(fixture.as_uri() + "?mode=ro", uri=True)) as source, contextlib.closing(sqlite3.connect(db)) as target:
    source.backup(target)
db.chmod(0o600)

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

def until(check, seconds=45):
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

def keys(sock):
    return {n.get("key") for n in graph(inspect(sock, "tree")["tree"]["accessibility"])}

def tree(sock):
    return json.dumps(inspect(sock, "tree")["tree"]["accessibility"], ensure_ascii=False)

def click(sock, widget):
    until(lambda: widget in keys(sock))
    for _ in range(5):
        snap = inspect(sock, "tree")
        try:
            action = inspect(sock, "action", "--revision", str(snap["revision"]), "--key", widget, "click")
        except subprocess.CalledProcessError as e:
            if "revision" not in (e.stderr + e.stdout).lower():
                raise
            continue
        assert action["dispatched"], action
        return
    raise AssertionError(f"unstable revision for {widget}")

def type_text(sock, widget, value):
    inspect(sock, "input", json.dumps([{"focus_key": widget}, {"t": .15, "type": "type", "text": value}]))

@contextlib.contextmanager
def app(label):
    env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR"}}
    env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
    with tempfile.TemporaryDirectory(prefix="tara-job-qa-") as run, (out / f"{label}.log").open("w") as log:
        sock = Path(run) / "rune.sock"
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "300", "--size", "390x900", "--scale", "1"], env=env, stdout=log, stderr=subprocess.STDOUT)
        try:
            until(lambda: sock.exists() and inspect(sock, "hello"), 90)
            yield sock
        finally:
            if proc.poll() is None:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=5)

def go_library(sock):
    if "library" in keys(sock):
        click(sock,"library")
    else:
        click(sock,"app-menu")
        click(sock,"menu-library")
    until(lambda: "candidate-edit" in keys(sock))

assert sql("SELECT id FROM bots") == [(0,)], "use the clean single-agent qa-records fixture"
assert sql("SELECT count(*) FROM source_records WHERE bot_id=0")[0][0] > 0
runs = sql("SELECT id,status FROM agent_runs ORDER BY id")
assert all(s == "completed" for _,s in runs), "no runnable tasks permitted in fixture"
assert sql("SELECT live FROM settings") == [(0,)], "fixture must be mock/offline"
assert not sql("SELECT id FROM local_library")
resume_body = b"Synthetic resume, Rust and SQLite."
sql("INSERT INTO local_library(bot_id,name,kind,body,width,height) VALUES(0,'synthetic-resume.txt','text',?,0,0)", (resume_body,), True)
file_id = sql("SELECT id FROM local_library")[0][0]
print("binary_sha256=" + hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(), flush=True)
with app("prepare") as sock:
    go_library(sock)
    click(sock, "candidate-edit")
    type_text(sock,"candidate-field-0","Synthetic Candidate")
    type_text(sock,"candidate-field-2","Rust and SQLite")
    click(sock,"candidate-save")
    candidate_id, raw = until(lambda:sql("SELECT id,facts FROM job_candidate_versions"))[0]
    facts=json.loads(raw)
    assert facts[0]=="Synthetic Candidate" and facts[2]=="Rust and SQLite",facts
    click(sock,f"library-item-{file_id}")
    click(sock,f"job-resume-{file_id}")
    resume_id, stored_file, digest = until(lambda:sql("SELECT id,library_id,sha256 FROM job_resume_versions"))[0]
    assert stored_file==file_id and digest==hashlib.sha256(resume_body).hexdigest()
    visible=sorted(key for key in keys(sock) if key and key.startswith("job-prepare-"))
    assert visible
    record_id=int(visible[0].split("-")[-1])
    click(sock,visible[0])
    draft_id, status, cid, resid, rid = until(lambda:sql("SELECT id,status,candidate_version,resume_version,record_id FROM job_application_drafts"))[0]
    assert (status,cid,resid,rid)==("queued",candidate_id,resume_id,record_id)
    until(lambda: f"job-cancel-{draft_id}" in keys(sock))
    time.sleep(1.2)  # capture after insertion/layout animation settles
    inspect(sock,"snap",str(out/"prepared.png"))
    print("PASS native profile edit, explicit resume selection and queued draft",flush=True)
    if args.field_review:
        click(sock,f"job-fields-{draft_id}")
        type_text(sock,f"job-field-label-{draft_id}","Experience")
        click(sock,f"job-field-add-{draft_id}")
        def read_fields():
            rows=sql("SELECT revision,fields,reviewed FROM job_field_reviews WHERE draft_id=?",(draft_id,))
            return (rows[0][0],json.loads(rows[0][1]),rows[0][2]) if rows else None
        rev, fields, reviewed=until(read_fields)
        assert fields==[{"key":"Experience","required":True,"answer":None,"confirmed":False}] and not reviewed
        until(lambda: "Missing information" in tree(sock))
        click(sock,f"job-answer-edit-{draft_id}-0")
        type_text(sock,f"job-answer-input-{draft_id}-0","Three years")
        click(sock,f"job-answer-save-{draft_id}-0")
        _, fields, reviewed=until(lambda: (r if (r:=read_fields()) and r[1][0]["answer"]=="Three years" else None))
        assert not fields[0]["confirmed"] and not reviewed
        click(sock,f"job-answer-confirm-{draft_id}-0")
        until(lambda:read_fields()[1][0]["confirmed"])
        click(sock,f"job-field-review-{draft_id}")
        until(lambda:read_fields()[2]==1)
        until(lambda:"Local answers reviewed" in tree(sock))
        time.sleep(1.2)
        inspect(sock,"snap",str(out/"field-review.png"))
        print("PASS native required field, missing answer, save, confirmation and local review",flush=True)
with app("restart") as sock:
    go_library(sock)
    until(lambda:f"job-cancel-{draft_id}" in keys(sock))
    assert "Queued locally" in tree(sock)
    if args.field_review:
        until(lambda:"Local answers reviewed" in tree(sock))
        assert sql("SELECT reviewed FROM job_field_reviews WHERE draft_id=?",(draft_id,))==[(1,)]
        click(sock,f"job-fields-{draft_id}")
        until(lambda:"Three years" in tree(sock) and "Confirmed by you" in tree(sock))
        click(sock,f"job-field-close-{draft_id}")
        print("PASS native field review persistence after restart",flush=True)
    click(sock,f"job-cancel-{draft_id}")
    click(sock,f"job-cancel-confirm-{draft_id}")
    until(lambda:sql("SELECT status FROM job_application_drafts")==[("cancelled",)])
    assert "Cancelled locally" in tree(sock)
    until(lambda: f"job-cancel-confirm-{draft_id}" not in keys(sock))
    time.sleep(1.2)
    inspect(sock,"snap",str(out/"cancelled.png"))
    print("PASS restart persistence and explicit cancellation",flush=True)
assert sql("SELECT id,status FROM agent_runs ORDER BY id")==runs
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
print("PASS no new agent runs or credentials; database integrity",flush=True)
