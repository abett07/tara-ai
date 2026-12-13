import base64
import hashlib
import json
import os
import tempfile
import unittest
from urllib.parse import parse_qs, urlsplit

from tara_salesforce import (AuthRequired, FileRefreshTokenStore, OAuthClient, OAuthError, OAuthTokenProvider, generate_pkce)
from tara_salesforce.oauth import validate_redirect_uri
from tests.helpers import INSTANCE, Clock, FakeTransport, ok

REDIRECT = "http://localhost:8080/callback"
TOKEN_OK = {"access_token": "00DFAKE00000000000!ACCESSFAKE.fakefake", "refresh_token": "5AepFAKEREFRESHFAKE.fakefake",
            "instance_url": INSTANCE, "token_type": "Bearer"}


def client(script, secret=None, clock=None, **kw):
    tr = FakeTransport(script)
    return OAuthClient("FAKECLIENTID12345", REDIRECT, tr, client_secret_provider=secret, clock=clock or Clock(), **kw), tr


def form(call):
    return {k: v[0] for k, v in parse_qs(call["body_raw"]).items()}


RawTransport = FakeTransport


class TestPkce(unittest.TestCase):
    def test_challenge_is_s256_of_verifier(self):
        v, c = generate_pkce()
        self.assertTrue(43 <= len(v) <= 128)
        self.assertEqual(c, base64.urlsafe_b64encode(hashlib.sha256(v.encode()).digest()).rstrip(b"=").decode())
        self.assertNotIn("=", c)

    def test_unique(self):
        self.assertNotEqual(generate_pkce()[0], generate_pkce()[0])


class TestRedirect(unittest.TestCase):
    def test_ok(self):
        for u in ("https://tara.example.org/cb", "http://localhost/cb", "http://127.0.0.1:9/cb"):
            self.assertEqual(validate_redirect_uri(u), u)

    def test_bad(self):
        for u in ("http://example.org/cb", "ftp://localhost/cb", "https://u:p@example.org/cb", "https://example.org/cb#x",
                  "", None, "javascript:alert(1)", "https:///cb"):
            with self.assertRaises(ValueError, msg=repr(u)):
                validate_redirect_uri(u)


class TestAuthRequest(unittest.TestCase):
    def test_url(self):
        c, _ = client([])
        a = c.build_auth_request()
        u = urlsplit(a.url)
        q = {k: v[0] for k, v in parse_qs(u.query).items()}
        self.assertEqual((u.scheme, u.netloc, u.path), ("https", "login.salesforce.com", "/services/oauth2/authorize"))
        self.assertEqual(q["response_type"], "code")
        self.assertEqual(q["client_id"], "FAKECLIENTID12345")
        self.assertEqual(q["redirect_uri"], REDIRECT)
        self.assertEqual(q["code_challenge_method"], "S256")
        self.assertEqual(q["scope"], "api refresh_token")
        self.assertEqual(q["state"], a.state)
        self.assertNotIn("code_verifier", a.url)
        self.assertNotIn("client_secret", a.url)
        self.assertNotIn(a._verifier, a.url)
        self.assertNotIn(a._verifier, repr(a))
        self.assertNotIn(a.state, repr(a))

    def test_scope_rules(self):
        c, _ = client([])
        for bad in (("full",), ("api", "full"), (), ("bogus",)):
            with self.assertRaises(ValueError):
                c.build_auth_request(scopes=bad)
        c.build_auth_request(scopes=("api",))

    def test_state_rules(self):
        c, _ = client([])
        with self.assertRaises(ValueError):
            c.build_auth_request(state="short")
        with self.assertRaises(ValueError):
            c.build_auth_request(state="x y" * 10)
        self.assertEqual(c.build_auth_request(state="a" * 20).state, "a" * 20)

    def test_login_host_must_be_salesforce(self):
        for h in ("evil.example.com", "login.salesforce.com.evil.com", "http://login.salesforce.com", ""):
            with self.assertRaises(ValueError):
                OAuthClient("FAKECLIENTID12345", REDIRECT, None, login_host=h)
        OAuthClient("FAKECLIENTID12345", REDIRECT, None, login_host="test.salesforce.com")
        OAuthClient("FAKECLIENTID12345", REDIRECT, None, login_host="acme.my.salesforce.com")

    def test_client_id_validated(self):
        for bad in ("", "short", "has space 12345", None, "x" * 201):
            with self.assertRaises(ValueError):
                OAuthClient(bad, REDIRECT, None)


