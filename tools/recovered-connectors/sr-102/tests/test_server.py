import http.client
import json
import threading
import unittest
from http.server import BaseHTTPRequestHandler, HTTPServer

from tara_imessage import ClientConfig, IMessageTools, RelayClient, make_handler, serve, RelayConfig, TransportError, IMessageError

from .helpers import ALICE, NOW, TOKEN, make_stack, send_hash


class LoopbackTests(unittest.TestCase):
    """Real sockets, but 127.0.0.1 only and the relay's osascript runner is a fake."""

    def setUp(self):
        self.s = make_stack(self)
        self.srv = serve(self.s.relay, "127.0.0.1", 0)
        self.port = self.srv.server_address[1]
        self.th = threading.Thread(target=self.srv.serve_forever, daemon=True)
        self.th.start()
        self.addCleanup(self.th.join, 5)
        self.addCleanup(self.srv.server_close)
        self.addCleanup(self.srv.shutdown)

    def req(self, method, path, body=None, headers=None):
        c = http.client.HTTPConnection("127.0.0.1", self.port, timeout=5)
        h = {"Authorization": "Bearer " + TOKEN}
        h.update(headers if headers is not None else {})
        c.request(method, path, body=body, headers=h)
        r = c.getresponse()
        data = r.read()
        out = (r.status, dict(r.getheaders()), json.loads(data) if data else None)
        c.close()
        return out

    def test_health(self):
        st, hdr, obj = self.req("GET", "/v1/health")
        self.assertEqual(st, 200)
        self.assertEqual(hdr["Cache-Control"], "no-store")
        self.assertEqual(hdr["Content-Type"], "application/json")
        self.assertNotIn("Python", hdr.get("Server", ""))
        self.assertTrue(obj["ok"])

    def test_auth_required(self):
        st, _, obj = self.req("GET", "/v1/chats", headers={"Authorization": "Bearer wrong"})
        self.assertEqual(st, 401)
        self.assertNotIn(TOKEN, json.dumps(obj))

    def test_query_string_passed(self):
        st, _, obj = self.req("GET", "/v1/search?q=hello&limit=1")
        self.assertEqual(st, 200)
        self.assertEqual(len(obj["results"]), 1)

    def test_post_send(self):
        b = json.dumps({"to": ALICE, "text": "hello", "draft_sha256": send_hash(ALICE, "hello"), "request_id": "ee" * 16,
                        "ts": NOW}).encode()
        st, _, obj = self.req("POST", "/v1/send", b, {"Content-Type": "application/json"})
        self.assertEqual((st, obj["sent"]), (200, True))
        self.assertEqual(len(self.s.runner.calls), 1)

    def test_body_cap_checked_before_reading(self):
        st, _, obj = self.req("POST", "/v1/send", b"x" * (self.s.rcfg.max_body_bytes + 1))
        self.assertEqual(st, 413)
        self.assertEqual(self.s.runner.calls, [])

    def test_other_methods_refused(self):
        for m in ("PUT", "DELETE", "PATCH"):
            self.assertEqual(self.req(m, "/v1/chats")[0], 405)

    def test_client_end_to_end_over_real_loopback_with_default_transport(self):
        cfg = ClientConfig(enabled=True, relay_url="http://127.0.0.1:%d" % self.port, token_provider=lambda: TOKEN,
                           allowed_handles=[ALICE])
        r = RelayClient(cfg).request("GET", "/v1/chats", {"limit": 5})
        self.assertEqual([c["id"] for c in r["chats"]], [5, 3, 2, 1])
        t = IMessageTools(cfg, RelayClient(cfg))
        self.assertEqual(t.read_chat(1)["messages"][-1]["text"], "hello from alice")


class RedirectServer(BaseHTTPRequestHandler):
    hits = []

    def do_GET(self):
        RedirectServer.hits.append(self.headers.get("Authorization"))
        self.send_response(302)
        self.send_header("Location", "http://127.0.0.1:1/steal")
        self.end_headers()

    def log_message(self, *a):
        pass


class RedirectTests(unittest.TestCase):
    def test_redirects_are_not_followed(self):
        srv = HTTPServer(("127.0.0.1", 0), RedirectServer)
        th = threading.Thread(target=srv.serve_forever, daemon=True)
        th.start()
        self.addCleanup(th.join, 5)
        self.addCleanup(srv.server_close)
        self.addCleanup(srv.shutdown)
        cfg = ClientConfig(enabled=True, relay_url="http://127.0.0.1:%d" % srv.server_address[1],
                           token_provider=lambda: TOKEN, max_retries=0)
        with self.assertRaises(IMessageError):
            RelayClient(cfg).request("GET", "/v1/health")
        self.assertEqual(len(RedirectServer.hits), 1)


class BindTests(unittest.TestCase):
    def test_serve_refuses_public_bind(self):
        s = make_stack(self)
        for host in ("0.0.0.0", "192.168.1.5", "::", "example.com"):
            with self.assertRaises(ValueError):
                serve(s.relay, host, 0)

    def test_handler_factory(self):
        s = make_stack(self)
        self.assertTrue(issubclass(make_handler(s.relay), BaseHTTPRequestHandler))
