"""Opt-in, synthetic-only TLS boundary acceptance; no external requests."""
import hashlib
import pathlib
import secrets
import ssl
import subprocess
import tempfile
import time

import acceptance as qa

def certificate(folder, name):
    folder.mkdir(mode=0o755)
    cert, key = folder/"cert.pem",folder/"key.pem"
    subprocess.run(["openssl","req","-x509","-newkey","rsa:2048","-nodes","-days","1",
                    "-subj","/CN="+name,"-addext","subjectAltName=DNS:"+name,
                    "-keyout",str(key),"-out",str(cert)],check=True,
                    stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL)
    # Synthetic key only, under a host-private temporary parent. Mounted only
    # inside its own disposable fixture, never client or gateway.
    key.chmod(0o444)
    cert.chmod(0o444)
    return hashlib.sha256(ssl.PEM_cert_to_DER_cert(cert.read_text())).hexdigest()

def session(label, root, *, server_name="fixture.invalid", wrong_digest=False, wrong_ca=False):
    home=root/label
    home.mkdir(mode=0o755)
    fixture_dir=home/"fixture"
    digest=certificate(fixture_dir,server_name)
    authority=home/"authority"
    authority.mkdir(mode=0o755)
    if wrong_ca:
        other=home/"other"
        certificate(other,"fixture.invalid")
        trust=other/"cert.pem"
    else:
        trust=fixture_dir/"cert.pem"
    (authority/"ca.pem").write_bytes(trust.read_bytes())
    (authority/"ca.pem").chmod(0o444)
    generation=secrets.token_hex(16)
    expiry=int(time.time())+250
    grant=authority/"grant"
    grant.write_text(f"{generation} {expiry}\n")
    grant.chmod(0o444)
    front, gateway_ip=qa.network(label+"-front")
    back, fixture_ip=qa.network(label+"-back")
    fixture=qa.start(label+"-fixture",back,["python","/qa/fixture.py","/fixture/cert.pem","/fixture/key.pem"],
                     ip=fixture_ip,code=True,mounts=((fixture_dir,"/fixture"),))
    mediator=qa.start(label+"-mediator",front,["python","/qa/tls_mediator.py",fixture_ip,gateway_ip,
                        "/authority/ca.pem","0"*64 if wrong_digest else digest,"/authority/grant",generation],
                        ip=gateway_ip,host="fixture.invalid:"+fixture_ip,code=True,mounts=((authority,"/authority"),))
    qa.docker("network","connect",back,mediator)
    client=qa.start(label+"-client",front,["sleep","240"],host="mediator:"+gateway_ip)
    assert set(qa.info("container",client)["NetworkSettings"]["Networks"])=={front}
    assert set(qa.info("container",fixture)["NetworkSettings"]["Networks"])=={back}
    assert set(qa.info("container",mediator)["NetworkSettings"]["Networks"])=={front,back}
    return client,mediator,fixture,gateway_ip,fixture_ip,grant

def ready(client,expected):
    for _ in range(15):
        try:
            assert qa.request(client,"GET","/page")==expected
            return
        except (subprocess.CalledProcessError,AssertionError):
            time.sleep(.3)
    raise AssertionError("TLS gateway readiness/status")

def main():
    with tempfile.TemporaryDirectory(prefix="tls-synthetic-",dir=pathlib.Path(__file__).resolve().parents[4]) as tmp:
        root=pathlib.Path(tmp)
        try:
            a,ma,fa,ga,ia,grant=session("good",root)
            ready(a,200)
            qa.unreachable(a,ia,8081)
            print("PASS TLS authenticated pinned upstream; direct client-to-fixture denied",flush=True)
            for path in ("/redirect","/cookie","/large","/type","/short"):
                assert qa.request(a,"GET",path)==502,path
            for method,path,headers in (("POST","/page",{}),("CONNECT","fixture.invalid:8081",{}),
                                        ("GET","/page",{"Authorization":"synthetic"})):
                assert qa.request(a,method,path,headers)==403
            print("PASS 8/8 TLS response and request denials",flush=True)
            elapsed=float(qa.execute(a,"""import http.client,time
start=time.monotonic()
c=http.client.HTTPConnection('mediator',8080,timeout=4)
c.request('GET','/slow')
assert c.getresponse().status==502
print(time.monotonic()-start)
"""))
            assert 1.0<elapsed<3,elapsed
            print("PASS hard wall deadline against drip stream",flush=True)
            for label,options in (("bad-pin",{"wrong_digest":True}),
                                  ("bad-host",{"server_name":"wrong.invalid"}),
                                  ("bad-ca",{"wrong_ca":True})):
                client,*_=session(label,root,**options)
                ready(client,502)
                print("PASS "+label+" TLS rejection",flush=True)
            # A removed grant denies the next call and cannot be restored in
            # the same mediator process. A restart with grant absent fails.
            original=grant.read_bytes()
            grant.unlink()
            assert qa.request(a,"GET","/page")==403
            grant.write_bytes(original)
            grant.chmod(0o444)
            assert qa.request(a,"GET","/page")==403
            grant.unlink()
            qa.docker("restart",ma)
            for _ in range(30):
                if not qa.info("container",ma)["State"]["Running"]:
                    break
                time.sleep(.1)
            else: raise AssertionError("absent-grant restart did not terminate")
            qa.unreachable(a,ga,8080)
            print("PASS revocation latch and absent-grant restart fails closed",flush=True)
            qa.execute(a,"""import os
assert not os.path.exists('/authority')
assert not os.path.exists('/fixture')
assert not os.path.exists('/run/secrets')
""")
            print("PASS fixture key and lease not mounted in client",flush=True)
        finally:
            qa.cleanup()
    print("PASS synthetic certificates and grant temporary directory removed",flush=True)
if __name__=="__main__":
    main()