class TestExchange(unittest.TestCase):
    def go(self, script, secret=None, **kw):
        tr = RawTransport(script)
        c = OAuthClient("FAKECLIENTID12345", REDIRECT, tr, client_secret_provider=secret, clock=kw.pop("clock", Clock()), **kw)
        return c, tr

    def test_success_sends_pkce_and_no_secret_when_none(self):
        c, tr = self.go([ok(TOKEN_OK)])
        a = c.build_auth_request()
        ts = c.exchange_code(a, "FAKECODE12345", a.state)
        f = form(tr.calls[0])
        self.assertEqual(f["grant_type"], "authorization_code")
        self.assertEqual(f["code_verifier"], a._verifier)
        self.assertEqual(f["code"], "FAKECODE12345")
        self.assertEqual(f["redirect_uri"], REDIRECT)
        self.assertNotIn("client_secret", f)
        self.assertEqual(tr.calls[0]["url"], "https://login.salesforce.com/services/oauth2/token")
        self.assertEqual(ts.instance_url, INSTANCE)
        self.assertEqual(ts.refresh_token, TOKEN_OK["refresh_token"])
        self.assertNotIn("FAKE.fake", repr(ts))

    def test_secret_provider_used_when_configured(self):
        c, tr = self.go([ok(TOKEN_OK)], secret=lambda: "FAKESECRET")
        a = c.build_auth_request()
        c.exchange_code(a, "FAKECODE12345", a.state)
        self.assertEqual(form(tr.calls[0])["client_secret"], "FAKESECRET")
        self.assertNotIn("FAKESECRET", repr(c))

    def test_secret_provider_failure_reports_type_only(self):
        def boom():
            raise RuntimeError("the secret is FAKESECRETVALUE")
        c, _ = self.go([ok(TOKEN_OK)], secret=boom)
        a = c.build_auth_request()
        with self.assertRaises(OAuthError) as cm:
            c.exchange_code(a, "FAKECODE12345", a.state)
        self.assertNotIn("FAKESECRETVALUE", str(cm.exception))

    def test_state_mismatch_and_single_use(self):
        c, tr = self.go([ok(TOKEN_OK)])
        a = c.build_auth_request()
        with self.assertRaises(OAuthError):
            c.exchange_code(a, "FAKECODE12345", "wrong-state-wrong-state")
        self.assertEqual(tr.calls, [])
        with self.assertRaises(OAuthError):      # used up even though it failed
            c.exchange_code(a, "FAKECODE12345", a.state)
        with self.assertRaises(OAuthError):
            c.exchange_code("not-a-request", "FAKECODE12345", "x")

    def test_replay_after_success_refused(self):
        c, _ = self.go([ok(TOKEN_OK), ok(TOKEN_OK)])
        a = c.build_auth_request()
        c.exchange_code(a, "FAKECODE12345", a.state)
        with self.assertRaises(OAuthError):
            c.exchange_code(a, "FAKECODE12345", a.state)

    def test_expired_request(self):
        clk = Clock()
        c, tr = self.go([ok(TOKEN_OK)], clock=clk)
        a = c.build_auth_request()
        clk.t += 601
        with self.assertRaises(OAuthError):
            c.exchange_code(a, "FAKECODE12345", a.state)
        self.assertEqual(tr.calls, [])

    def test_bad_codes(self):
        for code in ("", "short", "has space in it", "x" * 600, None, 5, "a;b&c=d12345"):
            c, tr = self.go([ok(TOKEN_OK)])
            a = c.build_auth_request()
            with self.assertRaises(OAuthError, msg=repr(code)):
                c.exchange_code(a, code, a.state)
            self.assertEqual(tr.calls, [])

    def test_refused_by_server_does_not_leak(self):
        c, _ = self.go([(400, {}, {"error": "invalid_grant", "error_description": "code FAKECODE12345 expired for bob@example.com"})])
        a = c.build_auth_request()
        with self.assertRaises(OAuthError) as cm:
            c.exchange_code(a, "FAKECODE12345", a.state)
        self.assertIn("400", str(cm.exception))
        self.assertNotIn("FAKECODE", str(cm.exception))
        self.assertNotIn("bob@", str(cm.exception))

    def test_instance_url_from_response_must_be_salesforce(self):
        bad = dict(TOKEN_OK, instance_url="https://evil.example.com")
        c, _ = self.go([ok(bad)])
        a = c.build_auth_request()
        with self.assertRaises(OAuthError):
            c.exchange_code(a, "FAKECODE12345", a.state)

    def test_unusable_access_token(self):
        for tok in (None, "", "has space", "caf\u00e9", 5):
            c, _ = self.go([ok(dict(TOKEN_OK, access_token=tok))])
            a = c.build_auth_request()
            with self.assertRaises(OAuthError):
                c.exchange_code(a, "FAKECODE12345", a.state)

    def test_garbage_body(self):
        c, _ = self.go([(200, {}, b"not json")])
        a = c.build_auth_request()
        with self.assertRaises(OAuthError):
            c.exchange_code(a, "FAKECODE12345", a.state)


