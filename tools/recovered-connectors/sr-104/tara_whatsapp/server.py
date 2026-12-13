"""http.server wiring for WebhookProcessor. Binds to 127.0.0.1 by default.

Meta must reach the webhook over public HTTPS. This module does NOT do TLS: put it behind a reverse proxy or a
tunnel you control (privacy trade-off: you are exposing an endpoint; see README). No access logging of URLs
(the verification URL contains the verify token)."""
import logging
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, urlsplit

log = logging.getLogger("tara_whatsapp")


def make_handler(processor):
    cap = processor.cfg.max_webhook_bytes

    class WebhookHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"
        timeout = 10            # seconds per connection: slow clients cannot hold a thread

        def log_message(self, fmt, *args):      # never log request lines (they carry the verify token)
            pass

        def version_string(self):
            return "tara"

        def _reply(self, status, ctype, body):
            self.send_response(status)
            self.send_header("Content-Type", ctype)
            self.send_header("Content-Length", str(len(body)))
            if status == 429:
                self.send_header("Retry-After", "60")
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            u = urlsplit(self.path)
            query = dict(parse_qsl(u.query, keep_blank_values=True, max_num_fields=20))
            self._reply(*processor.handle("GET", u.path, query, self.headers, b""))

        def do_POST(self):
            u = urlsplit(self.path)
            try:
                length = int(self.headers.get("Content-Length", ""))
            except ValueError:
                return self._reply(411, "text/plain", b"length required")
            if length < 0:
                return self._reply(400, "text/plain", b"bad length")
            if length > cap:
                return self._reply(413, "text/plain", b"too large")
            body = self.rfile.read(length)
            if len(body) != length:
                return self._reply(400, "text/plain", b"short body")
            self._reply(*processor.handle("POST", u.path, {}, self.headers, body))

        def do_PUT(self):
            self._reply(405, "text/plain", b"method not allowed")

        do_DELETE = do_PATCH = do_PUT

    return WebhookHandler


def serve(processor, host="127.0.0.1", port=8080, server_class=ThreadingHTTPServer):
    """Create (not start) the server; call .serve_forever() / .shutdown() yourself."""
    srv = server_class((host, port), make_handler(processor))
    srv.daemon_threads = True
    return srv
