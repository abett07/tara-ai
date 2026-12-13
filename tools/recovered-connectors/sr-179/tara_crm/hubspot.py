"""HubSpot CRM v3 adapter (private-app token). Allow-listed endpoints only, 429 Retry-After handling.

transport(method, url, headers, body, timeout, max_bytes) -> (status, headers, body_bytes)
It should read at most max_bytes + 1 bytes. Tests inject a fake transport: no network.
ASSUMPTION (unverified live): endpoint paths, association type ids and payload shapes below.
"""
import json
import logging
import random
import re
import time
import urllib.error
import urllib.request
from html import escape
from urllib.parse import urlencode, urlsplit

from .errors import (AccessDenied, AuthRequired, BadRequest, CrmError, DisallowedRequest, NotFound,
                     RateLimited, ServerError, TransportError, Unsupported)
from .provider import CrmProvider
from .redact import redact
from .sanitize import html_to_text

log = logging.getLogger("tara_crm")

API_HOST = "api.hubapi.com"
API_BASE = "https://" + API_HOST
_T = r"(contacts|companies|deals)"
_TN = r"(contacts|companies|deals|notes)"
ENDPOINTS = [   # (method, path regex, kind). Everything else is refused (no DELETE, merge, import, owners...).
    ("GET", re.compile(r"^/crm/v3/objects/" + _T + "$"), "read"),
    ("GET", re.compile(r"^/crm/v3/objects/" + _TN + r"/\d{1,20}$"), "read"),
    ("POST", re.compile(r"^/crm/v3/objects/" + _T + "/search$"), "read"),          # POST but read-only
    ("POST", re.compile(r"^/crm/v3/objects/" + _TN + "/batch/read$"), "read"),     # POST but read-only
    ("GET", re.compile(r"^/crm/v4/objects/" + _T + r"/\d{1,20}/associations/" + _TN + "$"), "read"),
    ("GET", re.compile(r"^/crm/v3/pipelines/deals$"), "read"),
    ("POST", re.compile(r"^/crm/v3/objects/notes$"), "write"),
    ("PATCH", re.compile(r"^/crm/v3/objects/deals/\d{1,20}$"), "write"),
]
PLURAL = {"contact": "contacts", "company": "companies", "deal": "deals", "note": "notes"}
HS_NAME = {"note": {"body": "hs_note_body", "timestamp": "hs_timestamp"}}
DEFAULT_ASSOC = {"contact": 202, "company": 190, "deal": 214}   # ASSUMPTION: note->X HUBSPOT_DEFINED ids
_ID = re.compile(r"^\d{1,20}$")
_CURSOR = re.compile(r"^[A-Za-z0-9_\-=]{1,100}$")
_STAGE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")


def classify(method, path):
    """Return 'read' or 'write' for an allow-listed request, else raise DisallowedRequest."""
    for m, pat, kind in ENDPOINTS:
        if m == str(method).upper() and pat.match(path):
            return kind
    raise DisallowedRequest("endpoint not allowed")


