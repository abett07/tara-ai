import json
import os
import stat
import tempfile
import unittest
from unittest import mock

from tara_cloud import HealthState, handle_request, health_config, packaging
from tara_cloud import health
from tests.helpers import Clock


class TestSystemd(unittest.TestCase):
    def test_hardened_unit(self):
        u = packaging.systemd_service()
        for line in ("NoNewPrivileges=true", "ProtectSystem=strict", "PrivateTmp=true", "UMask=0077",
                     "ReadWritePaths=/var/lib/tara-cloud", "CapabilityBoundingSet=", "RestrictAddressFamilies=AF_INET AF_INET6 AF_UNIX",
                     "EnvironmentFile=/etc/tara-cloud/tara-cloud.env", "User=tara"):
            self.assertIn(line, u)
        self.assertIn("--bind 127.0.0.1 --port 8787", u)
        self.assertTrue(u.isascii())

    def test_tailnet_bind_ok_public_bind_refused(self):
        self.assertIn("--bind 100.74.148.40", packaging.systemd_service(bind="100.74.148.40"))
        for bad in ("0.0.0.0", "8.8.8.8", "::", "pi.ts.net", "192.168.1.5", ""):
            with self.assertRaises(ValueError, msg=bad):
                packaging.systemd_service(bind=bad)

    def test_injection_is_impossible(self):
        for kw in ({"user": "tara\nExecStartPre=/bin/evil"}, {"user": "Root"}, {"workdir": "/opt/x\nUser=root"},
                   {"workdir": "relative"}, {"workdir": "/opt/../etc"}, {"state_dir": "/"}, {"env_file": "/etc/a b"},
                   {"python": "/usr/bin/python3 -c evil"}, {"port": 0}, {"port": 70000}, {"port": True}, {"port": "80"},
                   {"state_dir": "/var/%h"}):
            with self.assertRaises(ValueError, msg=str(kw)):
                packaging.systemd_service(**kw)


class TestDocker(unittest.TestCase):
    def test_dockerfile(self):
        d = packaging.dockerfile()
        self.assertIn("USER tara", d)
        self.assertIn("HEALTHCHECK", d)
        self.assertIn("cryptography", d)
        self.assertIn("--allow-any-bind", d)
        self.assertNotIn("pip install", packaging.dockerfile(install_cryptography=False))
        for kw in ({"base_image": "python\nRUN evil"}, {"base_image": "UPPER"}, {"uid": 0}, {"uid": True}, {"port": 99999}):
            with self.assertRaises(ValueError):
                packaging.dockerfile(**kw)

    def test_compose_binds_only_to_tailnet_and_inlines_no_secrets(self):
        c = packaging.compose("100.74.148.40")
        self.assertIn('"100.74.148.40:9000:9000"', c)
        self.assertIn('"100.74.148.40:8787:8787"', c)
        self.assertNotIn('"9000:9000"', c)
        self.assertIn("$" "{MINIO_ROOT_USER:?set in .env}", c)
        self.assertIn("$" "{MINIO_ROOT_PASSWORD:?set in .env}", c)
        for word in ("minioadmin", "password123", "changeme"):
            self.assertNotIn(word, c.lower())
        for needle in ("no-new-privileges:true", "cap_drop", "read_only: true", "service_healthy"):
            self.assertIn(needle, c)

    def test_compose_validation(self):
        for kw in ({"tailnet_ip": "0.0.0.0"}, {"tailnet_ip": "8.8.8.8"}, {"tailnet_ip": "pi"}, {"tailnet_ip": "100.74.148.40\nx"},
                   {"tailnet_ip": "100.74.148.40", "data_dir": "/srv/a\n  - evil"},
                   {"tailnet_ip": "100.74.148.40", "minio_image": "minio/minio\ncommand: evil"},
                   {"tailnet_ip": "100.74.148.40", "minio_port": 0}):
            with self.assertRaises(ValueError, msg=str(kw)):
                packaging.compose(**kw)
        self.assertIn("127.0.0.1:9000", packaging.compose("127.0.0.1"))


