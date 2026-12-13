"""Service-account access-token provider for the RBM API (OAuth2 JWT bearer flow).

The package never reads or stores a private key. RS256 signing is delegated to an injected callable
signer(signing_input: bytes) -> signature bytes (for example a thin wrapper around a local key store, or
'openssl dgst -sha256 -sign' run by you). Tests inject a fake signer and a fake transport.
ASSUMPTION (unverified live): scope, token URL and claim set come from memory of Google's OAuth2 docs."""
import base64
import json
import re
import threading
import time
from urllib.parse import urlencode

from .errors import AuthRequired, TransportError
from .rbm import urllib_transport

SCOPE = "https://www.googleapis.com/auth/rcsbusinessmessaging"
TOKEN_URL = "https://oauth2.googleapis.com/token"
_EMAIL = re.compile(r"^[a-z0-9\-]{1,63}@[a-z0-9\-]{1,63}\.iam\.gserviceaccount\.com\Z")


def b64url(data):
    return base64.urlsafe_b64encode(data).rstrip(b"=")


class ServiceAccountTokenProvider:
    """Callable returning a cached access token string; refreshes 60 s before expiry. Never logs the token."""

    def __init__(self, client_email, signer, transport=None, clock=time.time, timeout=15, scope=SCOPE):
        if not isinstance(client_email, str) or not _EMAIL.match(client_email):
            raise ValueError("client_email must be a service account address (...iam.gserviceaccount.com)")
        if not callable(signer):
            raise ValueError("signer must be callable")
        self._email, self._signer, self._clock = client_email, signer, clock
        self._transport = transport or urllib_transport
        self._timeout, self._scope = timeout, scope
        self._tok, self._exp = None, 0
        self._lock = threading.Lock()

    def invalidate(self):
        with self._lock:
            self._tok, self._exp = None, 0

    def _assertion(self, now):
        header = b64url(json.dumps({"alg": "RS256", "typ": "JWT"}, separators=(",", ":")).encode())
        claims = {"iss": self._email, "scope": self._scope, "aud": TOKEN_URL, "iat": int(now), "exp": int(now) + 3600}
        signing_input = header + b"." + b64url(json.dumps(claims, separators=(",", ":")).encode())
        try:
            sig = self._signer(signing_input)
        except Exception as e:      # may carry key material in its message: report the type only
            raise AuthRequired("signer failed (%s)" % type(e).__name__) from None
        if not isinstance(sig, (bytes, bytearray)) or not sig:
            raise AuthRequired("signer returned no signature")
        return (signing_input + b"." + b64url(bytes(sig))).decode("ascii")

    def __call__(self):
        with self._lock:
            now = self._clock()
            if self._tok and now < self._exp - 60:
                return self._tok
            body = urlencode({"grant_type": "urn:ietf:params:oauth:grant-type:jwt-bearer",
                              "assertion": self._assertion(now)}).encode("ascii")
            hdrs = {"Content-Type": "application/x-www-form-urlencoded", "Accept": "application/json",
                    "User-Agent": "tara-rcs/0.1"}
            try:
                status, _h, raw = self._transport("POST", TOKEN_URL, hdrs, body, self._timeout, 65536)
            except TransportError:
                raise AuthRequired("token endpoint unreachable") from None
            if status != 200:
                raise AuthRequired("token endpoint refused the request (HTTP %d)" % status)
            try:
                data = json.loads(raw.decode("utf-8"))
                tok, ttl = data["access_token"], int(data.get("expires_in", 3600))
            except (ValueError, KeyError, TypeError, AttributeError, UnicodeDecodeError):
                raise AuthRequired("token endpoint returned an unexpected reply") from None
            if not isinstance(tok, str) or not tok or re.search(r"\s", tok) or not tok.isascii():
                raise AuthRequired("token endpoint returned an invalid token")
            self._tok, self._exp = tok, now + max(0, min(ttl, 3600))
            return tok
