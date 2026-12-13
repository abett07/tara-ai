"""http.server wiring for RelayService (Mac side). Binds only to the loopback / Tailscale address from RelayConfig.

No TLS here: Tailscale (WireGuard) encrypts the hop; do NOT expose this port any other way (no port forwarding,
no Tailscale Funnel). Request lines are never logged. Bodies are capped before they are read."""
import json
import logging
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qsl, urlsplit

from .config import is_private_address

log = logging.getLogger("tara_imessage")


def make_handler(service):
    cap = service.cfg.max_body_bytes

    class RelayHandler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.0"
        timeout = 10            # seconds per connection: slow clients cannot hold a thread

        def log_message(self, fmt, *args):
            pass

        def version_string(self):
            return "tara"

        def _reply(self, status, headers, obj):
            body = json.dumps(obj, separators=(",", ":")).encode("utf-8")
            self.send_response(status)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(body)))
            self.send_header("Cache-Control", "no-store")
            for k, v in (headers or {}).items():
                self.send_header(k, v)
            self.end_headers()
            self.wfile.write(body)

        def _dispatch(self, method, body=b""):
            u = urlsplit(self.path)
            query = dict(parse_qsl(u.query, keep_blank_values=True, max_num_fields=20))
            self._reply(*service.handle(method, u.path, query, dict(self.headers.items()), body))

        def do_GET(self):
            self._dispatch("GET")

        def do_POST(self):
            try:
                length = int(self.headers.get("Content-Length", ""))
            except ValueError:
                return self._reply(411, {}, {"error": {"type": "bad_request", "message": "length required"}})
            if length < 0 or length > cap:
                return self._reply(413, {}, {"error": {"type": "bad_request", "message": "body too large"}})
            body = self.rfile.read(length)
            if len(body) != length:
                return self._reply(400, {}, {"error": {"type": "bad_request", "message": "short body"}})
            self._dispatch("POST", body)

        def _no(self):
            self._reply(405, {}, {"error": {"type": "bad_request", "message": "method not allowed"}})

        do_PUT = do_DELETE = do_PATCH = _no

    return RelayHandler


def serve(service, host=None, port=None, server_class=ThreadingHTTPServer):
    """Create (not start) the server; call .serve_forever() / .shutdown() yourself."""
    host = service.cfg.bind_host if host is None else host
    port = service.cfg.port if port is None else port
    if not is_private_address(host):
        raise ValueError("refusing to bind to a non-loopback, non-Tailscale address")
    srv = server_class((host, port), make_handler(service))
    srv.daemon_threads = True
    return srv
