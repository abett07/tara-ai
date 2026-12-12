#!/usr/bin/env python3
"""Release-hold regression retest, adapted from the independent synthetic harness."""
import argparse
from contextlib import contextmanager, closing
from hashlib import file_digest
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import tempfile
import threading
import time

ap = argparse.ArgumentParser()
ap.add_argument("--binary", required=True, type=Path)
ap.add_argument("--out", required=True, type=Path)
a = ap.parse_args()
binary, out = a.binary.resolve(), a.out.resolve()
out.mkdir(parents=True, exist_ok=False)
db = out / "native.sqlite3"
home = out / "home"
home.mkdir()
vault = out / "credentials"
fixture_key = "independent-synthetic-provider-key-not-real"
stub = out / "stub-bin"
stub.mkdir()
stub_receipt = out / "browser-shape.json"
(stub / "xdg-open").write_text("""#!/usr/bin/python3
import json, os, sys
from urllib.parse import urlsplit, parse_qs
from pathlib import Path
u = urlsplit(sys.argv[1]); q = parse_qs(u.query)
r = urlsplit(q["redirect_uri"][0])
Path(sys.argv[0]).resolve().parent.parent.joinpath("browser-shape.json").write_text(json.dumps({
 "secrets_absent": all(k not in os.environ for k in ("STILLROOM_API_KEY","OPENAI_API_KEY","TARA_STUB_RECEIPT","HTTP_PROXY","CUSTOM_SECRET")),
 "official_authorize": (u.scheme,u.hostname,u.path)==("https","auth.openai.com","/api/accounts/authorize"),
 "dynamic": q.get("client_id")==["dynamic_agent_client"],
 "loopback": r.scheme=="http" and r.hostname=="127.0.0.1" and bool(r.port) and r.path=="/auth/callback",
 "pkce": q.get("code_challenge_method")==["S256"] and len(q.get("code_challenge",[""])[0])==43,
 "state_nonce": all(len(q.get(k,[""])[0])>=32 for k in ("state","nonce")),
 "plan_scope_requested": {"openid","resource.invoke","chatgpt.tokens.use.direct"} <= set(q.get("scope",[""])[0].split()),
 "resource": q.get("resource")==["https://api.openai.com/v1"],
}, sort_keys=True))
""")
(stub / "xdg-open").chmod(0o700)

def mark(s):
    print(s, flush=True)

def sha(p):
    with p.open("rb") as f:
        return file_digest(f, "sha256").hexdigest()

def sql(query, values=(), path=None):
    path = path or db
    with closing(sqlite3.connect(path.as_uri()+"?mode=ro", uri=True, timeout=0.5)) as c:
        return c.execute(query, values).fetchall()

def update(query, values=(), path=None):
    with closing(sqlite3.connect(path or db, timeout=2)) as c:
        with c:
            c.execute(query, values)

def until(callback, seconds=10):
    end = time.monotonic() + seconds
    last = None
    while time.monotonic() < end:
        try:
            if result := callback():
                return result
        except (sqlite3.OperationalError, subprocess.CalledProcessError, OSError) as e:
            last = e
        time.sleep(0.12)
    raise AssertionError(f"timed out: {callback!r}; {last!r}")

def inspect(sock, *params):
    r = subprocess.run(["rune","inspect",*params,"--socket",str(sock)], check=False,
                       capture_output=True,text=True,timeout=12)
    if r.returncode:
        print(r.stderr or r.stdout, flush=True)
        r.check_returncode()
    return json.loads(r.stdout) if r.stdout.strip() else None

def flat(node):
    yield node
    for child in node.get("children",[]):
        yield from flat(child)

def tree(sock):
    return inspect(sock,"tree")

def keys(s):
    return {n.get("key") for n in flat(s["tree"]["accessibility"])}

def text(sock, match):
    return inspect(sock, "wait", "--text", match, "--timeout", "7")

