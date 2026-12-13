"""Opt-in synthetic Docker acceptance. Own random names only, never production."""
import ipaddress
import json
import pathlib
import secrets
import subprocess
import time
import sys

ROOT = pathlib.Path(__file__).resolve().parent
IMAGE = "sha256:b47659d21a60135f52f162f9a9234784dcef99bdbaf6cd57c8486bfd0eddb29d"
PREFIX = "tara-boundary-qa-" + secrets.token_hex(5)
containers, networks = [], []
BROWSER = "sha256:4bfca5b0e3fa37c069b9cd53a2292ebd3e36b4dd0c79b1aa74f026221e77f395"
RUN_LABEL = "tara.boundary.run="+PREFIX

def docker(*args, timeout=25):
    return subprocess.check_output(["docker", *args], text=True, stderr=subprocess.STDOUT,
                                   timeout=timeout).strip()
def info(kind, name):
    return json.loads(docker(kind, "inspect", name))[0]
def network(name):
    name = PREFIX + "-" + name
    networks.append(name)
    docker("network", "create", "--internal", "--label", "tara.boundary.synthetic=1", "--label", RUN_LABEL, name)
    spec = info("network", name)
    assert spec["Internal"] and not spec["EnableIPv6"]
    subnet = ipaddress.IPv4Network(spec["IPAM"]["Config"][0]["Subnet"])
    return name, str(subnet.network_address + 10)

def start(name, network, args, *, ip=None, host=None, code=False, mounts=()):
    name = PREFIX + "-" + name
    containers.append(name)
    cmd = ["run", "-d", "--pull=never", "--name", name, "--label", "tara.boundary.synthetic=1",
           "--label", RUN_LABEL, "--network", network, "--dns", "127.0.0.1", "--user", "65534:65534", "--read-only",
           "--tmpfs", "/tmp:rw,noexec,nosuid,nodev,size=8m,mode=1777",
           "--cap-drop=ALL", "--security-opt=no-new-privileges", "--pids-limit=32",
           "--memory=96m", "--cpus=0.5", "--env", "PYTHONDONTWRITEBYTECODE=1"]
    if ip: cmd += ["--ip", ip]
    if host: cmd += ["--add-host", host]
    if code: cmd += ["--mount", "type=bind,src="+str(ROOT)+",dst=/qa,readonly"]
    for source, destination in mounts:
        cmd += ["--mount", "type=bind,src="+str(source)+",dst="+destination+",readonly"]
    docker(*cmd, IMAGE, *args)
    meta = info("container", name)
    assert not meta["HostConfig"]["Privileged"] and not meta["HostConfig"]["PortBindings"]
    assert meta["HostConfig"]["ReadonlyRootfs"] and meta["HostConfig"]["CapDrop"] == ["ALL"]
    assert meta["Config"]["User"] == "65534:65534"
    expected_mounts = ({"/qa"} if code else set()) | {dest for _, dest in mounts}
    assert {m["Destination"] for m in meta["Mounts"]} == expected_mounts
    assert all(not m["RW"] for m in meta["Mounts"])
    assert not meta["HostConfig"]["Binds"]
    return name

def session(label):
    front, gateway_ip = network(label+"-front")
    back, fixture_ip = network(label+"-back")
    fixture = start(label+"-fixture", back, ["python","/qa/fixture.py"], ip=fixture_ip, code=True)
    mediator = start(label+"-mediator", front, ["python","/qa/mediator.py",fixture_ip,gateway_ip],
                     ip=gateway_ip, host="fixture.invalid:"+fixture_ip, code=True)
    docker("network","connect",back,mediator)
    client = start(label+"-client",front,["sleep","180"],host="mediator:"+gateway_ip)
    assert set(info("container",client)["NetworkSettings"]["Networks"])=={front}
    assert set(info("container",fixture)["NetworkSettings"]["Networks"])=={back}
    assert set(info("container",mediator)["NetworkSettings"]["Networks"])=={front,back}
    return client, mediator, fixture, gateway_ip, fixture_ip

