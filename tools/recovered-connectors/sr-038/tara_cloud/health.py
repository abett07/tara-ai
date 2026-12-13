"""Health-check endpoint: a tiny read-only status document, no secrets, no file names, no counts of user data.
The agent records successes into a small JSON status file (chmod 600); healthd serves it. Off unless started."""
import argparse
import json
import os
import tempfile
import time

MAX_STATUS_BYTES = 4096


class HealthState:
    """last_ok: last successful authenticated backend contact; last_sync: last successful push/restore."""

    def __init__(self, path=None, clock=time.time):
        self.path, self.clock = path, clock
        self.data = {"last_ok": None, "last_sync": None}

    def record_ok(self):
        self.data["last_ok"] = int(self.clock())
        self._save()

    def record_sync(self):
        self.data["last_sync"] = self.data["last_ok"] = int(self.clock())
        self._save()

    def _save(self):
        if not self.path:
            return
        d = os.path.dirname(os.path.abspath(self.path))
        os.makedirs(d, mode=0o700, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=d, prefix=".health-")
        with os.fdopen(fd, "w", encoding="ascii") as f:
            json.dump(self.data, f)
        os.chmod(tmp, 0o600)
        os.replace(tmp, self.path)


def load_status(path):
    try:
        with open(path, "rb") as f:
            raw = f.read(MAX_STATUS_BYTES + 1)
        d = json.loads(raw.decode("utf-8")) if len(raw) <= MAX_STATUS_BYTES else {}
    except (OSError, ValueError):
        return {}
    return d if isinstance(d, dict) else {}


def evaluate(status, now, max_age=3600):
    """-> (http status, document). 200 only if the last successful backend contact is recent."""
    last = status.get("last_ok")
    last = last if isinstance(last, int) and not isinstance(last, bool) else None
    if last is None:
        return 503, {"status": "unknown", "last_ok_age_s": None}
    age = max(0, int(now - last))
    doc = {"status": "ok" if age <= max_age else "stale", "last_ok_age_s": age}
    ls = status.get("last_sync")
    if isinstance(ls, int) and not isinstance(ls, bool):
        doc["last_sync_age_s"] = max(0, int(now - ls))
    return (200 if doc["status"] == "ok" else 503), doc


def handle_request(method, path, status_source, clock=time.time, max_age=3600, route="/healthz"):
    """Pure request handler -> (status, headers, body bytes). status_source: callable returning the status dict."""
    h = {"Content-Type": "application/json", "Cache-Control": "no-store", "X-Content-Type-Options": "nosniff"}
    if path.split("?", 1)[0] != route:
        return 404, h, b'{"error":"not found"}'
    if method not in ("GET", "HEAD"):
        return 405, dict(h, Allow="GET, HEAD"), b'{"error":"method not allowed"}'
    code, doc = evaluate(status_source() or {}, clock(), max_age)
    body = json.dumps(doc, sort_keys=True).encode("ascii")
    return code, h, (b"" if method == "HEAD" else body)


def health_config(bind="127.0.0.1", port=8787, route="/healthz", max_age=3600):
    """Describe the endpoint (for the T.A.R.A. UI and the deployment templates)."""
    if isinstance(port, bool) or not isinstance(port, int) or not 1 <= port <= 65535:
        raise ValueError("invalid port")
    if bind in ("0.0.0.0", "::", ""):
        raise ValueError("bind to loopback or the tailnet IP, never to all interfaces")
    return {"bind": bind, "port": port, "route": route, "url": "http://%s:%d%s" % (bind, port, route),
            "max_age_seconds": int(max_age), "returns": "status and ages in seconds only; no names, paths or counts",
            "tls": "none: bind to loopback or a tailnet address (WireGuard-encrypted); put a TLS proxy in front otherwise"}


def make_server(bind, port, status_source, allow_any_bind=False, clock=time.time, max_age=3600, factory=None):
    """Build (do not start) an HTTP server. Binding to all interfaces needs allow_any_bind (container use)."""
    from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
    if bind in ("0.0.0.0", "::", "") and not allow_any_bind:
        raise ValueError("refusing to bind to all interfaces without allow_any_bind")

    class Handler(BaseHTTPRequestHandler):
        def _do(self, method):
            code, headers, body = handle_request(method, self.path, status_source, clock, max_age)
            self.send_response(code)
            for k, v in headers.items():
                self.send_header(k, v)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)

        def do_GET(self):
            self._do("GET")

        def do_HEAD(self):
            self._do("HEAD")

        def do_POST(self):
            self._do("POST")

        def log_message(self, *a):      # no access log: nothing about clients is recorded
            pass

    return (factory or ThreadingHTTPServer)((bind, port), Handler)


def main(argv=None):
    ap = argparse.ArgumentParser(prog="tara_cloud.healthd", description="T.A.R.A. cloud health endpoint")
    ap.add_argument("--bind", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=8787)
    ap.add_argument("--status-file", default="/var/lib/tara-cloud/health.json")
    ap.add_argument("--max-age", type=int, default=3600)
    ap.add_argument("--allow-any-bind", action="store_true")
    ap.add_argument("--probe", help="URL to GET once (container HEALTHCHECK); exit 0 if HTTP 200")
    a = ap.parse_args(argv)
    if a.probe:
        import urllib.request
        try:
            with urllib.request.urlopen(a.probe, timeout=4) as r:
                return 0 if r.status == 200 else 1
        except Exception:
            return 1
    srv = make_server(a.bind, a.port, lambda: load_status(a.status_file), a.allow_any_bind, max_age=a.max_age)
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0
