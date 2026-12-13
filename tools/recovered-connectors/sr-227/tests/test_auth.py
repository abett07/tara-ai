import json
import logging
import unittest

from tests.helpers import CLIENT_ID, CLIENT_SECRET, TOKEN, TOKEN2, B, Clock, FakeTransport, jr, make, page, vtest
from tara_vanta import AuthRequired, TransportError, VantaConfig, client_credentials_provider, create_vanta, env_secret


def provider(responses, clock=None, **kw):
    tr = FakeTransport(responses)
    p = client_credentials_provider(lambda: CLIENT_ID, lambda: CLIENT_SECRET, transport=tr, clock=clock or Clock(), **kw)
    return p, tr


class ClientCredentials(unittest.TestCase):
    def test_fetches_and_caches(self):
        p, tr = provider([jr({"access_token": TOKEN, "expires_in": 3600})])
        self.assertEqual(p(), TOKEN)
        self.assertEqual(p(), TOKEN)
        self.assertEqual(len(tr.calls), 1)

    def test_request_shape(self):
        p, tr = provider([jr({"access_token": TOKEN, "expires_in": 3600})])
        p()
        c = tr.last
        self.assertEqual((c["method"], c["url"]), ("POST", "https://api.vanta.com/oauth/token"))
        self.assertEqual(c["body"], {"client_id": CLIENT_ID, "client_secret": CLIENT_SECRET, "scope": "vanta-api.all:read",
                                     "grant_type": "client_credentials"})
        self.assertNotIn("Authorization", c["headers"])

    def test_default_scope_is_read_only(self):
        p, tr = provider([jr({"access_token": TOKEN})])
        p()
        self.assertNotIn("write", tr.last["body"]["scope"])

    def test_custom_scope(self):
        p, tr = provider([jr({"access_token": TOKEN})], scope="vanta-api.all:read vanta-api.all:write")
        p()
        self.assertIn("write", tr.last["body"]["scope"])

    def test_refreshes_after_expiry(self):
        clock = Clock()
        p, tr = provider([jr({"access_token": TOKEN, "expires_in": 600}), jr({"access_token": TOKEN2, "expires_in": 600})], clock)
        self.assertEqual(p(), TOKEN)
        clock.advance(500)
        self.assertEqual(p(), TOKEN)          # still valid (60 s early margin not reached)
        clock.advance(50)
        self.assertEqual(p(), TOKEN2)         # within the early-refresh margin
        self.assertEqual(len(tr.calls), 2)

    def test_forced_refresh(self):
        p, tr = provider([jr({"access_token": TOKEN}), jr({"access_token": TOKEN2})])
        p()
        self.assertEqual(p(refresh=True), TOKEN2)

    def test_bad_expires_in_defaults(self):
        p, _ = provider([jr({"access_token": TOKEN, "expires_in": "soon"})])
        self.assertEqual(p(), TOKEN)

    def test_non_200_never_echoes_body(self):
        p, _ = provider([jr({"error": "bad " + CLIENT_SECRET}, 401)])
        with self.assertRaises(AuthRequired) as cm:
            p()
        self.assertNotIn(CLIENT_SECRET, str(cm.exception))
        self.assertIn("401", str(cm.exception))

    def test_invalid_json(self):
        p, _ = provider([(200, {}, b"not json")])
        with self.assertRaises(AuthRequired):
            p()

    def test_missing_token_field(self):
        p, _ = provider([jr({"expires_in": 5})])
        with self.assertRaises(AuthRequired):
            p()

    def test_empty_token_field(self):
        p, _ = provider([jr({"access_token": "  "})])
        with self.assertRaises(AuthRequired):
            p()

    def test_transport_error_mapped(self):
        p, _ = provider([TransportError("network error: URLError")])
        with self.assertRaises(AuthRequired):
            p()

    def test_literal_credentials_refused(self):
        with self.assertRaises(ValueError):
            client_credentials_provider(CLIENT_ID, CLIENT_SECRET)

    def test_bad_scope_refused(self):
        for bad in ("", "a\nb", 'a"b', "x" * 300, None):
            with self.assertRaises(ValueError):
                client_credentials_provider(lambda: "a", lambda: "b", scope=bad)

    def test_empty_credentials(self):
        p = client_credentials_provider(lambda: " ", lambda: CLIENT_SECRET, transport=FakeTransport())
        with self.assertRaises(AuthRequired):
            p()

    def test_credential_source_failure_is_type_only(self):
        def boom():
            raise RuntimeError("secret is " + CLIENT_SECRET)
        p = client_credentials_provider(boom, lambda: "x", transport=FakeTransport())
        with self.assertRaises(AuthRequired) as cm:
            p()
        self.assertNotIn(CLIENT_SECRET, str(cm.exception))

    def test_env_sources(self):
        env = {"ID": CLIENT_ID, "SEC": CLIENT_SECRET}
        tr = FakeTransport([jr({"access_token": TOKEN})])
        p = client_credentials_provider(env_secret("ID", env), env_secret("SEC", env), transport=tr)
        self.assertEqual(p(), TOKEN)

    def test_no_secret_in_debug_log(self):
        with self.assertLogs("tara_vanta", level="DEBUG") as cm:
            logging.getLogger("tara_vanta").debug("start")
            p, _ = provider([jr({"access_token": TOKEN})])
            p()
        text = "\n".join(cm.output)
        for s in (CLIENT_ID, CLIENT_SECRET, TOKEN, "oauth"):
            self.assertNotIn(s, text)

    def test_end_to_end_with_http_layer_refresh_on_401(self):
        tr_auth = FakeTransport([jr({"access_token": TOKEN}), jr({"access_token": TOKEN2})])
        prov = client_credentials_provider(lambda: CLIENT_ID, lambda: CLIENT_SECRET, transport=tr_auth)
        api = FakeTransport([jr({"error": "expired"}, 401), page([vtest("1")])])
        cfg = VantaConfig(enabled=True, token_provider=prov, granted_scopes=["vanta-api.all:read"])
        v = create_vanta(cfg, transport=api, sleep=lambda s: None)
        r = v.read.vanta_list_tests()
        self.assertEqual(r["count"], 1)
        self.assertEqual(api.calls[0]["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertEqual(api.calls[1]["headers"]["Authorization"], "Bearer " + TOKEN2)
        self.assertEqual(len(tr_auth.calls), 2)


if __name__ == "__main__":
    unittest.main()
