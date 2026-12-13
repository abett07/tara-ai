"""S3-compatible backend (MinIO on the Raspberry Pi, or any S3 API) with a stdlib AWS Signature V4 signer.
Conditional writes (If-None-Match: * / If-Match: etag) are supported by recent MinIO/S3; verify on YOUR server."""
import hashlib
import hmac
import time
import xml.etree.ElementTree as ET
from datetime import datetime, timezone
from urllib.parse import quote, urlsplit

from .backends import Backend, ObjectInfo, check_key
from .errors import BackendError, NotFound
from .http import raise_for_status

EMPTY_SHA256 = hashlib.sha256(b"").hexdigest()


def _hmac(key, msg):
    return hmac.new(key, msg.encode("utf-8"), hashlib.sha256).digest()


def signing_key(secret, date, region, service):
    k = _hmac(("AWS4" + secret).encode("utf-8"), date)
    return _hmac(_hmac(_hmac(k, region), service), "aws4_request")


def sigv4_headers(method, url, headers, payload_sha256, access_key, secret_key, region, service, amz_date,
                  include_content_sha=True, session_token=None):
    """Return the headers (including Authorization) to send. headers: extra headers to sign."""
    u = urlsplit(url)
    hdrs = {"host": u.netloc, "x-amz-date": amz_date}
    if include_content_sha:
        hdrs["x-amz-content-sha256"] = payload_sha256
    if session_token:
        hdrs["x-amz-security-token"] = session_token
    for k, v in (headers or {}).items():
        hdrs[k.lower()] = " ".join(str(v).split())
    pairs = []
    for part in (u.query.split("&") if u.query else []):
        k, _, v = part.partition("=")
        pairs.append((quote(k, safe="-_.~") if "%" not in k else k, quote(v, safe="-_.~") if "%" not in v else v))
    cq = "&".join("%s=%s" % kv for kv in sorted(pairs))
    names = sorted(hdrs)
    canon = "\n".join([method, u.path or "/", cq, "".join("%s:%s\n" % (n, hdrs[n]) for n in names),
                       ";".join(names), payload_sha256])
    date = amz_date[:8]
    scope = "%s/%s/%s/aws4_request" % (date, region, service)
    sts = "\n".join(["AWS4-HMAC-SHA256", amz_date, scope, hashlib.sha256(canon.encode("utf-8")).hexdigest()])
    sig = hmac.new(signing_key(secret_key, date, region, service), sts.encode("utf-8"), hashlib.sha256).hexdigest()
    lowered = set(k.lower() for k in (headers or {}))
    out = {k: v for k, v in hdrs.items() if k != "host" and k not in lowered}
    out["Authorization"] = "AWS4-HMAC-SHA256 Credential=%s/%s, SignedHeaders=%s, Signature=%s" % (
        access_key, scope, ";".join(names), sig)
    return out


def _local(tag):
    return tag.rsplit("}", 1)[-1]


def parse_list(body):
    if b"<!doctype" in body[:4096].lower() or b"<!entity" in body.lower():
        raise BackendError("refusing XML with DTD/entities")
    try:
        root = ET.fromstring(body)
    except ET.ParseError:
        raise BackendError("malformed list response") from None
    items, truncated, token = [], False, None
    for el in root:
        t = _local(el.tag)
        if t == "IsTruncated":
            truncated = (el.text or "").strip().lower() == "true"
        elif t == "NextContinuationToken":
            token = el.text
        elif t == "Contents":
            f = {_local(c.tag): (c.text or "") for c in el}
            try:
                mt = datetime.strptime(f.get("LastModified", "")[:19], "%Y-%m-%dT%H:%M:%S").replace(
                    tzinfo=timezone.utc).timestamp()
            except ValueError:
                mt = None
            try:
                size = int(f.get("Size", "0"))
            except ValueError:
                size = 0
            items.append(ObjectInfo(f.get("Key", ""), size, mt))
    return items, truncated, token


class S3Backend(Backend):
    name = "s3"

    def __init__(self, endpoint, bucket, region, client, credentials, clock=time.time):
        """credentials: callable -> (access_key, secret_key); read per request, never stored or logged.
        Path-style addressing (endpoint/bucket/key), as MinIO expects."""
        self.endpoint, self.bucket, self.region = endpoint.rstrip("/"), bucket, region
        self.client, self.credentials, self.clock = client, credentials, clock

    def _url(self, key="", query=""):
        return "%s/%s%s%s" % (self.endpoint, quote(self.bucket, safe="-_.~"), "/" + quote(key, safe="/-_.~") if key else "/",
                              "?" + query if query else "")

    def _send(self, method, url, body=b"", extra=None, idempotent=True, max_bytes=None):
        access, secret = self.credentials()
        amz = datetime.fromtimestamp(self.clock(), timezone.utc).strftime("%Y%m%dT%H%M%SZ")
        sha = hashlib.sha256(body).hexdigest() if body else EMPTY_SHA256
        h = dict(extra or {})
        h.update(sigv4_headers(method, url, extra, sha, access, secret, self.region, "s3", amz))
        return self.client.request(method, url, h, body or None, idempotent=idempotent, max_bytes=max_bytes)

    def put(self, key, data, if_match=None, if_none_match=False):
        check_key(key)
        cas = if_match is not None or if_none_match
        extra = {"Content-Type": "application/octet-stream"}
        if if_none_match:
            extra["If-None-Match"] = "*"
        if if_match is not None:
            extra["If-Match"] = '"%s"' % if_match.strip('"')
        r = self._send("PUT", self._url(key), bytes(data), extra, idempotent=not cas)
        if r.status not in (200, 201, 204):
            raise_for_status(r, "PUT", idempotent=not cas)
        return r.headers.get("etag", "").strip('"')

    def get(self, key, max_bytes):
        check_key(key)
        r = self._send("GET", self._url(key), max_bytes=max_bytes)
        if r.status != 200:
            raise_for_status(r, "GET")
        return r.body, r.headers.get("etag", "").strip('"')

    def _exists(self, key):
        check_key(key)
        r = self._send("HEAD", self._url(key))
        if r.status == 404:
            raise NotFound("no such object")
        if r.status != 200:
            raise_for_status(r, "HEAD")

    def list(self, prefix, limit):
        out, token = [], None
        while True:
            q = "list-type=2&prefix=" + quote(prefix, safe="-_.~")
            if token:
                q += "&continuation-token=" + quote(token, safe="-_.~")
            r = self._send("GET", self._url("", q), max_bytes=4 << 20)
            if r.status != 200:
                raise_for_status(r, "LIST")
            items, truncated, token = parse_list(r.body)
            out.extend(i for i in items if i.key.startswith(prefix))
            if not truncated or not token or len(out) > limit:
                break
        out.sort()
        return out[:limit], len(out) > limit or bool(truncated and token)

    def delete(self, key):
        check_key(key)
        r = self._send("DELETE", self._url(key))
        if r.status not in (200, 204, 404):
            raise_for_status(r, "DELETE")