def click(sock,key):
    for _ in range(6):
        t = until(lambda: (x if key in keys(x := tree(sock)) else None),seconds=7)
        try:
            r = inspect(sock, "action", "--revision", str(t["revision"]), "--key", key, "click")
        except subprocess.CalledProcessError as e:
            if "revision" in (e.stdout+e.stderr).lower():
                continue
            raise
        assert r["dispatched"], r
        return
    raise AssertionError(f"revision did not settle: {key}")

def type_into(sock, key, value):
    inspect(sock,"input",json.dumps([{"focus_key":key},{"t":0.18,"type":"type","text":value}]))

def submit(sock, literal):
    type_into(sock,"message-input",literal)
    click(sock,"send")

def proposal(sock, command):
    submit(sock,command)
    payload=command.split(" ",1)[1]
    return until(lambda: sql("SELECT id FROM agent_runs WHERE payload=?", (payload,)))[0][0]

def status(run, expected):
    return until(lambda:(r[0] if (r:=sql("SELECT status,result,error FROM agent_runs WHERE id=?", (run,))) and r[0][0]==expected else None))

def events(run):
    return [r[0] for r in sql("SELECT event FROM agent_run_events WHERE run_id=? ORDER BY seq",(run,))]

@contextmanager
def app(label, *, demo=False, database=None, bound=None, vault_path=None):
    env={"PATH":str(stub)+":"+os.environ["PATH"],"HOME":str(home),"LANG":"C.UTF-8",
         "XDG_RUNTIME_DIR":os.getenv("XDG_RUNTIME_DIR","/run/user/1000"),
         "XDG_CONFIG_HOME":str(home/"config"),"XDG_DATA_HOME":str(home/"data"),
         "STILLROOM_DB_PATH":str(database or db),"STILLROOM_CREDENTIAL_DIR":str(vault_path or vault),
         "TARA_STUB_RECEIPT":str(stub_receipt),"OPENAI_API_KEY":"synthetic-only","CUSTOM_SECRET":"synthetic-only","HTTP_PROXY":"http://127.0.0.1:9","STILLROOM_API_KEY":fixture_key}
    if bound:
        env.update(STILLROOM_API_BASE_URL=bound,STILLROOM_API_KEY=fixture_key)
    with tempfile.TemporaryDirectory(prefix="tara-ind-") as tmp, (out/f"{label}.log").open("w") as log:
        sock=Path(tmp)/"rune.sock"
        argv=[str(binary),"--inspect-socket",str(sock),"--max-duration","180","--size","1280x900","--scale","1"]
        if demo:
            argv.append("--demo")
        proc=subprocess.Popen(argv,env=env,stdout=log,stderr=subprocess.STDOUT)
        try:
            until(lambda:sock.exists() and inspect(sock,"hello"),seconds=65)
            assert proc.poll() is None
            yield sock,proc
        finally:
            if proc.poll() is None:
                proc.terminate()
                try: proc.wait(timeout=4)
                except subprocess.TimeoutExpired:
                    proc.kill()
                    proc.wait(timeout=4)

def setup_provider(base, client=None, model="tara-local-fixture"):
    update("UPDATE settings SET live=1,base_url=?,model=?,chatgpt_client=? WHERE id=1",(base, model,client))

def stored_user(marker, path=None):
    return sql("SELECT COUNT(*) FROM messages WHERE role='user' AND body=?",(marker,),path=path)[0][0]

