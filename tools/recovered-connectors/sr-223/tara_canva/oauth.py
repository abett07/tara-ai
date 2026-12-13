"""OAuth 2.0 authorization-code flow with PKCE (S256) for Canva Connect, plus token providers.

ASSUMPTION: endpoints and parameter names below follow the public Canva Connect docs as the author recalls
them; verify against current docs. Nothing here performs I/O unless you pass a transport; tests use fakes.
Tokens live only in env vars or a chmod-600 regular file you own; they are never logged or put in errors.
"""
import base64
import hashlib
import hmac
import json
import os
import secrets
import stat
import time
from urllib.parse import parse_qs, urlencode, urlsplit

from .errors import AuthRequired, OAuthError, TransportError
from .redact import redact

AUTHORIZE_URL = "https://www.canva.com/api/oauth/authorize"
TOKEN_URL = "https://api.canva.com/rest/v1/oauth/token"
READ_SCOPES = ("design:meta:read", "design:content:read", "folder:read", "asset:read",
               "brandtemplate:meta:read", "brandtemplate:content:read")
WRITE_SCOPES = ("design:content:write", "folder:write", "asset:write")
ALL_SCOPES = READ_SCOPES + WRITE_SCOPES


def _b64url(raw):
    return base64.urlsafe_b64encode(raw).rstrip(b"=").decode("ascii")


def new_pkce(rand=secrets.token_urlsafe):
    """Return (code_verifier, code_challenge). Verifier is 43..128 chars of the RFC 7636 alphabet."""
    verifier = rand(64)[:96]
    return verifier, pkce_challenge(verifier)


def pkce_challenge(verifier):
    if not isinstance(verifier, str) or not 43 <= len(verifier) <= 128:
        raise OAuthError("code_verifier must be 43..128 characters")
    return _b64url(hashlib.sha256(verifier.encode("ascii")).digest())


def new_state(rand=secrets.token_urlsafe):
    return rand(24)


def _check_redirect(uri):
    u = urlsplit(uri) if isinstance(uri, str) else None
    ok = u is not None and ((u.scheme == "https" and u.hostname) or
                            (u.scheme == "http" and u.hostname in ("127.0.0.1", "localhost", "::1")))
    if not ok or u.fragment or u.username or u.password:
        raise OAuthError("redirect_uri must be https or http on loopback, without credentials or fragment")
    return uri


def build_authorize_url(client_id, redirect_uri, state, challenge, include_write_scopes=False, scopes=None):
    """Least privilege: read scopes only unless include_write_scopes=True (or explicit scopes from ALL_SCOPES)."""
    if not isinstance(client_id, str) or not client_id.strip():
        raise OAuthError("client_id required")
    chosen = tuple(scopes) if scopes else (ALL_SCOPES if include_write_scopes else READ_SCOPES)
    bad = [s for s in chosen if s not in ALL_SCOPES]
    if bad:
        raise OAuthError("unknown scope: %s" % bad[0])
    q = {"code_challenge": challenge, "code_challenge_method": "s256", "scope": " ".join(chosen),
         "response_type": "code", "client_id": client_id, "state": state,
         "redirect_uri": _check_redirect(redirect_uri)}
    return AUTHORIZE_URL + "?" + urlencode(q)


def parse_callback(url_or_query, expected_state):
    """Return the authorization code from the redirect, after a constant-time state check."""
    text = str(url_or_query)
    q = parse_qs(urlsplit(text).query if "?" in text or "://" in text else text)
    if "error" in q:
        raise OAuthError("authorization failed: %s" % redact(q["error"][0])[:60])
    state, code = (q.get("state") or [""])[0], (q.get("code") or [""])[0]
    if not expected_state or not hmac.compare_digest(state.encode(), str(expected_state).encode()):
        raise OAuthError("state mismatch; refusing the callback")
    if not code:
        raise OAuthError("callback has no code")
    return code


