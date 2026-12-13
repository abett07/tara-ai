import hashlib
import unittest

from tara_cloud import CloudConfig, HttpClient, S3Backend, WebDavBackend
from tara_cloud.errors import (BackendError, BackendNotAllowed, NotFound, PreconditionFailed, RateLimited,
                               ResponseTooLarge, TransportError, Unsupported)
from tara_cloud.s3 import EMPTY_SHA256, parse_list, sigv4_headers, signing_key
from tara_cloud.webdav import parse_multistatus
from tests.helpers import FAKE_S3_SECRET, FakeTransport, resp

CFG = dict(allowed_hosts=["pi.ts.net", "100.74.148.40", "minio.example.org"], max_retries=2, max_retry_wait=5.0)


def client(script=(), **kw):
    cfg = CloudConfig(**dict(CFG, **kw))
    t = FakeTransport(script)
    sleeps = []
    return HttpClient(cfg, t, sleep=sleeps.append), t, sleeps


class TestHttpClient(unittest.TestCase):
    def test_host_allow_list_and_scheme(self):
        c, t, _ = client()
        for url in ("http://evil.ts.net/x", "ftp://pi.ts.net/x", "http://user:pw@pi.ts.net/x", "https://pi.ts.net.evil.com/",
                    "http://minio.example.org/x", "file:///etc/passwd", "http:///x"):
            with self.assertRaises(BackendNotAllowed, msg=url):
                c.request("GET", url)
        self.assertEqual(t.calls, [])

    def test_https_to_public_name_is_fine_but_public_clouds_are_not(self):
        c, t, _ = client([resp(200, body=b"ok")])
        self.assertEqual(c.request("GET", "https://minio.example.org/x").body, b"ok")
        c2, _, _ = client(allowed_hosts=["s3.amazonaws.com"])
        with self.assertRaises(BackendNotAllowed):
            c2.request("GET", "https://s3.amazonaws.com/x")
        c3, t3, _ = client([resp(200)], allowed_hosts=["s3.amazonaws.com"], allow_public_cloud=True)
        c3.request("GET", "https://s3.amazonaws.com/x")

    def test_429_retry_after_honoured_then_succeeds_even_for_writes(self):
        c, t, sleeps = client([resp(429, {"Retry-After": "2"}), resp(200, body=b"ok")])
        self.assertEqual(c.request("PUT", "http://pi.ts.net/x", body=b"d", idempotent=False).status, 200)
        self.assertEqual(sleeps, [2.0])
        self.assertEqual(len(t.calls), 2)

    def test_429_too_long_or_exhausted_raises(self):
        c, t, sleeps = client([resp(429, {"Retry-After": "600"})])
        with self.assertRaises(RateLimited) as cm:
            c.request("GET", "http://pi.ts.net/x", idempotent=True)
        self.assertEqual(cm.exception.retry_after, 600.0)
        self.assertEqual(sleeps, [])
        c, t, _ = client([resp(429)] * 5)
        with self.assertRaises(RateLimited):
            c.request("GET", "http://pi.ts.net/x", idempotent=True)
        self.assertEqual(len(t.calls), 3)

    def test_5xx_retried_only_when_idempotent(self):
        c, t, _ = client([resp(502), resp(200, body=b"ok")])
        self.assertEqual(c.request("GET", "http://pi.ts.net/x", idempotent=True).status, 200)
        c, t, _ = client([resp(502), resp(200)])
        self.assertEqual(c.request("PUT", "http://pi.ts.net/x", body=b"x", idempotent=False).status, 502)
        self.assertEqual(len(t.calls), 1)

    def test_transport_errors_retried_only_when_idempotent(self):
        c, t, _ = client([TransportError("net"), resp(200)])
        self.assertEqual(c.request("GET", "http://pi.ts.net/x", idempotent=True).status, 200)
        c, t, _ = client([TransportError("net"), resp(200)])
        with self.assertRaises(TransportError) as cm:
            c.request("PUT", "http://pi.ts.net/x", idempotent=False)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(t.calls), 1)

    def test_response_size_cap(self):
        c, _, _ = client([resp(200, body=b"x" * 101)])
        with self.assertRaises(ResponseTooLarge):
            c.request("GET", "http://pi.ts.net/x", max_bytes=100)

    def test_user_agent_is_generic_and_headers_lowercased(self):
        c, t, _ = client([resp(200, {"ETag": "abc"})])
        r = c.request("GET", "http://pi.ts.net/x")
        self.assertEqual(r.headers["etag"], "abc")
        self.assertIn("no telemetry", t.calls[0]["headers"]["User-Agent"])


