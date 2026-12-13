"""OAuth 2.0 Authorization Code (web server) flow with PKCE (S256) for a Salesforce Connected App.

No browser is driven here: build_auth_request() returns a URL for the USER to open and approve, and
exchange_code() takes the code from the redirect. ASSUMPTION (unverified live): endpoint paths, parameter
names and response fields follow Salesforce's documented web-server flow. Secrets never appear in repr/errors.
"""
import base64
import hashlib
import hmac
import json
import os
import re
import secrets
import threading
import time
from urllib.parse import urlencode, urlsplit

from .config import check_secret_file, validate_host, validate_instance_url
from .errors import AuthRequired, OAuthError, TransportError
from .redact import redact

SCOPES_ALLOWED = ("api", "refresh_token", "offline_access", "web")   # never "full"
_CODE_RE = re.compile(r"^[A-Za-z0-9._~\-!%=+/]{8,512}$")
_CLIENT_ID_RE = re.compile(r"^[A-Za-z0-9._\-]{8,200}$")
_STATE_RE = re.compile(r"^[A-Za-z0-9_\-]{16,128}$")


def generate_pkce():
    """(code_verifier, code_challenge) per RFC 7636, S256."""
    verifier = secrets.token_urlsafe(64)[:96]
    challenge = base64.urlsafe_b64encode(hashlib.sha256(verifier.encode("ascii")).digest()).rstrip(b"=").decode("ascii")
    return verifier, challenge


def validate_redirect_uri(uri):
    u = urlsplit(uri) if isinstance(uri, str) else None
    ok = bool(u) and not u.fragment and not u.username and (
        u.scheme == "https" or (u.scheme == "http" and u.hostname in ("localhost", "127.0.0.1")))
    if not ok or not u.hostname:
        raise ValueError("redirect_uri must be https, or http on localhost/127.0.0.1, without credentials")
    return uri


class TokenSet:
    def __init__(self, access_token, refresh_token, instance_url):
        self.access_token, self.refresh_token, self.instance_url = access_token, refresh_token, instance_url

    def __repr__(self):
        return "TokenSet(instance_url=%r, tokens=[HIDDEN])" % (self.instance_url,)


class AuthRequest:
    """Holds the PKCE verifier and state between build_auth_request() and exchange_code(). Single use."""

    def __init__(self, url, state, verifier, created):
        self.url, self.state, self._verifier, self.created, self.used = url, state, verifier, created, False

    def __repr__(self):
        return "AuthRequest(state=[HIDDEN], verifier=[HIDDEN])"