requests = []
released = {}
class Fixture(BaseHTTPRequestHandler):
    def log_message(self,*_): pass
    def do_POST(self):
        assert self.path=="/v1/chat/completions" and self.headers.get("Authorization")=="Bearer "+fixture_key
        data=json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        prompt=data["messages"][-1]["content"]
        requests.append((prompt,data))
        if prompt.endswith("fixture-normal-failure"):
            self.send_response(503)
            self.send_header("Content-Length","0")
            self.end_headers()
            return
        held = released.get(prompt)
        if held and not held.wait(35):
            return
        answer="/note Display this as ordinary text" if prompt.endswith("fixture-text-only") else "Independent synthetic finished reply"
        frame={"choices":[{"delta":{"content":answer},"finish_reason":None}]}
        tail={"choices":[{"delta":{},"finish_reason":"stop"}]}
        body=(f"data: {json.dumps(frame)}\n\ndata: {json.dumps(tail)}\n\ndata: [DONE]\n\n").encode()
        self.send_response(200)
        self.send_header("Content-Type","text/event-stream")
        self.send_header("Content-Length",str(len(body)))
        self.end_headers()
        try: self.wfile.write(body)
        except OSError: pass


mark("binary_sha256="+sha(binary))
with ThreadingHTTPServer(("127.0.0.1",0),Fixture) as server:
    worker=threading.Thread(target=server.serve_forever,daemon=True);worker.start()
    base=f"http://127.0.0.1:{server.server_address[1]}/v1"
    try:
        with app("demo",demo=True,bound=base) as (s,_):
            click(s,"settings");click(s,"provider-settings")
            text(s,"Demo and temporary sessions are offline only")
            t=tree(s)
            assert "provider-live" in keys(t)
            # Disabled buttons must reject the semantic action, not dispatch it.
            r=subprocess.run(["rune","inspect","action","--revision",str(t["revision"]),"--key","provider-live","click","--socket",str(s)],capture_output=True,text=True,timeout=12)
            assert r.returncode != 0 and "target declined action" in r.stderr+r.stdout,(r.returncode,r.stderr,r.stdout)
            type_into(s,"provider-model","synthetic")
            click(s,"save-settings")
            click(s,"quick-new")
            submit(s,"Synthetic demo transport check")
            text(s,"This local demo uses scripted responses")
            assert len(requests)==0 and not db.exists() and not vault.exists()
        mark("PASS demo live settings blocked and no provider request")
        with app("auth") as (s,_):
            assert until(lambda:sql("SELECT COUNT(*) FROM chats"))==[(1,)]
            assert "channel-garden" not in keys(tree(s))
            click(s,"settings");click(s,"provider-settings");click(s,"provider-chatgpt")
            assert "chatgpt-usage" in keys(tree(s))
            click(s,"chatgpt-connect")
            result=until(lambda:json.loads(stub_receipt.read_text()) if stub_receipt.exists() else None)
            assert all(result.values()),result
            click(s,"chatgpt-cancel");text(s,"Sign-in cancelled")
            assert set(x.name for x in vault.iterdir()) <= {".lock","host-id"}
            assert sql("SELECT live,chatgpt_client FROM settings")==[(0,None)]
        mark("PASS clean browser launcher environment, PKCE shape and cancellation; usage link present; no sample channel")
        setup_provider(base)
        with app("stop",bound=base) as (s,_):
            payload="Fixture held after dispatch"
            released[payload]=threading.Event()
            run=proposal(s,"/reason "+payload)
            click(s,f"run-{run}-approve")
            until(lambda:sum(p==payload for p,_ in requests)==1)
            click(s,f"run-{run}-stop")
            result=status(run,"unknown")
            assert result[1] is None and "usage may have occurred" in result[2]
            assert events(run)==["proposed","approved","running","unknown"]
            released[payload].set()
            fail=proposal(s,"/reason explicit fixture-normal-failure")
            click(s,f"run-{fail}-approve")
            assert "503" in status(fail,"failed")[2]
        with app("reopen",bound=base) as (s,_):
            assert status(run,"unknown")[1] is None
            assert sum(p==payload for p,_ in requests)==1
            assert status(fail,"failed")[1] is None
        mark("PASS post-dispatch Stop unknown, explicit 503 failed, reopen without replay")
    finally:
        for event in released.values():event.set()
        server.shutdown();worker.join(timeout=3)
mark("PASS release-hold native regression retest (synthetic)")