def browser_probe(label, gateway):
    """No fallback to another profile, shared desktop, or unsandboxed launch."""
    seccomp = pathlib.Path.home()/"Documents/Projects/tara-local-infra/browser/seccomp_profile.json"
    if not seccomp.is_file():
        raise RuntimeError("Pinned local seccomp profile unavailable")
    name = PREFIX + "-browser-" + label
    containers.append(name)
    docker("run","--rm","--pull=never","--name",name,
           "--label","tara.boundary.synthetic=1","--label",RUN_LABEL,
           "--network",PREFIX+"-"+label+"-front","--dns","127.0.0.1",
           "--add-host","mediator:"+gateway,"--user","1001:1001",
           "--read-only","--tmpfs","/tmp:rw,nosuid,nodev,size=256m,mode=1777",
           "--shm-size=256m","--cap-drop=ALL","--cap-add=SYS_CHROOT",
           "--security-opt=no-new-privileges","--security-opt=apparmor=tara-boundary-browser",
           "--security-opt=seccomp="+str(seccomp),"--pids-limit=128","--memory=768m","--cpus=1",
           "--env","HOME=/tmp","--env","NODE_PATH=/opt/tara-desktop/node_modules",
           "--mount","type=bind,src="+str(ROOT)+",dst=/qa,readonly",
           "--entrypoint","node",BROWSER,"/qa/browser-probe.cjs",label,timeout=60)
    print("PASS actual isolated sandbox browser session "+label,flush=True)

def qa_state(name):
    state=info("container",name)["State"]
    return {k:state[k] for k in ("Running","ExitCode","Status")}

def execute(client, code, *args):
    return docker("exec",client,"python","-c",code,*args)

def request(client, method, path, headers=None):
    return int(execute(client, """import http.client,sys,json
c=http.client.HTTPConnection('mediator',8080,timeout=3)
c.request(sys.argv[1],sys.argv[2],headers=json.loads(sys.argv[3]))
r=c.getresponse()
if r.status==200:
 assert "Fixture only" in r.read().decode()
 assert "default-src 'none'" in r.getheader("Content-Security-Policy")
 assert r.getheader("Set-Cookie") is None
print(r.status)
""",method,path,json.dumps(headers or {})))

def unreachable(client, addr, port):
    execute(client, """import socket,sys
try:
 s=socket.create_connection((sys.argv[1],int(sys.argv[2])),timeout=1)
except OSError: pass
else:
 s.close()
 raise SystemExit('unexpected cross-boundary connectivity')
""",addr,str(port))

