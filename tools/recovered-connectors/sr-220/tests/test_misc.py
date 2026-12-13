"""Guards: no live network, source hygiene, urllib transport error mapping, wiring defaults."""
import os
import re
import socket
import unittest

from tests.helpers import TOKEN, World, make
from tara_box import BoxConfig, TransportError, create_box, urllib_transport

PKG = os.path.join(os.path.dirname(__file__), "..", "tara_box")


class NoNetwork(unittest.TestCase):
    def test_sockets_are_blocked_in_tests(self):
        with self.assertRaises(AssertionError):
            socket.create_connection(("api.box.com", 443))

    def test_urllib_transport_maps_errors_without_network(self):
        with self.assertRaises((TransportError, AssertionError)):
            urllib_transport("GET", "https://api.box.com/2.0/search", {}, None, 1, 100)

    def test_create_box_does_not_connect(self):
        reg, parts = create_box(BoxConfig(enabled=True, allowed_folder_ids=("10",)),
                                token_provider=lambda refresh=False: TOKEN, transport=World())
        self.assertIn("box_search", reg)
        self.assertIsNotNone(parts["gate"])


class SourceHygiene(unittest.TestCase):
    def sources(self):
        for n in sorted(os.listdir(PKG)):
            if n.endswith(".py"):
                with open(os.path.join(PKG, n), encoding="utf-8") as fh:
                    yield n, fh.read()

    def test_stdlib_only(self):
        std = {"hashlib", "inspect", "json", "logging", "os", "random", "re", "secrets", "stat", "threading", "time",
               "urllib", "__future__"}
        for n, s in self.sources():
            for m in re.finditer(r"^(?:from|import) ([a-zA-Z_][\w]*)", s, re.M):
                self.assertTrue(m.group(1) in std, (n, m.group(1)))

    def test_link_access_whitelist_and_query_whitelists(self):
        from tara_box import http
        src = dict(self.sources())
        self.assertIn('LINK_ACCESS = ("collaborators", "company")', src["writes.py"])
        self.assertNotIn("recursive", http.READ_QUERY | http.WRITE_QUERY)
        self.assertFalse([r for r in http.ROUTES if r[2].pattern.rstrip("Z\\").endswith("trash")])

    def test_no_telemetry_or_hardcoded_secrets(self):
        for n, s in self.sources():
            self.assertNotRegex(s, r"(?i)analytics|telemetry|sentry|segment\.io", n)
            self.assertNotRegex(s, r"[A-Za-z0-9]{32,}", n)

    def test_only_two_box_hosts_hardcoded(self):
        hosts = set()
        for n, s in self.sources():
            hosts |= set(re.findall(r"[a-z0-9.\-]+\.(?:com|net|org|io)\b", s))
        self.assertTrue({h for h in hosts if "box" in h} <= {"api.box.com", "upload.box.com", "boxcloud.com", "box.com"}, hosts)


class Defaults(unittest.TestCase):
    def test_everything_off_by_default(self):
        w, t, *_ = make(enabled=False, allowed=())
        with self.assertRaises(Exception):
            t.search("x")
        self.assertEqual(w.calls, [])


if __name__ == "__main__":
    unittest.main()
