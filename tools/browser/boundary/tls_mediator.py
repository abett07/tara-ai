"""Synthetic TLS-only upstream and host-controlled, nonrenewable read lease.

No public mode. No user credentials. The local HTTP frontend is an isolated
fixture display, not an authenticated production control plane.
"""
import contextlib
import hashlib
import http.client
import os
import pathlib
import re
import signal
import socket
import ssl
import stat
import sys
import time

from mediator import Denied, Handler, Server, HOST, PORT, PATHS, checked_pin, fetch

@contextlib.contextmanager
def deadline(seconds):
    """Main-thread-only hard wall budget; nested scopes cannot extend outer."""
    previous = signal.getsignal(signal.SIGALRM)
    remaining, interval = signal.getitimer(signal.ITIMER_REAL)
    start = time.monotonic()
    if interval:
        raise RuntimeError("periodic timer unsupported")
    def expired(*_):
        raise TimeoutError("synthetic wall deadline")
    signal.signal(signal.SIGALRM, expired)
    signal.setitimer(signal.ITIMER_REAL, min(seconds, remaining) if remaining else seconds)
    try:
        yield
    finally:
        signal.setitimer(signal.ITIMER_REAL, 0)
        signal.signal(signal.SIGALRM, previous)
        if remaining:
            signal.setitimer(signal.ITIMER_REAL, max(.000001, remaining-(time.monotonic()-start)))

class PinnedTLS(http.client.HTTPSConnection):
    def __init__(self, address, context, digest):
        super().__init__(address, PORT, timeout=2, context=context)
        self.expected = digest
    def connect(self):
        raw = socket.create_connection((self.host, self.port), timeout=2)
        try:
            if raw.getpeername()[0] != self.host:
                raise Denied()
            # SNI and hostname verification use the fixed fixture hostname;
            # TCP uses only the validated numeric IP, without another DNS lookup.
            self.sock = self._context.wrap_socket(raw, server_hostname=HOST)
            if hashlib.sha256(self.sock.getpeercert(binary_form=True)).hexdigest() != self.expected:
                raise Denied()
        except BaseException:
            if self.sock is not None:
                self.sock.close()
            raw.close()
            raise

class Lease:
    """Host-controlled synthetic grant, read-only mount. Any invalidity latches closed.
    Restart requires a present unexpired exact grant; removal is not renewable.
    """
    def __init__(self, path, generation):
        self.path = pathlib.Path(path)
        self.generation = generation
        self.revoked = False
        self.expiry = None
        self.monotonic_expiry = None
        if not re.fullmatch(r"[a-f0-9]{32}", generation):
            raise Denied()
        self.check()
    def check(self):
        if self.revoked:
            raise Denied()
        try:
            fd = os.open(self.path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
            with os.fdopen(fd, "rb") as f:
                info = os.fstat(f.fileno())
                if not stat.S_ISREG(info.st_mode) or info.st_size > 80 or info.st_mode & 0o022:
                    raise Denied()
                value = f.read(81).decode("ascii")
            match = re.fullmatch(r"([a-f0-9]{32}) ([0-9]{10})\n", value)
            if not match or match[1] != self.generation:
                raise Denied()
            expiry = int(match[2])
            if not time.time() < expiry <= time.time()+300:
                raise Denied()
            if self.expiry is not None and expiry != self.expiry:
                raise Denied()
            if self.monotonic_expiry is None:
                self.monotonic_expiry = time.monotonic() + (expiry-time.time())
            if time.monotonic() >= self.monotonic_expiry:
                raise Denied()
            self.expiry = expiry
        except (OSError, UnicodeError, ValueError, Denied):
            self.revoked = True
            raise Denied() from None

class TLSHandler(Handler):
    def do_GET(self):
        # Check before entering any network path. Handler.fetch checks again
        # before emitting response; revoke cannot recall already-sent bytes.
        try:
            self.server.lease.check()
        except Denied:
            self.reject(403)
            return
        super().do_GET()

class TLSServer(Server):
    paths = PATHS | {"/slow", "/short"}
    def __init__(self, address, pin, ca, digest, lease):
        if not re.fullmatch(r"[a-f0-9]{64}", digest):
            raise Denied()
        self.pin, self.digest, self.lease = pin, digest, lease
        self.context = ssl.SSLContext(ssl.PROTOCOL_TLS_CLIENT)
        self.context.minimum_version = ssl.TLSVersion.TLSv1_2
        self.context.load_verify_locations(cafile=ca)  # no system CA fallback
        super().__init__(address, TLSHandler)
    def process_request(self, request, client_address):
        try:
            with deadline(4):
                self.finish_request(request, client_address)
        except (TimeoutError, OSError):
            pass
        finally:
            self.shutdown_request(request)
    def fetch(self, path):
        self.lease.check()
        with deadline(1.5):
            body = fetch(path, self.pin,
                         connection=lambda addr: PinnedTLS(addr,self.context,self.digest), paths=self.paths)
        self.lease.check()
        return body

if __name__ == "__main__":
    if len(sys.argv) != 7:
        raise SystemExit("Explicit synthetic pin, bind, CA, digest, lease path and generation required")
    pin, bind, ca, digest, leasepath, generation = sys.argv[1:]
    checked_pin(pin, [(socket.AF_INET,pin)])
    checked_pin(bind, [(socket.AF_INET,bind)])
    if pin == bind:
        raise SystemExit("Separate front address required")
    try:
        with TLSServer((bind,8080),pin,ca,digest,Lease(leasepath,generation)) as server:
            server.serve_forever()
    except (Denied, OSError, ValueError):
        raise SystemExit("Synthetic TLS gateway unavailable; no fallback") from None
