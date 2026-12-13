"""Self-hosted WebDAV backend (e.g. Nextcloud/Apache/nginx-dav on the Raspberry Pi) over the injectable HttpClient.
Conditional writes use If-Match / If-None-Match with the server's ETag. Response bodies are untrusted."""
import base64
import xml.etree.ElementTree as ET
from email.utils import parsedate_to_datetime
from urllib.parse import quote, unquote, urlsplit

from .backends import Backend, ObjectInfo, check_key
from .errors import BackendError, NotFound, PreconditionFailed, Unsupported
from .http import raise_for_status

_PROPFIND = (b'<?xml version="1.0"?><d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/>'
             b'<d:getlastmodified/></d:prop></d:propfind>')


def _local(tag):
    return tag.rsplit("}", 1)[-1]


def parse_multistatus(body):
    """-> list of (path, is_collection, size, mtime). Refuses DTDs/entities (XML bombs) and oversized input."""
    low = body[:4096].lower()
    if b"<!doctype" in low or b"<!entity" in body.lower() or len(body) > (4 << 20):
        raise BackendError("refusing XML with DTD/entities")
    try:
        root = ET.fromstring(body)
    except ET.ParseError:
        raise BackendError("malformed PROPFIND response") from None
    out = []
    for resp in root.iter():
        if _local(resp.tag) != "response":
            continue
        href, coll, size, mtime = None, False, 0, None
        for el in resp.iter():
            t = _local(el.tag)
            if t == "href" and href is None:
                href = el.text or ""
            elif t == "collection":
                coll = True
            elif t == "getcontentlength":
                try:
                    size = int(el.text or 0)
                except ValueError:
                    size = 0
            elif t == "getlastmodified" and el.text:
                try:
                    mtime = parsedate_to_datetime(el.text).timestamp()
                except (TypeError, ValueError):
                    mtime = None
        if href:
            out.append((unquote(urlsplit(href).path), coll, size, mtime))
    return out


class WebDavBackend(Backend):
    name = "webdav"

    def __init__(self, base_url, client, credentials=None):
        """credentials: callable -> (user, password); read per request, never stored or logged."""
        self.base = base_url.rstrip("/")
        self.base_path = urlsplit(self.base).path.rstrip("/")
        self.client, self.credentials, self._dirs = client, credentials, set()

    def _url(self, key, trailing=False):
        return self.base + "/" + quote(key, safe="/-_.~") + ("/" if trailing else "")

    def _auth(self):
        if not self.credentials:
            return {}
        user, pw = self.credentials()
        return {"Authorization": "Basic " + base64.b64encode(("%s:%s" % (user, pw)).encode("utf-8")).decode("ascii")}

    def _ensure_dirs(self, key):
        parts = key.split("/")[:-1]
        for i in range(1, len(parts) + 1):
            d = "/".join(parts[:i])
            if d in self._dirs:
                continue
            r = self.client.request("MKCOL", self._url(d, True), self._auth(), idempotent=True)
            if r.status not in (201, 405, 301):   # 405: already exists
                raise_for_status(r, "MKCOL")
            self._dirs.add(d)

    def put(self, key, data, if_match=None, if_none_match=False):
        check_key(key)
        cas = if_match is not None or if_none_match
        h = {"Content-Type": "application/octet-stream"}
        if if_none_match:
            h["If-None-Match"] = "*"
        if if_match is not None:
            h["If-Match"] = if_match
        self._ensure_dirs(key)
        h.update(self._auth())
        r = self.client.request("PUT", self._url(key), h, bytes(data), idempotent=not cas)
        if r.status not in (200, 201, 204):
            raise_for_status(r, "PUT", idempotent=not cas)
        tok = r.headers.get("etag")
        if cas and not tok:
            raise Unsupported("server returned no ETag, so compare-and-swap is impossible")
        return tok or ""

    def get(self, key, max_bytes):
        check_key(key)
        r = self.client.request("GET", self._url(key), self._auth(), idempotent=True, max_bytes=max_bytes)
        if r.status != 200:
            raise_for_status(r, "GET")
        return r.body, r.headers.get("etag", "")

    def _exists(self, key):
        check_key(key)
        r = self.client.request("HEAD", self._url(key), self._auth(), idempotent=True)
        if r.status == 404:
            raise NotFound("no such object")
        if r.status != 200:
            raise_for_status(r, "HEAD")

    def list(self, prefix, limit):
        start = prefix.rsplit("/", 1)[0] if "/" in prefix else ""
        stack, out, seen = [start], [], 0
        while stack:
            d = stack.pop()
            h = {"Depth": "1", "Content-Type": "application/xml"}
            h.update(self._auth())
            r = self.client.request("PROPFIND", self._url(d, True) if d else self.base + "/", h, _PROPFIND,
                                    idempotent=True, max_bytes=4 << 20)
            if r.status == 404:
                continue
            if r.status != 207:
                raise_for_status(r, "PROPFIND")
            seen += 1
            if seen > 5000:
                raise BackendError("too many directories to list")
            for path, coll, size, mtime in parse_multistatus(r.body):
                if not path.startswith(self.base_path + "/") and path != self.base_path:
                    continue
                rel = path[len(self.base_path):].strip("/")
                if rel == d or not rel:
                    continue
                if coll:
                    stack.append(rel)
                elif rel.startswith(prefix):
                    out.append(ObjectInfo(rel, size, mtime))
        out.sort()
        return out[:limit], len(out) > limit

    def delete(self, key):
        check_key(key)
        r = self.client.request("DELETE", self._url(key), self._auth(), idempotent=True)
        if r.status not in (200, 202, 204, 404):
            raise_for_status(r, "DELETE")