class TestRefreshAndProvider(unittest.TestCase):
    def prov(self, script, store=None, rt=None, clock=None, **kw):
        tr = RawTransport(script)
        clk = clock or Clock()
        c = OAuthClient("FAKECLIENTID12345", REDIRECT, tr, clock=clk)
        return OAuthTokenProvider(c, store=store, refresh_token=rt, clock=clk, **kw), tr, clk

    def test_refresh_request(self):
        p, tr, _ = self.prov([ok(dict(TOKEN_OK, refresh_token=None))], rt="5AepOLDREFRESH12345")
        self.assertEqual(p(), TOKEN_OK["access_token"])
        f = form(tr.calls[0])
        self.assertEqual((f["grant_type"], f["refresh_token"]), ("refresh_token", "5AepOLDREFRESH12345"))
        self.assertEqual(p.instance_url, INSTANCE)

    def test_cached_until_max_age(self):
        p, tr, clk = self.prov([ok(TOKEN_OK), ok(dict(TOKEN_OK, access_token="00DFAKE00000000000!NEWER.fake"))], rt="5AepOLD12345678", max_age=100)
        a = p()
        clk.t += 99
        self.assertEqual(p(), a)
        self.assertEqual(len(tr.calls), 1)
        clk.t += 2
        self.assertNotEqual(p(), a)
        self.assertEqual(len(tr.calls), 2)

    def test_no_refresh_token_means_auth_required(self):
        p, tr, _ = self.prov([])
        with self.assertRaises(AuthRequired):
            p()
        self.assertEqual(tr.calls, [])

    def test_adopt_saves_refresh_token_in_store(self):
        with tempfile.TemporaryDirectory() as d:
            st = FileRefreshTokenStore(os.path.join(d, "rt"))
            p, tr, _ = self.prov([], store=st)
            c, _t = client([ok(TOKEN_OK)])
            a = c.build_auth_request()
            p.adopt(c.exchange_code(a, "FAKECODE12345", a.state))
            self.assertEqual(p(), TOKEN_OK["access_token"])
            self.assertEqual(oct(os.stat(st.path).st_mode & 0o777), "0o600")
            self.assertEqual(st.load(), TOKEN_OK["refresh_token"])

    def test_rotated_refresh_token_is_stored(self):
        with tempfile.TemporaryDirectory() as d:
            st = FileRefreshTokenStore(os.path.join(d, "rt"))
            st.save("5AepOLDREFRESH12345")
            p, tr, _ = self.prov([ok(dict(TOKEN_OK, refresh_token="5AepNEWREFRESH12345"))], store=st)
            p.refresh()
            self.assertEqual(st.load(), "5AepNEWREFRESH12345")
            self.assertEqual(form(tr.calls[0])["refresh_token"], "5AepOLDREFRESH12345")

    def test_repr_hides_everything(self):
        p, _, _ = self.prov([], rt="5AepSECRETREFRESH")
        self.assertNotIn("SECRET", repr(p))


class TestStore(unittest.TestCase):
    def test_modes_and_symlinks(self):
        with tempfile.TemporaryDirectory() as d:
            st = FileRefreshTokenStore(os.path.join(d, "rt"))
            st.save("tok1")
            self.assertEqual(st.load(), "tok1")
            st.save("tok2")
            self.assertEqual(st.load(), "tok2")
            self.assertEqual(os.listdir(d), ["rt"])                 # temp file cleaned up
            os.chmod(st.path, 0o644)
            with self.assertRaises(AuthRequired):
                st.load()
            os.chmod(st.path, 0o600)
            link = os.path.join(d, "ln")
            os.symlink(st.path, link)
            with self.assertRaises(AuthRequired):
                FileRefreshTokenStore(link).save("x")
            with self.assertRaises(AuthRequired):
                FileRefreshTokenStore(link).load()

    def test_bad_token_refused(self):
        with tempfile.TemporaryDirectory() as d:
            for bad in ("", "a b", None, 5, "a\nb"):
                with self.assertRaises(ValueError):
                    FileRefreshTokenStore(os.path.join(d, "rt")).save(bad)


if __name__ == "__main__":
    unittest.main()
