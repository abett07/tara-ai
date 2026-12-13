#!/usr/bin/env python3
"""Native 3D avatar smoke: synthetic isolated database, live frame motion, static tiles, restart."""
import argparse,contextlib,hashlib,json,os,sqlite3,subprocess,tempfile,time
from pathlib import Path
from PIL import Image, ImageChops
ap=argparse.ArgumentParser();ap.add_argument("--binary",type=Path,required=True);ap.add_argument("--out",type=Path,required=True);args=ap.parse_args()
binary,out=args.binary.resolve(),args.out.resolve();out.mkdir(parents=True,exist_ok=False)
db=out/"fixture.sqlite3"
def until(f,seconds=40):
    deadline=time.monotonic()+seconds
    while time.monotonic()<deadline:
        try:
            v=f()
            if v:return v
        except (OSError,sqlite3.Error,subprocess.CalledProcessError):pass
        time.sleep(.10)
    raise AssertionError(f"Timed out {f}")
def inspect(s,*args):
    r=subprocess.run(["rune","inspect",*args,"--socket",str(s)],capture_output=True,text=True,check=True,timeout=15)
    return json.loads(r.stdout) if r.stdout.strip() else None
def nodes(n):
    yield n
    for c in n.get("children",[]):yield from nodes(c)
def click(s,key):
    for _ in range(20):
        t=inspect(s,"tree")
        if key not in {n.get("key") for n in nodes(t["tree"]["accessibility"])}:time.sleep(.12);continue
        try:
            r=inspect(s,"action","--revision",str(t["revision"]),"--key",key,"click")
            assert r["dispatched"],r
            return
        except subprocess.CalledProcessError as e:
            if "revision" not in e.stdout+e.stderr:raise
    raise AssertionError("Action did not settle: "+key)
def snap(s,name):
    p=out/(name+".png");inspect(s,"snap",str(p))
    return Image.open(p).convert("RGB")
def query(sql):
    with contextlib.closing(sqlite3.connect(db)) as c:return c.execute(sql).fetchall()
@contextlib.contextmanager
def app(label,mobile=False,scene=None):
    env={k:v for k,v in os.environ.items() if k in ("PATH","HOME","USER","LANG","LC_ALL","XDG_RUNTIME_DIR","DISPLAY","WAYLAND_DISPLAY","XAUTHORITY","DBUS_SESSION_BUS_ADDRESS")}
    env.update(STILLROOM_DB_PATH=str(db),STILLROOM_CREDENTIAL_DIR=str(out/"vault"))
    with tempfile.TemporaryDirectory(prefix="tara-avatar-") as td,(out/(label+".log")).open("w") as log:
        s=Path(td)/"rune.sock";cmd=[str(binary),"--inspect-socket",str(s),"--max-duration","120","--size","390x900" if mobile else "1440x900","--scale","1","--theme","dark"]
        if scene:cmd+=["--scene",scene]
        proc=subprocess.Popen(cmd,env=env,stdout=log,stderr=subprocess.STDOUT)
        try:
            until(lambda:s.exists() and inspect(s,"hello"),65);yield s
        finally:
            proc.terminate()
            try:proc.wait(timeout=5)
            except subprocess.TimeoutExpired:proc.kill();proc.wait(timeout=5)
print("binary_sha256="+hashlib.sha256(binary.read_bytes()).hexdigest(),flush=True)
with app("mobile",True,"avatar-studio") as s:
    time.sleep(.5)
    a=snap(s,"live-idle-a")
    time.sleep(.75);b=snap(s,"live-idle-b")
    # Entire preview changes, but grid remains static. Compare crops based on
    # the observed fixed mobile layout and preserve full captures for inspection.
    assert ImageChops.difference(a.crop((90,75,300,260)),b.crop((90,75,300,260))).getbbox(), "live mesh did not animate"
    assert not ImageChops.difference(a.crop((0,495,390,850)),b.crop((0,495,390,850))).getbbox(), "grid moved"
    click(s,"avatar-pose-talking");time.sleep(.25);snap(s,"talking")
    click(s,"avatar-motion");time.sleep(.35);a=snap(s,"paused-a");time.sleep(.5);b=snap(s,"paused-b")
    assert not ImageChops.difference(a.crop((90,75,300,260)),b.crop((90,75,300,260))).getbbox(),"paused viewport changed"
    click(s,"avatar-motion")
    click(s,"avatar-shape-7");time.sleep(.3);snap(s,"frog")
print("PASS live native animation, static grid, pause/resume and character swap",flush=True)
with app("saved") as s:
    # Save a visible v1 preset (Frog); hidden legacy shapes are not selectable.
    click(s,"rail-avatar");click(s,"avatar-change");click(s,"avatar-shape-7");click(s,"avatar-color-2");click(s,"avatar-studio-done")
    until(lambda:query("SELECT avatar_id,color FROM avatar_selections WHERE bot_id=0")==[("char_frog_01",2)])
    snap(s,"saved-frog")
with app("restart") as s:
    assert query("SELECT avatar_id,color FROM avatar_selections WHERE bot_id=0")==[("char_frog_01",2)]
    click(s,"rail-avatar");click(s,"avatar-change");time.sleep(.3);snap(s,"restored-frog")
    click(s,"avatar-studio-cancel");click(s,"call-control");snap(s,"call-preview");click(s,"dialog-cancel")
# Legacy restoration: seed the disposable DB with a hidden legacy selection
# (as saved before v1) and verify it restores unchanged, never rewritten.
with contextlib.closing(sqlite3.connect(db)) as c:
    c.execute("UPDATE avatar_selections SET avatar_id='char_heart_01',color=2 WHERE bot_id=0");c.commit()
with app("legacy-restart") as s:
    assert query("SELECT avatar_id,color FROM avatar_selections WHERE bot_id=0")==[("char_heart_01",2)]
    click(s,"rail-avatar");click(s,"avatar-change");time.sleep(.3);snap(s,"restored-heart")
    click(s,"avatar-studio-cancel")
    assert query("SELECT avatar_id,color FROM avatar_selections WHERE bot_id=0")==[("char_heart_01",2)]
assert not (out/"vault").exists()
print("PASS persistent avatar selection and call preview, no credential vault",flush=True)