def urllib_transport(method, url, headers, body, timeout, max_bytes):
    """Default stdlib transport. Redirects are disabled so credentials never leave the API host."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(url, data=body, headers=headers, method=method)
    try:
        resp = opener.open(req, timeout=timeout)
    except urllib.error.HTTPError as e:
        try:
            return e.code, dict(e.headers.items()), e.read(65536)
        finally:
            e.close()
    except (urllib.error.URLError, OSError) as e:
        raise TransportError("network error: " + type(e).__name__) from None
    try:
        return resp.status, dict(resp.headers.items()), resp.read(max_bytes + 1)
    except OSError as e:
        raise TransportError("network error: " + type(e).__name__) from None
    finally:
        resp.close()


class HubspotHTTP:
    def __init__(self, config, transport=None, sleep=time.sleep, rand=random.random):
        self.cfg = config
        self._transport = transport or urllib_transport
        self._sleep, self._rand = sleep, rand
        self._secret = None

    def _token(self):
        fn = self.cfg.token_provider
        if not callable(fn):
            raise AuthRequired("no token provider configured")
        try:
            tok = fn()
        except AuthRequired:
            raise
        except Exception as e:      # message may contain secrets: report the type only
            raise AuthRequired("token provider failed (%s)" % type(e).__name__) from None
        if not isinstance(tok, str) or not tok.strip():
            raise AuthRequired("token provider returned no token")
        tok = tok.strip()
        if re.search(r"\s", tok) or not tok.isascii():
            raise AuthRequired("token has invalid characters")     # header-injection guard
        self._secret = tok
        return tok

    def _delay(self, attempt, headers):
        d = self.cfg.base_delay * (2 ** attempt) + self._rand() * self.cfg.base_delay
        try:
            d = max(d, min(float(headers.get("retry-after", 0)), 60.0))
        except (TypeError, ValueError):
            pass
        return d

    def _safe(self, text):
        return redact(text, [self._secret] if self._secret else ())[:300]

    def request(self, method, path, params=None, body=None, write=False):
        """Perform an allow-listed request and return parsed JSON (dict)."""
        kind = classify(method, path)
        if (kind == "write") != (write is True):
            raise DisallowedRequest("write flag does not match endpoint")
        if "?" in path or "#" in path:
            raise DisallowedRequest("query must be passed as params")
        url = API_BASE + path + ("?" + urlencode(params) if params else "")
        u = urlsplit(url)
        if u.scheme != "https" or u.netloc != API_HOST:
            raise DisallowedRequest("host not allowed")
        data = None if body is None else json.dumps(body, separators=(",", ":")).encode("utf-8")
        token, attempt = self._token(), 0
        hdrs = {"Authorization": "Bearer " + token, "Accept": "application/json", "User-Agent": "tara-crm/0.1"}
        if data is not None:
            hdrs["Content-Type"] = "application/json"
        while True:
            log.debug("hubspot %s %s", method, path)     # no headers, no query, no body
            try:
                status, rh, raw = self._transport(method, url, dict(hdrs), data, self.cfg.timeout,
                                                  self.cfg.max_response_bytes)
            except TransportError as e:
                if write:
                    e.uncertain = True      # request may have reached HubSpot: never auto-retry
                    raise
                if attempt >= self.cfg.max_retries:
                    raise
                self._sleep(self._delay(attempt, {}))
                attempt += 1
                continue
            rh = {str(k).lower(): v for k, v in (rh or {}).items()}
            if 200 <= status < 300:
                return self._json(raw)
            msg = self._parse_error(raw)
            # 429: the request was NOT processed, so retrying is safe even for writes.
            retry = status == 429 or (not write and status in (500, 502, 503, 504))
            if retry and attempt < self.cfg.max_retries:
                self._sleep(self._delay(attempt, rh))
                attempt += 1
                continue
            text = "HubSpot API %d: %s" % (status, msg)
            if status == 429:
                raise RateLimited(text)
            if status >= 500:
                e = ServerError(text)
                e.uncertain = bool(write)
                raise e
            if status == 401:
                raise AuthRequired(text)
            if status == 403:
                raise AccessDenied(text)
            if status == 404:
                raise NotFound(text)
            if status in (400, 409, 422):
                raise BadRequest(text)
            raise CrmError(text)

    def _json(self, raw):
        if len(raw) > self.cfg.max_response_bytes:
            raise BadRequest("response too large")
        try:
            out = json.loads(raw.decode("utf-8"))
        except (ValueError, UnicodeDecodeError):
            raise ServerError("HubSpot returned invalid JSON") from None
        if not isinstance(out, dict):
            raise ServerError("HubSpot returned unexpected JSON")
        return out

    def _parse_error(self, raw):
        try:
            err = json.loads(raw.decode("utf-8", "replace"))
            return self._safe(err.get("message") or "request failed")
        except (ValueError, AttributeError, TypeError):
            return "request failed"


def _iso(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%S.000Z", time.gmtime(ts))


class HubspotProvider(CrmProvider):
    name = "hubspot"
    supports_writes = True

    def __init__(self, http, assoc_type_ids=None, now=time.time):
        self.http, self._now = http, now
        self.assoc = dict(DEFAULT_ASSOC, **(assoc_type_ids or {}))

    # ---- helpers ----
    @staticmethod
    def _id(oid):
        if not isinstance(oid, str) or not _ID.match(oid):
            raise ValueError("invalid HubSpot id (digits only)")
        return oid

    @staticmethod
    def _hs(otype, fields):
        m = HS_NAME.get(otype, {})
        return [m.get(f, f) for f in fields]

    def _records(self, otype, out):
        back = {v: k for k, v in HS_NAME.get(otype, {}).items()}
        recs = []
        for r in out.get("results") or []:
            if not isinstance(r, dict) or r.get("archived") is True or r.get("id") is None:
                continue
            props = {}
            for k, v in (r.get("properties") or {}).items():
                k = back.get(k, k)
                props[k] = html_to_text(v) if (otype == "note" and k == "body") else v
            recs.append({"id": str(r["id"]), "properties": props,
                         "created": r.get("createdAt"), "updated": r.get("updatedAt")})
        return recs

    @staticmethod
    def _next(out):
        after = (((out.get("paging") or {}).get("next") or {}).get("after"))
        after = str(after) if after is not None else None
        return after if after and _CURSOR.match(after) else None

    @staticmethod
    def _cursor(cursor):
        if cursor is not None and not _CURSOR.match(str(cursor)):
            raise ValueError("invalid cursor")
        return cursor

    # ---- reads ----
    def search(self, otype, query, fields, limit, cursor):
        if otype == "note":
            raise Unsupported("notes cannot be searched; read them via related()")
        body = {"query": query, "limit": limit, "properties": self._hs(otype, fields),
                "sorts": [{"propertyName": "hs_lastmodifieddate", "direction": "DESCENDING"}]}
        if self._cursor(cursor):
            body["after"] = str(cursor)
        out = self.http.request("POST", "/crm/v3/objects/%s/search" % PLURAL[otype], body=body)
        return self._records(otype, out), self._next(out)

    def get(self, otype, oid, fields):
        out = self.http.request("GET", "/crm/v3/objects/%s/%s" % (PLURAL[otype], self._id(oid)),
                                params={"properties": ",".join(self._hs(otype, fields))})
        recs = self._records(otype, {"results": [out]})
        if not recs:
            raise NotFound("record is archived or empty")
        return recs[0]

    def list(self, otype, fields, limit, cursor):
        if otype == "note":
            raise Unsupported("notes cannot be listed; read them via related()")
        params = {"limit": limit, "properties": ",".join(self._hs(otype, fields))}
        if self._cursor(cursor):
            params["after"] = str(cursor)
        out = self.http.request("GET", "/crm/v3/objects/" + PLURAL[otype], params=params)
        return self._records(otype, out), self._next(out)

    def related(self, otype, oid, to_type, fields, limit, cursor):
        if otype == "note":
            raise Unsupported("notes have no associations here")
        params = {"limit": limit}
        if self._cursor(cursor):
            params["after"] = str(cursor)
        path = "/crm/v4/objects/%s/%s/associations/%s" % (PLURAL[otype], self._id(oid), PLURAL[to_type])
        out = self.http.request("GET", path, params=params)
        ids = []
        for r in out.get("results") or []:
            tid = str((r or {}).get("toObjectId", "")) if isinstance(r, dict) else ""
            if _ID.match(tid) and tid not in ids:
                ids.append(tid)
        nxt = self._next(out)
        if not ids:
            return [], nxt
        body = {"properties": self._hs(to_type, fields), "inputs": [{"id": i} for i in ids[:100]]}
        got = self.http.request("POST", "/crm/v3/objects/%s/batch/read" % PLURAL[to_type], body=body)
        return self._records(to_type, got), nxt

    def pipelines(self):
        out = self.http.request("GET", "/crm/v3/pipelines/deals")
        res = []
        for p in out.get("results") or []:
            if not isinstance(p, dict):
                continue
            stages = [{"id": str(s.get("id"))[:64], "label": str(s.get("label"))[:100],
                       "order": s.get("displayOrder")}
                      for s in (p.get("stages") or []) if isinstance(s, dict)]
            res.append({"id": str(p.get("id"))[:64], "label": str(p.get("label"))[:100], "stages": stages})
        return res

    # ---- the only writes ----
    def apply(self, kind, payload):
        if kind == "add_note":
            to = payload["object_type"]
            body = "<br>".join(escape(line) for line in payload["body"].splitlines())
            doc = {"properties": {"hs_note_body": body, "hs_timestamp": _iso(self._now())},
                   "associations": [{"to": {"id": self._id(payload["object_id"])},
                                     "types": [{"associationCategory": "HUBSPOT_DEFINED",
                                                "associationTypeId": self.assoc[to]}]}]}
            out = self.http.request("POST", "/crm/v3/objects/notes", body=doc, write=True)
        elif kind == "update_deal_stage":
            if not _STAGE.match(payload["stage"]):
                raise ValueError("invalid stage id")
            props = {"dealstage": payload["stage"]}
            if payload.get("pipeline"):
                props["pipeline"] = payload["pipeline"]
            out = self.http.request("PATCH", "/crm/v3/objects/deals/" + self._id(payload["object_id"]),
                                    body={"properties": props}, write=True)
        else:
            raise Unsupported("unknown write kind")
        return {"id": str(out.get("id")) if out.get("id") is not None else None}