def webdav(script):
    c, t, s = client(script)
    return WebDavBackend("http://pi.ts.net/dav", c, lambda: ("user", "FAKE-PASSWORD-123")), t


MS = (b'<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">'
      b'<d:response><d:href>/dav/ns/chunks/</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype>'
      b'</d:prop></d:propstat></d:response>'
      b'<d:response><d:href>/dav/ns/chunks/aa</d:href><d:propstat><d:prop><d:resourcetype><d:collection/></d:resourcetype>'
      b'</d:prop></d:propstat></d:response>'
      b'<d:response><d:href>/dav/ns/chunks/f1%20x</d:href><d:propstat><d:prop><d:resourcetype/><d:getcontentlength>12</d:getcontentlength>'
      b'<d:getlastmodified>Sat, 13 Dec 2026 12:00:00 GMT</d:getlastmodified></d:prop></d:propstat></d:response>'
      b'</d:multistatus>')


class TestWebDav(unittest.TestCase):
    def test_put_creates_collections_once_and_sends_basic_auth(self):
        b, t = webdav([resp(201), resp(201), resp(201, {"ETag": '"e1"'}), resp(204, {"ETag": '"e2"'})])
        self.assertEqual(b.put("ns/chunks/aa", b"x"), '"e1"')
        self.assertEqual([c["method"] for c in t.calls], ["MKCOL", "MKCOL", "PUT"])
        b.put("ns/chunks/ab", b"y")
        self.assertEqual([c["method"] for c in t.calls][3:], ["PUT"])
        self.assertTrue(t.calls[0]["headers"]["Authorization"].startswith("Basic "))
        self.assertEqual(t.calls[0]["url"], "http://pi.ts.net/dav/ns/")

    def test_mkcol_405_means_exists(self):
        b, t = webdav([resp(405), resp(405), resp(201)])
        b.put("ns/chunks/aa", b"x")

    def test_cas_headers_and_412(self):
        b, t = webdav([resp(201), resp(201, {"ETag": '"n1"'}), resp(412)])
        b.put("ns/head", b"1", if_none_match=True)
        self.assertEqual(t.calls[-1]["headers"]["If-None-Match"], "*")
        with self.assertRaises(PreconditionFailed):
            b.put("ns/head", b"2", if_match='"n1"')
        self.assertEqual(t.calls[-1]["headers"]["If-Match"], '"n1"')

    def test_cas_without_etag_is_unsupported(self):
        b, t = webdav([resp(201), resp(201)])
        with self.assertRaises(Unsupported):
            b.put("ns/head", b"1", if_none_match=True)

    def test_cas_put_is_not_retried_on_5xx(self):
        b, t = webdav([resp(201), resp(503)])
        with self.assertRaises(BackendError) as cm:
            b.put("ns/head", b"1", if_none_match=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(sum(1 for c in t.calls if c["method"] == "PUT"), 1)

    def test_get_head_delete(self):
        b, t = webdav([resp(200, {"ETag": "e"}, b"data"), resp(404), resp(200), resp(404), resp(204), resp(404)])
        self.assertEqual(b.get("ns/x", 10), (b"data", "e"))
        with self.assertRaises(NotFound):
            b.get("ns/x", 10)
        self.assertTrue(b.exists("ns/x"))
        self.assertFalse(b.exists("ns/x"))
        b.delete("ns/x")
        b.delete("ns/x")

    def test_auth_errors_are_generic(self):
        b, t = webdav([resp(401, body=b"FAKE-PASSWORD-123 leaked?")])
        with self.assertRaises(BackendError) as cm:
            b.get("ns/x", 10)
        self.assertNotIn("FAKE-PASSWORD", str(cm.exception))

    def test_list_walks_collections(self):
        sub = (b'<d:multistatus xmlns:d="DAV:"><d:response><d:href>/dav/ns/chunks/aa/</d:href><d:propstat><d:prop>'
               b'<d:resourcetype><d:collection/></d:resourcetype></d:prop></d:propstat></d:response>'
               b'<d:response><d:href>/dav/ns/chunks/aa/zz</d:href><d:propstat><d:prop><d:resourcetype/>'
               b'<d:getcontentlength>7</d:getcontentlength></d:prop></d:propstat></d:response></d:multistatus>')
        b, t = webdav([resp(207, body=MS), resp(207, body=sub)])
        items, trunc = b.list("ns/chunks/", 10)
        self.assertEqual([(i.key, i.size) for i in items], [("ns/chunks/aa/zz", 7), ("ns/chunks/f1 x", 12)])
        self.assertIsNotNone(items[1].mtime)
        self.assertFalse(trunc)
        self.assertEqual(t.calls[0]["headers"]["Depth"], "1")

    def test_list_missing_directory_is_empty(self):
        b, _ = webdav([resp(404)])
        self.assertEqual(b.list("ns/chunks/", 5), ([], False))

    def test_xml_bombs_refused(self):
        for body in (b'<?xml version="1.0"?><!DOCTYPE x [<!ENTITY a "aaaa">]><d:multistatus xmlns:d="DAV:"/>',
                     b'<!ENTITY x "y"><a/>'):
            with self.assertRaises(BackendError):
                parse_multistatus(body)
        with self.assertRaises(BackendError):
            parse_multistatus(b"<not xml")
        self.assertEqual(parse_multistatus(b'<d:multistatus xmlns:d="DAV:"/>'), [])

    def test_hrefs_outside_base_are_ignored(self):
        evil = (b'<d:multistatus xmlns:d="DAV:"><d:response><d:href>/etc/passwd</d:href><d:propstat><d:prop><d:resourcetype/>'
                b'</d:prop></d:propstat></d:response></d:multistatus>')
        b, _ = webdav([resp(207, body=evil)])
        self.assertEqual(b.list("ns/", 5)[0], [])


class TestSigV4(unittest.TestCase):
    def test_aws_documented_signing_key_vector(self):
        k = signing_key("wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY", "20150830", "us-east-1", "iam")
        self.assertEqual(k.hex(), "c4afb1cc5771d871763a393e44b703571b55cc28424d1a5e86da6ed3c154a4b9")

    def test_aws_get_vanilla_suite_vector(self):
        h = sigv4_headers("GET", "http://example.amazonaws.com/", {}, EMPTY_SHA256, "AKIDEXAMPLE",
                          "wJalrXUtnFEMI/K7MDENG+bPxRfiCYEXAMPLEKEY", "us-east-1", "service", "20150830T123600Z",
                          include_content_sha=False)
        self.assertIn("Signature=5fa00fa31553b73ebf1942676e86291e8372ff2a2260956d9b8aae1d763fbf31", h["Authorization"])
        self.assertIn("SignedHeaders=host;x-amz-date", h["Authorization"])

    def test_query_order_and_extra_headers_are_signed(self):
        a = sigv4_headers("GET", "http://h/b/?prefix=x&list-type=2", {}, EMPTY_SHA256, "AK", "SK" * 10, "r", "s3", "20260101T000000Z")
        b = sigv4_headers("GET", "http://h/b/?list-type=2&prefix=x", {}, EMPTY_SHA256, "AK", "SK" * 10, "r", "s3", "20260101T000000Z")
        self.assertEqual(a["Authorization"], b["Authorization"])
        c = sigv4_headers("PUT", "http://h/b/k", {"If-None-Match": "*"}, EMPTY_SHA256, "AK", "SK" * 10, "r", "s3", "20260101T000000Z")
        self.assertIn("if-none-match", c["Authorization"])
        self.assertNotIn("if-none-match", c)


LIST_XML = (b'<?xml version="1.0"?><ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><IsTruncated>%s</IsTruncated>'
            b'%s<Contents><Key>%s</Key><LastModified>2026-12-13T12:00:00.000Z</LastModified><Size>%d</Size></Contents>'
            b'</ListBucketResult>')


def s3(script):
    c, t, _ = client(script)
    b = S3Backend("http://100.74.148.40:9000", "tara", "us-east-1", c, lambda: ("FAKEACCESSKEY0000", FAKE_S3_SECRET),
                  clock=lambda: 1_800_000_000.0)
    return b, t


class TestS3(unittest.TestCase):
    def test_requests_are_signed_and_secret_never_sent(self):
        b, t = s3([resp(200, {"ETag": '"e1"'}), resp(200, {"ETag": '"e1"'}, b"data")])
        self.assertEqual(b.put("ns/chunks/aa/1", b"data"), "e1")
        self.assertEqual(b.get("ns/chunks/aa/1", 100), (b"data", "e1"))
        c = t.calls[0]
        self.assertEqual(c["url"], "http://100.74.148.40:9000/tara/ns/chunks/aa/1")
        self.assertIn("AWS4-HMAC-SHA256 Credential=FAKEACCESSKEY0000/", c["headers"]["Authorization"])
        self.assertEqual(c["headers"]["x-amz-content-sha256"], hashlib.sha256(b"data").hexdigest())
        self.assertNotIn(FAKE_S3_SECRET, repr(t.calls))

    def test_conditional_put_headers(self):
        b, t = s3([resp(200, {"ETag": '"n"'}), resp(412), resp(200, {"ETag": '"n2"'})])
        b.put("ns/head", b"1", if_none_match=True)
        self.assertEqual(t.calls[0]["headers"]["If-None-Match"], "*")
        with self.assertRaises(PreconditionFailed):
            b.put("ns/head", b"2", if_match="n")
        self.assertEqual(t.calls[1]["headers"]["If-Match"], '"n"')

    def test_head_missing_delete(self):
        b, t = s3([resp(404), resp(200), resp(404), resp(204)])
        with self.assertRaises(NotFound):
            b.get("ns/x", 10)
        self.assertTrue(b.exists("ns/x"))
        b.delete("ns/x")
        self.assertEqual(t.calls[-1]["method"], "DELETE")

    def test_list_pagination(self):
        p1 = LIST_XML % (b"true", b"<NextContinuationToken>tok+1</NextContinuationToken>", b"ns/chunks/aa/1", 5)
        p2 = LIST_XML % (b"false", b"", b"ns/chunks/ab/2", 6)
        b, t = s3([resp(200, body=p1), resp(200, body=p2)])
        items, trunc = b.list("ns/chunks/", 10)
        self.assertEqual([(i.key, i.size) for i in items], [("ns/chunks/aa/1", 5), ("ns/chunks/ab/2", 6)])
        self.assertFalse(trunc)
        self.assertIn("continuation-token=tok%2B1", t.calls[1]["url"])
        self.assertIn("list-type=2", t.calls[0]["url"])
        self.assertGreater(items[0].mtime, 0)

    def test_list_rejects_entities(self):
        with self.assertRaises(BackendError):
            parse_list(b'<!DOCTYPE a [<!ENTITY x "y">]><ListBucketResult/>')
        with self.assertRaises(BackendError):
            parse_list(b"<broken")

    def test_errors_do_not_echo_server_text(self):
        b, t = s3([resp(403, body=b"<Error>SignatureDoesNotMatch FAKEACCESSKEY0000</Error>")])
        with self.assertRaises(BackendError) as cm:
            b.get("ns/x", 10)
        self.assertNotIn("FAKEACCESSKEY", str(cm.exception))
