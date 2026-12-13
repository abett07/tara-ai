"""OAuth client-credentials token provider (ASSUMED flow: POST JSON to the fixed token URL, scope string, bearer token).

The provider is an ordinary token_provider(refresh=False) callable, so it plugs into VantaConfig. Client id and client
secret are fetched from callables (env var or 0600 file) at the moment of use and never stored on the object, logged
or put into an exception message. The access token is cached in memory only until shortly before it expires.
Ask only for the scopes you need: the default is read-only; add the write scope only if you will enable writes."""
import json
import logging
import threading
import time

from .errors import AuthRequired, TransportError, VantaError
from .http import urllib_transport
from .scopes import READ_SCOPE, TOKEN_URL

log = logging.getLogger("tara_vanta")
EARLY = 60          # refresh this many seconds before the stated expiry


def client_credentials_provider(client_id, client_secret, scope=READ_SCOPE, transport=None, clock=time.time, timeout=30):
    """client_id / client_secret: zero-argument callables returning strings (see config.env_secret / file_secret)."""
    if not callable(client_id) or not callable(client_secret):
        raise ValueError("client_id and client_secret must be callables (env var or file readers), not literals")
    if not isinstance(scope, str) or not scope.strip() or len(scope) > 200 or any(c in scope for c in '"\r\n'):
        raise ValueError("scope must be a short plain string")
    tr = transport or urllib_transport
    state, lock = {"tok": None, "exp": 0.0}, threading.Lock()

    def get_token(refresh=False):
        with lock:
            now = clock()
            if not refresh and state["tok"] and now < state["exp"] - EARLY:
                return state["tok"]
            try:
                cid, sec = client_id(), client_secret()
            except VantaError:
                raise
            except Exception as e:
                raise AuthRequired("credential source failed (%s)" % type(e).__name__) from None
            if not isinstance(cid, str) or not cid.strip() or not isinstance(sec, str) or not sec.strip():
                raise AuthRequired("client credentials are empty")
            body = json.dumps({"client_id": cid.strip(), "client_secret": sec.strip(), "scope": scope.strip(),
                               "grant_type": "client_credentials"}).encode("utf-8")
            hdrs = {"Content-Type": "application/json", "Accept": "application/json", "User-Agent": "tara-vanta/0.1"}
            log.debug("vanta token request")
            try:
                status, _h, rb = tr("POST", TOKEN_URL, hdrs, timeout, 65536, body)
            except TransportError:
                raise AuthRequired("token endpoint unreachable") from None
            if status != 200:       # the response body is never copied into the message
                raise AuthRequired("token endpoint refused the credentials (HTTP %d)" % status)
            try:
                obj = json.loads(rb.decode("utf-8"))
                tok = obj["access_token"]
                ttl = obj.get("expires_in", 3600)
            except (ValueError, KeyError, TypeError, AttributeError, UnicodeDecodeError):
                raise AuthRequired("token endpoint returned an unusable response") from None
            if not isinstance(tok, str) or not tok.strip():
                raise AuthRequired("token endpoint returned no token")
            ttl = ttl if isinstance(ttl, (int, float)) and not isinstance(ttl, bool) else 3600
            state["tok"], state["exp"] = tok.strip(), now + max(EARLY + 1, min(float(ttl), 86400.0))
            return state["tok"]
    return get_token