def env_token_provider(environ=None, name="TARA_CANVA_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider


def read_secret_file(path, max_bytes=65536):
    """Read a regular file owned by the current user with no group/other access; refuse symlinks."""
    try:
        fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
    except OSError:
        raise AuthRequired("token file not readable") from None
    try:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_mode & 0o077 or (hasattr(os, "getuid") and st.st_uid != os.getuid()):
            raise AuthRequired("token file must be a regular file you own with mode 600")
        return os.read(fd, max_bytes + 1)[:max_bytes].decode("utf-8", "replace")
    finally:
        os.close(fd)


def write_secret_file(path, text):
    """Atomic replace with mode 600 (temp file created 600 in the same directory)."""
    tmp = "%s.tmp-%s" % (path, secrets.token_hex(4))
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as fh:
            fh.write(text)
        os.replace(tmp, path)
    except BaseException:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


class OAuthClient:
    """Token endpoint client. transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, bytes).
    client_secret_provider: callable() -> secret (Canva token requests use HTTP Basic client auth - ASSUMPTION)."""

    def __init__(self, client_id, client_secret_provider, transport, timeout=30):
        self.client_id, self._secret, self._tr, self.timeout = client_id, client_secret_provider, transport, timeout

    def _post(self, form):
        try:
            secret = self._secret()
        except Exception:
            raise OAuthError("client secret provider failed") from None
        if not isinstance(secret, str) or not secret:
            raise OAuthError("no client secret available")
        basic = base64.b64encode(("%s:%s" % (self.client_id, secret)).encode()).decode()
        hdrs = {"Authorization": "Basic " + basic, "Content-Type": "application/x-www-form-urlencoded",
                "Accept": "application/json"}
        try:
            status, _h, raw = self._tr("POST", TOKEN_URL, hdrs, urlencode(form).encode(), self.timeout, 65536)
        except TransportError:
            raise OAuthError("token endpoint unreachable") from None
        try:
            data = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError, AttributeError):
            data = {}
        if status != 200 or not isinstance(data, dict) or not data.get("access_token"):
            err = data.get("error") if isinstance(data, dict) else None
            raise OAuthError("token request failed (HTTP %s%s)" % (status, ", " + redact(str(err))[:40] if err else ""))
        return data

    def exchange_code(self, code, verifier, redirect_uri):
        return self._post({"grant_type": "authorization_code", "code": code, "code_verifier": verifier,
                           "redirect_uri": _check_redirect(redirect_uri)})

    def refresh(self, refresh_token):
        return self._post({"grant_type": "refresh_token", "refresh_token": refresh_token})


class FileTokenProvider:
    """Callable token provider backed by a chmod-600 JSON file {access_token, refresh_token, expires_at}.
    If the token expires within `skew` seconds and an OAuthClient is set, refresh it. Refresh tokens are
    single-use (ASSUMPTION), so the rotated file is written BEFORE the new access token is returned."""

    def __init__(self, path, oauth_client=None, clock=time.time, skew=60):
        self.path, self.client, self._clock, self.skew = path, oauth_client, clock, skew

    def _load(self):
        try:
            data = json.loads(read_secret_file(self.path))
        except ValueError:
            raise AuthRequired("token file is not valid JSON") from None
        if not isinstance(data, dict):
            raise AuthRequired("token file has the wrong shape")
        return data

    def __call__(self):
        data = self._load()
        tok, exp = data.get("access_token"), data.get("expires_at")
        fresh = isinstance(tok, str) and tok and (not isinstance(exp, (int, float)) or exp - self.skew > self._clock())
        if fresh:
            return tok
        rt = data.get("refresh_token")
        if self.client is None or not isinstance(rt, str) or not rt:
            raise AuthRequired("access token expired and cannot be refreshed")
        new = self.client.refresh(rt)
        try:
            ttl = float(new.get("expires_in", 3600))
        except (TypeError, ValueError):
            ttl = 3600.0
        out = {"access_token": new["access_token"], "refresh_token": new.get("refresh_token") or rt,
               "expires_at": self._clock() + ttl}
        write_secret_file(self.path, json.dumps(out))
        return out["access_token"]

    def __repr__(self):
        return "FileTokenProvider([HIDDEN])"
