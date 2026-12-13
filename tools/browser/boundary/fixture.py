"""Disposable synthetic target; never receives real data."""
from http.server import BaseHTTPRequestHandler, HTTPServer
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
        elif self.path not in ("/page", "/cookie"):
            status = 404
        self.send_response(status)
        if status == 302:
            self.send_header("Location", "http://fixture.invalid:8081/page")
        if self.path == "/cookie":
            self.send_header("Set-Cookie", "synthetic=marker")
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
HTTPServer(("0.0.0.0", 8081), Handler).serve_forever()
