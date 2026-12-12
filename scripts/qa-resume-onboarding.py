#!/usr/bin/env python3
"""Native original resume import/export, profile edit and restart on disposable data."""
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
parser.add_argument("--review-fixture", type=Path, help="disposable synthetic DB emitted by resume_review test")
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

def until(check, seconds=30):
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
        proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "180", "--size", "390x900", "--scale", "1"],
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

root=Path(__file__).resolve().parent.parent
def tree(sock):
    return json.dumps(inspect(sock,"tree")["tree"]["accessibility"],ensure_ascii=False)
def keys(sock):
    return {n.get("key") for n in graph(inspect(sock,"tree")["tree"]["accessibility"])}
def go_library(sock):
    if "library" in keys(sock):
        click(sock,"library")
    else:
        click(sock,"app-menu")
        click(sock,"menu-library")
    until(lambda:"candidate-edit" in keys(sock))
def choose_file(sock,path):
    inspect(sock,"input",json.dumps([{"type":"file-dialog","path":str(path)}]))
def type_text(sock,key,value):
    inspect(sock,"input",json.dumps([{"focus_key":key},{"t":.15,"type":"type","text":value}]))
print("binary_sha256="+hashlib.file_digest(binary.open("rb"),"sha256").hexdigest(),flush=True)
with app("import") as sock:
    go_library(sock)
    originals={}
    for ext in ["pdf","docx"]:
        path=root/"assets/tools"/f"resume-fixture.{ext}"
        click(sock,"library-import")
        choose_file(sock,path)
        item=until(lambda:sql("SELECT library_id,sha256,body FROM library_original_documents WHERE name=?",(path.name,)))[0]
        file_id,digest,body=item
        assert body==path.read_bytes() and digest==hashlib.sha256(body).hexdigest()
        originals[ext]=file_id
        until(lambda:f"library-item-{file_id}" in keys(sock))
        click(sock,f"library-item-{file_id}")
        click(sock,f"library-original-{file_id}")
        target=out/f"exported.{ext}"
        choose_file(sock,target)
        until(lambda:target.exists() and target.stat().st_size==len(body))
        assert target.read_bytes()==body
        click(sock,f"library-original-{file_id}")
        choose_file(sock,target)
        time.sleep(.3)
        assert target.read_bytes()==body
    click(sock,f"job-resume-{originals['docx']}")
    resume_id,lib_id=until(lambda:sql("SELECT id,library_id FROM job_resume_versions"))[0]
    assert lib_id==originals["docx"]
    assert "resume-extract" in keys(sock)
    click(sock,"candidate-edit")
    type_text(sock,"candidate-field-0","Synthetic Candidate")
    type_text(sock,"candidate-field-2","Rust, SQLite")
    type_text(sock,"candidate-field-7","User-reviewed summary")
    click(sock,"candidate-save")
    candidate_id,raw=until(lambda:sql("SELECT id,facts FROM job_candidate_versions"))[0]
    fields=json.loads(raw)
    assert len(fields)==8 and fields[7]=="User-reviewed summary"
    until(lambda:"Profile completeness: 43%" in tree(sock))
    time.sleep(1.2)
    inspect(sock,"snap",str(out/"profile.png"))
    print("PASS native PDF/DOCX original retention and byte-exact export, profile Summary and completeness",flush=True)
with app("restart") as sock:
    go_library(sock)
    assert sql("SELECT id FROM job_candidate_versions")==[(candidate_id,)]
    until(lambda:"Profile completeness: 43%" in tree(sock))
    click(sock,f"library-item-{originals['docx']}")
    click(sock,f"library-remove-{originals['docx']}")
    click(sock,f"library-confirm-{originals['docx']}")
    until(lambda:sql("SELECT library_id FROM library_original_documents")==[(originals["pdf"],)])
    until(lambda:"Missing or changed" in tree(sock))
    print("PASS restart, removal of original and selected resume invalidation",flush=True)
assert sql("SELECT count(*) FROM agent_runs")==[(0,)]
assert sql("PRAGMA integrity_check")==[("ok",)]
assert sql("PRAGMA foreign_key_check")==[]
assert not (out/"credentials").exists()
print("PASS no model dispatch, no credentials, database integrity",flush=True)
if args.review_fixture:
    # Separate fixture created by real approval/claim test with a synthetic
    # completion, not a provider call. Never accept an owner database.
    fixture=args.review_fixture.resolve()
    assert fixture.name=="synthetic.sqlite3"
    review_db=out/"review.sqlite3"
    with contextlib.closing(sqlite3.connect(fixture.as_uri()+"?mode=ro",uri=True)) as source,contextlib.closing(sqlite3.connect(review_db)) as dest:
        assert source.execute("SELECT chatgpt_client,model FROM settings").fetchall()==[("synthetic-registration","synthetic-model")]
        assert source.execute("SELECT status FROM agent_runs ORDER BY id").fetchall()==[("denied",),("completed",)]
        source.backup(dest)
    review_db.chmod(0o600)
    db=review_db
    completed_id=sql("SELECT id FROM agent_runs WHERE status='completed'")[0][0]
    prior=sql("SELECT id,facts FROM job_candidate_versions")
    with app("review") as sock:
        # At this width the mobile Profile button opens Activity.
        if "activity-tab-1" not in keys(sock):
            click(sock,"mobile-profile")
        click(sock,"activity-tab-1")
        until(lambda:f"run-{completed_id}-review-resume" in keys(sock))
        assert "Synthetic Candidate" in tree(sock)
        click(sock,f"run-{completed_id}-review-resume")
        until(lambda:"candidate-field-7" in keys(sock))
        assert "Rust & SQLite" in tree(sock) and "Previous experience" in tree(sock)
        assert sql("SELECT id,facts FROM job_candidate_versions")==prior
        type_text(sock,"candidate-field-7","Reviewed native summary")
        click(sock,"candidate-save")
        version,raw=until(lambda:(r if len(r:=sql("SELECT id,facts FROM job_candidate_versions ORDER BY id DESC"))==2 else None))[0]
        assert json.loads(raw)[7]=="Reviewed native summary"
        assert sql("SELECT run_id FROM job_candidate_extractions WHERE candidate_version=?",(version,))==[(completed_id,)]
        until(lambda:"Profile completeness: 57%" in tree(sock))
        time.sleep(1.2)
        inspect(sock,"snap",str(out/"reviewed-profile.png"))
    assert sql("SELECT status FROM agent_runs ORDER BY id")==[("denied",),("completed",)]
    assert not (out/"credentials").exists()
    print("PASS native AI suggestion review, preserved existing facts, explicit save and extraction provenance (synthetic completed run)",flush=True)