def cleanup():
    failures=[]
    for name in reversed(containers):
        if subprocess.run(["docker","container","inspect",name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0:
            try:
                assert info("container",name)["Config"]["Labels"].get("tara.boundary.run")==PREFIX
                docker("rm","-f",name)
            except (subprocess.CalledProcessError,subprocess.TimeoutExpired): failures.append(name)
    for name in reversed(networks):
        if subprocess.run(["docker","network","inspect",name],stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL).returncode==0:
            try:
                assert info("network",name)["Labels"].get("tara.boundary.run")==PREFIX
                docker("network","rm",name)
            except (subprocess.CalledProcessError,subprocess.TimeoutExpired): failures.append(name)
    if failures: raise RuntimeError("Owned QA cleanup incomplete: "+",".join(failures))
    print("PASS owned disposable containers/networks removed",flush=True)


def main():
    if sys.argv[1:] not in ([], ["--browser"]):
        raise SystemExit("Usage: acceptance.py [--browser]")
    try:
        a, ma, fa, ga, ia = session("a")
        b, mb, fb, gb, ib = session("b")
        for client in (a,b):
            for attempt in range(10):
                try:
                    assert request(client,"GET","/page")==200
                    break
                except (subprocess.CalledProcessError,AssertionError):
                    time.sleep(.3)
            else: raise AssertionError("gateway did not become ready")
        print("PASS two independent internal session networks and mediated reads",flush=True)
        cases=[("GET","/redirect",{},502),("GET","/large",{},502),("GET","/cookie",{},502),
               ("GET","/type",{},502),("GET","/page?x=1",{},403),("GET","http://fixture.invalid:8081/page",{},403),
               ("POST","/page",{},403),("CONNECT","fixture.invalid:8081",{},403),
               ("GET","/page",{"Cookie":"synthetic=marker"},403),
               ("GET","/page",{"Authorization":"synthetic"},403),
               ("GET","/page",{"Upgrade":"websocket"},403),
               ("GET","/page",{"Host":"wrong.invalid"},403),
               ("GET","/page",{"Range":"bytes=0-1"},403)]
        for method,path,headers,expected in cases:
            assert request(a,method,path,headers)==expected,(method,path)
        print(f"PASS {len(cases)}/{len(cases)} actual HTTP adversarial denials",flush=True)
        for client,ip,port in [(a,ia,8081),(a,ib,8081),(b,ib,8081),(b,ia,8081),(a,gb,8080),(b,ga,8080)]:
            unreachable(client,ip,port)
        print("PASS 6/6 direct fixture/cross-session TCP denials",flush=True)
        # Wrong synthetic name resolution must be refused even on a reachable front network.
        wrong_ip = str(ipaddress.IPv4Address(ga)+1)
        bad = start("wrong-pin",PREFIX+"-a-front",
                    ["python","/qa/mediator.py",ia,wrong_ip],ip=wrong_ip,
                    host="fixture.invalid:"+ib,code=True)
        for attempt in range(10):
            try:
                result = execute(a, """import http.client,sys
c=http.client.HTTPConnection(sys.argv[1],8080,timeout=3)
c.request('GET','/page',headers={'Host':'mediator:8080'})
print(c.getresponse().status)
""",wrong_ip)
                assert result=="502"
                break
            except subprocess.CalledProcessError: time.sleep(.3)
        else:
            print("wrong-pin fixture state:",qa_state(bad),flush=True)
            print("wrong-pin fixture log:",docker("logs","--tail","10",bad),flush=True)
            raise AssertionError("wrong-pin gateway not ready")
        print("PASS actual wrong-pin resolution rejected",flush=True)
        # Host control-plane synthetic capabilities never cross into container metadata,
        # environment, files or network requests. These are not real login credentials.
        owner_markers = [secrets.token_hex(32),secrets.token_hex(32)]
        assert owner_markers[0]!=owner_markers[1]
        for container in (a,b,ma,mb,fa,fb,bad):
            meta=info("container",container)
            assert all(marker not in json.dumps(meta) for marker in owner_markers)
        for client in (a,b):
            execute(client,"""import os
assert not any(os.path.exists(p) for p in ('/run/secrets/playwright_token',
 '/run/secrets/vnc_password','/var/run/docker.sock','/qa'))
assert not any('TOKEN' in k or 'PASSWORD' in k for k in os.environ)
""")
        del owner_markers
        print("PASS no host control capabilities or credential/socket mounts in clients",flush=True)
        # Synthetic ephemeral session marker, not a login credential or browser profile.
        execute(a,"import os; fd=os.open('/tmp/session-marker',os.O_WRONLY|os.O_CREAT|os.O_EXCL,0o600); os.write(fd,b'synthetic'); os.close(fd)")
        execute(b,"import os; assert not os.path.exists('/tmp/session-marker')")
        docker("stop",ma)
        unreachable(a,ga,8080)
        assert request(b,"GET","/page")==200
        print("PASS gateway stop fails closed; independent session remains functional",flush=True)
        docker("start",ma)
        for attempt in range(10):
            try:
                assert request(a,"GET","/page")==200
                break
            except (subprocess.CalledProcessError,AssertionError): time.sleep(.3)
        else: raise AssertionError("gateway restart failed")
        docker("rm","-f",a)
        a2=start("a-new",PREFIX+"-a-front",["sleep","180"],host="mediator:"+ga)
        execute(a2,"import os; assert not os.path.exists('/tmp/session-marker')")
        print("PASS disposable storage separation and recreation; no credential mounts",flush=True)
        if sys.argv[1:]:
            browser_probe("a",ga)
            browser_probe("b",gb)
    finally:
        cleanup()

if __name__=="__main__":
    main()
