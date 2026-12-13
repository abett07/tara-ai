import json
import os
import stat
import unittest
from urllib.parse import parse_qs, urlsplit

from tara_canva import (AuthRequired, FileTokenProvider, OAuthClient, OAuthError, TransportError,
                        build_authorize_url, env_token_provider, new_pkce, new_state, parse_callback, pkce_challenge)
from tara_canva.oauth import ALL_SCOPES, READ_SCOPES, TOKEN_URL, WRITE_SCOPES, read_secret_file, write_secret_file
from tests.helpers import FAKE_TOKEN, Clock, FakeTransport, ok, tmpdir

VERIFIER = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"      # RFC 7636 appendix B
CHALLENGE = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
REDIRECT = "http://127.0.0.1:8765/callback"


class TestPkce(unittest.TestCase):
    def test_rfc7636_vector(self):
        self.assertEqual(pkce_challenge(VERIFIER), CHALLENGE)

    def test_new_pkce_is_consistent_and_long_enough(self):
        v, c = new_pkce()
        self.assertTrue(43 <= len(v) <= 128)
        self.assertEqual(pkce_challenge(v), c)
        self.assertNotIn("=", c)

    def test_new_pkce_differs_each_time(self):
        self.assertNotEqual(new_pkce()[0], new_pkce()[0])

    def test_short_or_non_string_verifier_refused(self):
        for bad in ("short", None, "x" * 129, 5):
            with self.assertRaises(OAuthError):
                pkce_challenge(bad)

    def test_state_is_random(self):
        self.assertNotEqual(new_state(), new_state())
        self.assertGreaterEqual(len(new_state()), 20)


class TestAuthorizeUrl(unittest.TestCase):
    def q(self, **kw):
        url = build_authorize_url("OC-FAKE", REDIRECT, "st123", CHALLENGE, **kw)
        return urlsplit(url), parse_qs(urlsplit(url).query)

    def test_basic_parameters(self):
        u, q = self.q()
        self.assertEqual((u.scheme, u.netloc, u.path), ("https", "www.canva.com", "/api/oauth/authorize"))
        self.assertEqual(q["code_challenge_method"], ["s256"])
        self.assertEqual(q["code_challenge"], [CHALLENGE])
        self.assertEqual(q["response_type"], ["code"])
        self.assertEqual(q["state"], ["st123"])

    def test_default_scopes_are_read_only(self):
        _u, q = self.q()
        scopes = q["scope"][0].split(" ")
        self.assertEqual(tuple(scopes), READ_SCOPES)
        self.assertFalse(set(scopes) & set(WRITE_SCOPES))

    def test_write_scopes_only_on_request(self):
        _u, q = self.q(include_write_scopes=True)
        self.assertEqual(tuple(q["scope"][0].split(" ")), ALL_SCOPES)

    def test_explicit_scopes_and_unknown_scope(self):
        _u, q = self.q(scopes=["folder:read"])
        self.assertEqual(q["scope"], ["folder:read"])
        with self.assertRaises(OAuthError):
            self.q(scopes=["admin:everything"])

    def test_redirect_must_be_https_or_loopback(self):
        for bad in ("http://evil.example/cb", "ftp://x/y", "https://u:p@x.example/cb", "https://x.example/cb#f", "", None):
            with self.assertRaises(OAuthError):
                build_authorize_url("c", bad, "s", CHALLENGE)
        build_authorize_url("c", "https://app.example/cb", "s", CHALLENGE)

    def test_client_id_required(self):
        with self.assertRaises(OAuthError):
            build_authorize_url(" ", REDIRECT, "s", CHALLENGE)


class TestCallback(unittest.TestCase):
    def test_ok_full_url_and_bare_query(self):
        self.assertEqual(parse_callback(REDIRECT + "?code=ABC&state=S1", "S1"), "ABC")
        self.assertEqual(parse_callback("code=ABC&state=S1", "S1"), "ABC")

    def test_state_mismatch_and_missing(self):
        for q in ("code=ABC&state=OTHER", "code=ABC"):
            with self.assertRaises(OAuthError):
                parse_callback(q, "S1")
        with self.assertRaises(OAuthError):
            parse_callback("code=ABC&state=S1", "")

    def test_error_and_no_code(self):
        with self.assertRaises(OAuthError):
            parse_callback("error=access_denied&state=S1", "S1")
        with self.assertRaises(OAuthError):
            parse_callback("state=S1", "S1")


class TestSecretFiles(unittest.TestCase):
    def test_write_is_600_and_read_back(self):
        p = os.path.join(tmpdir(self), "t.json")
        write_secret_file(p, '{"a": 1}')
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
        self.assertEqual(read_secret_file(p), '{"a": 1}')

    def test_loose_permissions_refused(self):
        p = os.path.join(tmpdir(self), "t.json")
        write_secret_file(p, "{}")
        os.chmod(p, 0o644)
        with self.assertRaises(AuthRequired):
            read_secret_file(p)

    def test_symlink_and_missing_refused(self):
        d = tmpdir(self)
        real = os.path.join(d, "real.json")
        write_secret_file(real, "{}")
        link = os.path.join(d, "link.json")
        os.symlink(real, link)
        with self.assertRaises(AuthRequired):
            read_secret_file(link)
        with self.assertRaises(AuthRequired):
            read_secret_file(os.path.join(d, "nope.json"))

    def test_directory_refused(self):
        with self.assertRaises(AuthRequired):
            read_secret_file(tmpdir(self))


