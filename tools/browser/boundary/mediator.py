"""Synthetic-only, read-only HTTP gateway. No public mode, proxy or CONNECT."""
import http.client
import http.server
import ipaddress
import socket
import sys

HOST = "fixture.invalid"
PORT = 8081
GATEWAY = "mediator:8080"
PATHS = frozenset({"/page", "/redirect", "/large", "/cookie", "/type"})
MAX_BYTES = 16384

class Denied(Exception):
    pass

def checked_pin(pin, answers):
    """Synthetic exception is EXACTLY the one provisioned private fixture IP.
    No fallback, no mixed answers, no IPv6 or IPv4 mapped addresses."""
    try:
        address = ipaddress.IPv4Address(pin)
        if not any(address in ipaddress.IPv4Network(n) for n in
                   ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")):
            raise Denied()
        if not answers or any(family != socket.AF_INET or ipaddress.IPv4Address(value) != address
                              for family, value in answers):
            raise Denied()
        return str(address)
    except (ValueError, TypeError):
        raise Denied() from None

def resolve(pin):
    answers = [(x[0], x[4][0]) for x in socket.getaddrinfo(
        HOST, PORT, type=socket.SOCK_STREAM)]
    return checked_pin(pin, answers)

def fetch(path, pin, *, connection=None, paths=PATHS):
    if path not in paths:
        raise Denied()
    # Revalidate every request. Connect to the validated numeric address,
    # never re-resolve via HTTP client or follow a redirect.
    address = resolve(pin)
    conn = (connection or (lambda address: http.client.HTTPConnection(address, PORT, timeout=2)))(address)
    try:
        conn.connect()
        if conn.sock.getpeername()[0] != address:
            raise Denied()
        conn.request("GET", path, headers={"Host": HOST, "Connection": "close",
                                           "Accept": "text/html"})
        response = conn.getresponse()
        if response.status != 200:
            raise Denied()
        headers = response.getheaders()
        names = [k.lower() for k, _ in headers]
        if any(n in names for n in ("set-cookie", "location", "transfer-encoding",
                                     "content-encoding", "upgrade")):
            raise Denied()
        if names.count("content-length") != 1 or names.count("content-type") != 1:
            raise Denied()
        length = response.getheader("Content-Length")
        if not length.isascii() or not length.isdecimal() or len(length)>5:
            raise Denied()
        size = int(length)
        if not 0 < size <= MAX_BYTES or response.getheader("Content-Type") != "text/html":
            raise Denied()
        body = response.read(size + 1)
        if len(body) != size:
            raise Denied()
        return body
    finally:
        conn.close()

class Server(http.server.HTTPServer):
    request_queue_size = 4
    paths = PATHS
    def fetch(self, path):
        return fetch(path, self.pin)
    def get_request(self):
        sock, addr = super().get_request()
        sock.settimeout(3)
        return sock, addr

class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.0"
    def log_message(self, *_):
        pass
    def reject(self, code=403):
        self.send_response(code)
        self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()
    def do_GET(self):
        if (self.path not in self.server.paths or self.headers.get_all("Host") != [GATEWAY]
                or any(self.headers.get_all(k) for k in ("Content-Length", "Transfer-Encoding",
                                                         "Upgrade", "Authorization", "Cookie",
                                                         "Proxy-Authorization", "Range"))):
            self.reject()
            return
        try:
            body = self.server.fetch(self.path)
        except (Denied, OSError, http.client.HTTPException, ValueError):
            self.reject(502)
            return
        self.send_response(200)
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Content-Security-Policy", "default-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'; sandbox")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)
    do_POST = do_PUT = do_DELETE = do_PATCH = do_HEAD = do_OPTIONS = do_CONNECT = lambda self: self.reject()

if __name__ == "__main__":
    if len(sys.argv) != 3:
        raise SystemExit("Explicit synthetic fixture pin and front bind address required")
    checked_pin(sys.argv[1], [(socket.AF_INET, sys.argv[1])])
    bind = checked_pin(sys.argv[2], [(socket.AF_INET, sys.argv[2])])
    if bind == sys.argv[1]:
        raise SystemExit("Separate front address required")
    with Server((bind, 8080), Handler) as server:
        server.pin = sys.argv[1]
        server.serve_forever()
