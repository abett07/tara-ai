"""Disposable synthetic target; never receives real data."""
from http.server import BaseHTTPRequestHandler, HTTPServer
import ssl
import sys
import time
class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass
    def do_GET(self):
        if self.headers.get("Host") != "fixture.invalid":
            self.send_error(403)
            return
        body = b"<title>Synthetic boundary</title><p>Fixture only</p>"
        status, content_type = 200, "text/html"
        if self.path == "/redirect":
            status = 302
        elif self.path == "/large":
            body = b"x" * 17000
        elif self.path == "/type":
            content_type = "application/octet-stream"
        elif self.path not in ("/page", "/cookie", "/slow", "/short"):
            status = 404
        self.send_response(status)
        if status == 302:
            self.send_header("Location", "http://fixture.invalid:8081/page")
        if self.path == "/cookie":
            self.send_header("Set-Cookie", "synthetic=marker")
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body) + (5 if self.path == "/short" else 0)))
        self.end_headers()
        try:
            if self.path == "/slow":
                for byte in body:
                    self.wfile.write(bytes([byte]))
                    self.wfile.flush()
                    time.sleep(.2)
            else:
                self.wfile.write(body)
        except (BrokenPipeError, ConnectionResetError, ssl.SSLError):
            pass

if __name__ == "__main__":
    with HTTPServer(("0.0.0.0", 8081), Handler) as server:
        if len(sys.argv) == 3:
            context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
            context.minimum_version = ssl.TLSVersion.TLSv1_2
            context.load_cert_chain(sys.argv[1],sys.argv[2])
            server.socket = context.wrap_socket(server.socket,server_side=True)
        elif len(sys.argv) != 1:
            raise SystemExit("Explicit synthetic TLS certificate and key required")
        server.serve_forever()