class TestOAuthClient(unittest.TestCase):
    def client(self, script):
        tr = FakeTransport(script)
        return OAuthClient("OC-FAKE", lambda: "FAKE-client-secret-0001", tr), tr

    def test_exchange_code_request_shape(self):
        c, tr = self.client([ok({"access_token": "AT1", "refresh_token": "RT1", "expires_in": 14400})])
        out = c.exchange_code("CODE1", VERIFIER, REDIRECT)
        self.assertEqual(out["access_token"], "AT1")
        call = tr.calls[0]
        self.assertEqual((call["method"], call["url"]), ("POST", TOKEN_URL))
        self.assertTrue(call["headers"]["Authorization"].startswith("Basic "))
        form = parse_qs(call["raw"].decode())
        self.assertEqual(form["grant_type"], ["authorization_code"])
        self.assertEqual(form["code_verifier"], [VERIFIER])
        self.assertNotIn("client_secret", form)

    def test_refresh_request_shape(self):
        c, tr = self.client([ok({"access_token": "AT2"})])
        c.refresh("RT1")
        form = parse_qs(tr.calls[0]["raw"].decode())
        self.assertEqual((form["grant_type"], form["refresh_token"]), (["refresh_token"], ["RT1"]))

    def test_failure_messages_do_not_leak(self):
        c, _ = self.client([(400, {}, {"error": "invalid_grant", "access_token": ""})])
        with self.assertRaises(OAuthError) as cm:
            c.exchange_code("CODE-SECRET-1", VERIFIER, REDIRECT)
        self.assertNotIn("CODE-SECRET-1", str(cm.exception))
        self.assertNotIn(VERIFIER, str(cm.exception))
        self.assertIn("400", str(cm.exception))

    def test_transport_error_and_garbage(self):
        c, _ = self.client([TransportError("x")])
        with self.assertRaises(OAuthError):
            c.refresh("RT")
        c, _ = self.client([(200, {}, b"not json")])
        with self.assertRaises(OAuthError):
            c.refresh("RT")

    def test_secret_provider_problems(self):
        for prov in (lambda: "", lambda: 5, lambda: 1 / 0):
            c = OAuthClient("c", prov, FakeTransport([]))
            with self.assertRaises(OAuthError):
                c.refresh("RT")


class TestFileTokenProvider(unittest.TestCase):
    def setup_file(self, **data):
        p = os.path.join(tmpdir(self), "tok.json")
        write_secret_file(p, json.dumps(data))
        return p

    def test_fresh_token_returned_without_refresh(self):
        p = self.setup_file(access_token="AT-fresh", expires_at=10000)
        self.assertEqual(FileTokenProvider(p, clock=Clock(1000))(), "AT-fresh")

    def test_expired_without_client_requires_auth(self):
        p = self.setup_file(access_token="AT-old", refresh_token="RT", expires_at=10)
        with self.assertRaises(AuthRequired):
            FileTokenProvider(p, clock=Clock(1000))()

    def test_refresh_rotates_file_before_returning(self):
        p = self.setup_file(access_token="AT-old", refresh_token="RT-old", expires_at=10)
        tr = FakeTransport([ok({"access_token": "AT-new", "refresh_token": "RT-new", "expires_in": 100})])
        prov = FileTokenProvider(p, OAuthClient("c", lambda: "FAKE-secret-1", tr), clock=Clock(1000))
        self.assertEqual(prov(), "AT-new")
        saved = json.loads(read_secret_file(p))
        self.assertEqual((saved["refresh_token"], saved["expires_at"]), ("RT-new", 1100.0))
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)

    def test_refresh_keeps_old_refresh_token_if_not_rotated(self):
        p = self.setup_file(access_token="a", refresh_token="RT-old", expires_at=10)
        tr = FakeTransport([ok({"access_token": "AT-new"})])
        FileTokenProvider(p, OAuthClient("c", lambda: "FAKE-secret-1", tr), clock=Clock(1000))()
        self.assertEqual(json.loads(read_secret_file(p))["refresh_token"], "RT-old")

    def test_skew_triggers_refresh(self):
        p = self.setup_file(access_token="a", refresh_token="RT", expires_at=1030)
        tr = FakeTransport([ok({"access_token": "AT-new"})])
        self.assertEqual(FileTokenProvider(p, OAuthClient("c", lambda: "FAKE-secret-1", tr), clock=Clock(1000))(), "AT-new")

    def test_bad_files(self):
        d = tmpdir(self)
        p = os.path.join(d, "bad.json")
        write_secret_file(p, "not json")
        with self.assertRaises(AuthRequired):
            FileTokenProvider(p)()
        write_secret_file(p, "[1]")
        with self.assertRaises(AuthRequired):
            FileTokenProvider(p)()

    def test_repr_hides_everything(self):
        self.assertNotIn("tok", repr(FileTokenProvider("/x/tok.json")).replace("FileTokenProvider", ""))

    def test_env_provider(self):
        self.assertEqual(env_token_provider({"TARA_CANVA_TOKEN": FAKE_TOKEN})(), FAKE_TOKEN)
        self.assertEqual(env_token_provider({})(), "")


if __name__ == "__main__":
    unittest.main()