class OAuthClient:
    """client_secret_provider is optional (public/PKCE-only apps need none); never logged."""

    def __init__(self, client_id, redirect_uri, transport, login_host="login.salesforce.com",
                 client_secret_provider=None, clock=time.time, timeout=30, max_response_bytes=65536,
                 extra_host_suffixes=(), auth_ttl=600):
        if not isinstance(client_id, str) or not _CLIENT_ID_RE.match(client_id):
            raise ValueError("invalid client_id")
        self.client_id = client_id
        self.redirect_uri = validate_redirect_uri(redirect_uri)
        self.login_host = validate_host(login_host, extra_host_suffixes)
        self._extra = tuple(extra_host_suffixes)
        self._transport, self._secret_fn, self._clock = transport, client_secret_provider, clock
        self._timeout, self._max, self.auth_ttl = timeout, max_response_bytes, auth_ttl

    def __repr__(self):
        return "OAuthClient(client_id=%r, login_host=%r, secret=[HIDDEN])" % (self.client_id, self.login_host)

    def build_auth_request(self, scopes=("api", "refresh_token"), state=None):
        scopes = tuple(scopes)
        if not scopes or any(s not in SCOPES_ALLOWED for s in scopes):
            raise ValueError("scope not allowed (allowed: %s)" % ", ".join(SCOPES_ALLOWED))
        state = state or secrets.token_urlsafe(24)
        if not _STATE_RE.match(state):
            raise ValueError("invalid state")
        verifier, challenge = generate_pkce()
        q = urlencode({"response_type": "code", "client_id": self.client_id, "redirect_uri": self.redirect_uri,
                       "scope": " ".join(scopes), "state": state, "code_challenge": challenge,
                       "code_challenge_method": "S256"})
        return AuthRequest("https://%s/services/oauth2/authorize?%s" % (self.login_host, q), state, verifier,
                           self._clock())

    def _post(self, form, secret=None):
        if self._secret_fn is not None:
            try:
                form["client_secret"] = self._secret_fn()
            except Exception as e:
                raise OAuthError("client secret provider failed (%s)" % type(e).__name__) from None
        body = urlencode(form).encode("ascii")
        url = "https://%s/services/oauth2/token" % self.login_host
        hdrs = {"Content-Type": "application/x-www-form-urlencoded", "Accept": "application/json",
                "User-Agent": "tara-salesforce/0.1"}
        try:
            status, _h, raw = self._transport("POST", url, hdrs, body, self._timeout, self._max)
        except TransportError:
            raise
        try:
            data = json.loads(raw.decode("utf-8")) if raw else {}
        except (ValueError, UnicodeDecodeError):
            data = {}
        if not isinstance(data, dict):
            data = {}
        if status != 200:
            err = data.get("error") if isinstance(data.get("error"), str) else "unknown"
            raise OAuthError("token endpoint refused the request (%d, %s)" % (status, redact(err)[:60]))
        at = data.get("access_token")
        if not isinstance(at, str) or not at or any(c.isspace() for c in at) or not at.isascii():
            raise OAuthError("token endpoint returned no usable access token")
        try:
            inst = validate_instance_url(data.get("instance_url"), self._extra)
        except ValueError:
            raise OAuthError("token endpoint returned an instance_url that is not allowed") from None
        rt = data.get("refresh_token")
        return TokenSet(at, rt if isinstance(rt, str) and rt else None, inst)

    def exchange_code(self, auth, code, returned_state):
        if not isinstance(auth, AuthRequest) or auth.used:
            raise OAuthError("authorization request unknown or already used")
        auth.used = True      # single use even when the exchange fails
        if self._clock() - auth.created > self.auth_ttl:
            raise OAuthError("authorization request expired; start again")
        if not isinstance(returned_state, str) or not hmac.compare_digest(returned_state.encode(), auth.state.encode()):
            raise OAuthError("state mismatch (possible forged redirect)")
        if not isinstance(code, str) or not _CODE_RE.match(code):
            raise OAuthError("invalid authorization code")
        return self._post({"grant_type": "authorization_code", "code": code, "client_id": self.client_id,
                           "redirect_uri": self.redirect_uri, "code_verifier": auth._verifier})

    def refresh(self, refresh_token):
        if not isinstance(refresh_token, str) or not refresh_token or any(c.isspace() for c in refresh_token):
            raise AuthRequired("no refresh token available; sign in again")
        ts = self._post({"grant_type": "refresh_token", "refresh_token": refresh_token, "client_id": self.client_id})
        return ts


class FileRefreshTokenStore:
    """Refresh token kept in a chmod-600 file (atomic write, never a symlink). Never printed."""

    def __init__(self, path):
        self.path = path

    def __repr__(self):
        return "FileRefreshTokenStore(path=%r)" % (self.path,)

    def load(self):
        return check_secret_file(self.path, "refresh token file")

    def save(self, token):
        if not isinstance(token, str) or not token or any(c.isspace() for c in token):
            raise ValueError("invalid refresh token")
        if os.path.islink(self.path):
            raise AuthRequired("refresh token file must not be a symlink")
        tmp = "%s.tmp.%d" % (self.path, os.getpid())
        fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                f.write(token + "\n")
                f.flush()
                os.fsync(f.fileno())
            os.replace(tmp, self.path)
        except BaseException:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise


class OAuthTokenProvider:
    """Callable token provider for SalesforceConfig. provider() returns the cached access token (refreshing when
    older than max_age seconds, an ESTIMATE of session lifetime); provider.refresh() forces a refresh (used after a 401)."""

    def __init__(self, client, store=None, refresh_token=None, clock=time.time, max_age=1800):
        self.client, self.store, self._rt, self._clock, self.max_age = client, store, refresh_token, clock, max_age
        self._at, self._at_time, self.instance_url, self._lock = None, 0.0, None, threading.RLock()

    def __repr__(self):
        return "OAuthTokenProvider(tokens=[HIDDEN])"

    def adopt(self, tokenset):
        """Use the result of exchange_code(); persists the refresh token if a store is configured."""
        with self._lock:
            self._at, self._at_time, self.instance_url = tokenset.access_token, self._clock(), tokenset.instance_url
            if tokenset.refresh_token:
                self._rt = tokenset.refresh_token
                if self.store is not None:
                    self.store.save(self._rt)

    def __call__(self):
        with self._lock:
            if self._at and self._clock() - self._at_time < self.max_age:
                return self._at
            return self.refresh()

    def refresh(self):
        with self._lock:
            rt = self._rt
            if not rt and self.store is not None:
                rt = self._rt = self.store.load()
            ts = self.client.refresh(rt)
            self._at, self._at_time, self.instance_url = ts.access_token, self._clock(), ts.instance_url
            if ts.refresh_token and ts.refresh_token != self._rt:
                self._rt = ts.refresh_token
                if self.store is not None:
                    self.store.save(self._rt)
            return self._at
