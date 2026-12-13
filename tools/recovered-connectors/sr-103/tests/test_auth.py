import base64
import json
import unittest
from urllib.parse import parse_qs

from tara_rcs import AuthRequired, ServiceAccountTokenProvider, TransportError
from tara_rcs import auth

from .helpers import Clock, FakeTransport, err

EMAIL = "tara-bot@my-project-1.iam.gserviceaccount.com"


def unb64(s):
    return base64.urlsafe_b64decode(s + "=" * (-len(s) % 4))


class Signer:
    def __init__(self):
        self.inputs = []

    def __call__(self, data):
        self.inputs.append(data)
        return b"FAKESIGNATURE"


def ok(tok="ya29.fake-one", ttl=3600):
    return {"access_token": tok, "expires_in": ttl, "token_type": "Bearer"}


class AuthTests(unittest.TestCase):
    def make(self, *resp, signer=None):
        self.clock, self.tr = Clock(), FakeTransport(*resp)
        self.signer = signer or Signer()
        return ServiceAccountTokenProvider(EMAIL, self.signer, self.tr, self.clock)

    def test_request_shape(self):
        p = self.make(ok())
        self.assertEqual(p(), "ya29.fake-one")
        c = self.tr.calls[0]
        self.assertEqual(c["method"], "POST")
        self.assertEqual(c["url"], "https://oauth2.googleapis.com/token")
        self.assertEqual(c["headers"]["Content-Type"], "application/x-www-form-urlencoded")

    def test_jwt_contents(self):
        p = self.make(ok())
        p()
        head, claims = [json.loads(unb64(x)) for x in self.signer.inputs[0].decode().split(".")]
        self.assertEqual(head, {"alg": "RS256", "typ": "JWT"})
        self.assertEqual(claims["iss"], EMAIL)
        self.assertEqual(claims["scope"], auth.SCOPE)
        self.assertEqual(claims["aud"], auth.TOKEN_URL)
        self.assertEqual(claims["exp"] - claims["iat"], 3600)

    def test_assertion_is_signed_jwt(self):
        p = self.make(ok())
        p()
        form = parse_qs(self.tr.calls[0]["raw_body"].decode())
        self.assertEqual(form["grant_type"], ["urn:ietf:params:oauth:grant-type:jwt-bearer"])
        parts = form["assertion"][0].split(".")
        self.assertEqual(len(parts), 3)
        self.assertEqual(parts[0] + "." + parts[1], self.signer.inputs[0].decode())
        self.assertEqual(unb64(parts[2]), b"FAKESIGNATURE")

    def test_cached_until_near_expiry(self):
        p = self.make(ok("ya29.one"), ok("ya29.two"))
        self.assertEqual(p(), "ya29.one")
        self.clock.advance(3000)
        self.assertEqual(p(), "ya29.one")
        self.assertEqual(len(self.tr.calls), 1)
        self.clock.advance(600)
        self.assertEqual(p(), "ya29.two")
        self.assertEqual(len(self.tr.calls), 2)

    def test_invalidate(self):
        p = self.make(ok("ya29.one"), ok("ya29.two"))
        p()
        p.invalidate()
        self.assertEqual(p(), "ya29.two")

    def test_ttl_is_capped(self):
        p = self.make(ok("ya29.one", 999999), ok("ya29.two"))
        p()
        self.clock.advance(3600)
        self.assertEqual(p(), "ya29.two")

    def test_bad_email(self):
        for bad in ("me@gmail.com", "", None, "x@y.iam.gserviceaccount.com.evil.test", "a b@p.iam.gserviceaccount.com"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                ServiceAccountTokenProvider(bad, Signer())

    def test_signer_must_be_callable(self):
        with self.assertRaises(ValueError):
            ServiceAccountTokenProvider(EMAIL, "key.pem")

    def test_signer_exception_does_not_leak(self):
        def bad(_):
            raise RuntimeError("-----BEGIN PRIVATE KEY----- SECRETKEYMATERIAL")
        p = self.make(signer=bad)
        with self.assertRaises(AuthRequired) as cm:
            p()
        self.assertNotIn("SECRETKEYMATERIAL", str(cm.exception))
        self.assertIn("RuntimeError", str(cm.exception))
        self.assertEqual(self.tr.calls, [])

    def test_signer_returns_nothing(self):
        for v in (b"", None, "text"):
            p = self.make(signer=lambda _d, v=v: v)
            with self.assertRaises(AuthRequired):
                p()

    def test_transport_error(self):
        p = self.make(TransportError("network error: OSError"))
        with self.assertRaises(AuthRequired):
            p()

    def test_non_200(self):
        p = self.make(err(400, "INVALID_ARGUMENT", "bad ya29.leakedtoken1234"))
        with self.assertRaises(AuthRequired) as cm:
            p()
        self.assertNotIn("leakedtoken", str(cm.exception))

    def test_bad_reply(self):
        for r in (b"not json", {"expires_in": 3600}, {"access_token": ""}, {"access_token": "a b"},
                  {"access_token": 5}, b"[]"):
            p = self.make(r)
            with self.assertRaises(AuthRequired):
                p()


if __name__ == "__main__":
    unittest.main()