class TestHealth(unittest.TestCase):
    def src(self, **d):
        return lambda: d

    def test_unknown_ok_stale(self):
        self.assertEqual(handle_request("GET", "/healthz", self.src(), lambda: 1000)[0], 503)
        code, h, body = handle_request("GET", "/healthz", self.src(last_ok=900, last_sync=500), lambda: 1000)
        self.assertEqual(code, 200)
        self.assertEqual(json.loads(body), {"status": "ok", "last_ok_age_s": 100, "last_sync_age_s": 500})
        code, h, body = handle_request("GET", "/healthz", self.src(last_ok=0), lambda: 10000, max_age=60)
        self.assertEqual((code, json.loads(body)["status"]), (503, "stale"))

    def test_routes_methods_and_headers(self):
        s = self.src(last_ok=1)
        self.assertEqual(handle_request("GET", "/other", s)[0], 404)
        self.assertEqual(handle_request("GET", "/healthz/../etc", s)[0], 404)
        code, h, _ = handle_request("POST", "/healthz", s)
        self.assertEqual((code, h["Allow"]), (405, "GET, HEAD"))
        code, h, body = handle_request("HEAD", "/healthz?x=1", s, lambda: 2)
        self.assertEqual((code, body), (200, b""))
        self.assertEqual(h["Cache-Control"], "no-store")

    def test_document_leaks_nothing_and_ignores_junk_status(self):
        code, h, body = handle_request("GET", "/healthz", self.src(last_ok=5, last_sync=True, path="/home/u/secret",
                                                                   key="K"), lambda: 6)
        self.assertEqual(sorted(json.loads(body)), ["last_ok_age_s", "status"])
        self.assertEqual(handle_request("GET", "/healthz", self.src(last_ok="5"), lambda: 6)[0], 503)
        self.assertEqual(handle_request("GET", "/healthz", self.src(last_ok=True), lambda: 6)[0], 503)
        self.assertEqual(handle_request("GET", "/healthz", lambda: None, lambda: 6)[0], 503)

    def test_health_state_file_is_private_and_roundtrips(self):
        d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(d, True))
        p = os.path.join(d, "sub", "health.json")
        c = Clock(5000.0)
        h = HealthState(p, c)
        h.record_ok()
        c.advance(5)
        h.record_sync()
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
        self.assertEqual(health.load_status(p), {"last_ok": 5005, "last_sync": 5005})
        self.assertEqual(health.load_status(os.path.join(d, "none")), {})
        with open(p, "w") as f:
            f.write("x" * 5000)
        self.assertEqual(health.load_status(p), {})
        with open(p, "w") as f:
            f.write("[1]")
        self.assertEqual(health.load_status(p), {})

    def test_health_config(self):
        c = health_config("100.74.148.40", 9999)
        self.assertEqual(c["url"], "http://100.74.148.40:9999/healthz")
        for kw in ({"bind": "0.0.0.0"}, {"bind": "::"}, {"port": 0}, {"port": True}):
            with self.assertRaises(ValueError):
                health_config(**kw)

    def test_make_server_refuses_all_interfaces_unless_told(self):
        made = []
        factory = lambda addr, handler: made.append((addr, handler)) or "srv"
        with self.assertRaises(ValueError):
            health.make_server("0.0.0.0", 1, lambda: {}, factory=factory)
        self.assertEqual(health.make_server("127.0.0.1", 8787, lambda: {}, factory=factory), "srv")
        self.assertEqual(made[0][0], ("127.0.0.1", 8787))
        health.make_server("0.0.0.0", 8787, lambda: {}, allow_any_bind=True, factory=factory)
        self.assertEqual(len(made), 2)

    def test_handler_class_serves_via_pure_handler_and_does_not_log(self):
        made = []
        health.make_server("127.0.0.1", 1, lambda: {"last_ok": 1}, clock=lambda: 2, factory=lambda a, h: made.append(h) or 1)
        H = made[0]
        self.assertEqual(H.log_message(None, "%s", "x"), None)
        sent = {}

        class Fake(H):
            def __init__(self):
                self.path, self.wfile = "/healthz", mock.Mock()

            def send_response(self, c):
                sent["code"] = c

            def send_header(self, k, v):
                sent.setdefault("h", {})[k] = v

            def end_headers(self):
                pass
        f = Fake()
        f.do_GET()
        self.assertEqual(sent["code"], 200)
        f.wfile.write.assert_called_once()
        f.do_POST()
        self.assertEqual(sent["code"], 405)

    def test_main_probe_and_serve(self):
        class R:
            def __init__(self, s):
                self.status = s

            def __enter__(self):
                return self

            def __exit__(self, *a):
                return False
        with mock.patch("urllib.request.urlopen", return_value=R(200)):
            self.assertEqual(health.main(["--probe", "http://127.0.0.1:8787/healthz"]), 0)
        with mock.patch("urllib.request.urlopen", return_value=R(503)):
            self.assertEqual(health.main(["--probe", "http://127.0.0.1:8787/healthz"]), 1)
        with mock.patch("urllib.request.urlopen", side_effect=OSError("down")):
            self.assertEqual(health.main(["--probe", "http://127.0.0.1:8787/healthz"]), 1)
        srv = mock.Mock()
        srv.serve_forever.side_effect = KeyboardInterrupt
        with mock.patch.object(health, "make_server", return_value=srv) as ms:
            self.assertEqual(health.main(["--bind", "127.0.0.1", "--port", "9"]), 0)
        self.assertEqual(ms.call_args[0][:2], ("127.0.0.1", 9))
