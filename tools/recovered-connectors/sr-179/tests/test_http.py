import json
import unittest

from tara_crm import (AccessDenied, AuthRequired, BadRequest, CrmConfig, DisallowedRequest, HubspotHTTP, NotFound,
                      RateLimited, ServerError, TransportError, classify)
from tests.helpers import FAKE_TOKEN, FakeTransport, err, ok


def http(script, **cfg):
    kw = dict(enabled=True, token_provider=lambda: FAKE_TOKEN, base_delay=0.0)
    kw.update(cfg)
    tr, sleeps = FakeTransport(script), []
    return HubspotHTTP(CrmConfig(**kw), transport=tr, sleep=sleeps.append, rand=lambda: 0.0), tr, sleeps


class TestAllowList(unittest.TestCase):
    def test_reads_allowed(self):
        for m, p in [("GET", "/crm/v3/objects/contacts"), ("GET", "/crm/v3/objects/deals/123"),
                     ("GET", "/crm/v3/objects/notes/9"), ("POST", "/crm/v3/objects/companies/search"),
                     ("POST", "/crm/v3/objects/notes/batch/read"),
                     ("GET", "/crm/v4/objects/contacts/5/associations/notes"),
                     ("GET", "/crm/v3/pipelines/deals")]:
            self.assertEqual(classify(m, p), "read", (m, p))

    def test_writes_classified(self):
        self.assertEqual(classify("POST", "/crm/v3/objects/notes"), "write")
        self.assertEqual(classify("PATCH", "/crm/v3/objects/deals/7"), "write")

    def test_everything_else_refused(self):
        for m, p in [("DELETE", "/crm/v3/objects/contacts/1"), ("POST", "/crm/v3/objects/contacts"),
                     ("POST", "/crm/v3/objects/contacts/merge"), ("POST", "/crm/v3/objects/contacts/gdpr-delete"),
                     ("PATCH", "/crm/v3/objects/contacts/1"), ("PATCH", "/crm/v3/objects/notes/1"),
                     ("GET", "/crm/v3/owners"), ("GET", "/crm/v3/objects/emails"),
                     ("POST", "/crm/v3/objects/notes/search"), ("GET", "/crm/v3/objects/notes"),
                     ("GET", "/crm/v3/objects/contacts/abc"), ("GET", "/crm/v3/objects/contacts/1/../2"),
                     ("POST", "/crm/v3/imports"), ("GET", "/account-info/v3/details"),
                     ("PUT", "/crm/v3/objects/deals/1")]:
            with self.assertRaises(DisallowedRequest, msg=(m, p)):
                classify(m, p)

    def test_write_flag_must_match(self):
        h, tr, _ = http([])
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/crm/v3/objects/contacts", write=True)
        with self.assertRaises(DisallowedRequest):
            h.request("POST", "/crm/v3/objects/notes", body={})
        self.assertEqual(tr.calls, [])

    def test_query_in_path_refused(self):
        h, tr, _ = http([])
        with self.assertRaises(DisallowedRequest):
            h.request("GET", "/crm/v3/objects/contacts?x=1")
        self.assertEqual(tr.calls, [])


class TestRequests(unittest.TestCase):
    def test_headers_url_and_body(self):
        h, tr, _ = http([ok({"results": []})])
        h.request("POST", "/crm/v3/objects/contacts/search", body={"query": "a"})
        c = tr.calls[0]
        self.assertTrue(c["url"].startswith("https://api.hubapi.com/crm/v3/objects/contacts/search"))
        self.assertEqual(c["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)
        self.assertEqual(c["headers"]["Content-Type"], "application/json")
        self.assertEqual(c["body"], {"query": "a"})

    def test_params_are_url_encoded(self):
        h, tr, _ = http([ok({})])
        h.request("GET", "/crm/v3/objects/contacts", params={"properties": "a,b", "after": "x y&z"})
        self.assertIn("after=x+y%26z", tr.calls[0]["url"])

    def test_no_token_provider(self):
        h, tr, _ = http([], token_provider=None)
        with self.assertRaises(AuthRequired):
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertEqual(tr.calls, [])

    def test_empty_and_bad_tokens(self):
        for tok in ("", "   ", None, "abc def", "abc\r\nX-Evil: 1", "t\u00f6ken"):
            h, tr, _ = http([], token_provider=lambda t=tok: t)
            with self.assertRaises(AuthRequired, msg=repr(tok)):
                h.request("GET", "/crm/v3/objects/contacts")
            self.assertEqual(tr.calls, [])

    def test_token_provider_failure_does_not_leak(self):
        def boom():
            raise RuntimeError("leaked pat-na1-SECRETSECRETSECRET")
        h, _, _ = http([], token_provider=boom)
        with self.assertRaises(AuthRequired) as cm:
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertNotIn("SECRET", str(cm.exception))

    def test_status_mapping(self):
        for status, exc in [(401, AuthRequired), (403, AccessDenied), (404, NotFound), (400, BadRequest),
                            (409, BadRequest), (422, BadRequest)]:
            h, _, _ = http([err(status)])
            with self.assertRaises(exc, msg=status):
                h.request("GET", "/crm/v3/objects/contacts")

    def test_error_message_redacts_token_and_email(self):
        h, _, _ = http([err(400, "bad token " + FAKE_TOKEN + " for jo@example.com")])
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertNotIn(FAKE_TOKEN, str(cm.exception))
        self.assertNotIn("jo@example.com", str(cm.exception))

    def test_429_retry_after_then_success(self):
        h, tr, sleeps = http([err(429, headers={"Retry-After": "7"}), ok({"a": 1})])
        self.assertEqual(h.request("GET", "/crm/v3/objects/contacts"), {"a": 1})
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(sleeps, [7.0])

    def test_retry_after_is_capped(self):
        h, _, sleeps = http([err(429, headers={"retry-after": "9999"}), ok({})])
        h.request("GET", "/crm/v3/objects/contacts")
        self.assertEqual(sleeps, [60.0])

    def test_429_exhausted(self):
        h, tr, _ = http([err(429)] * 5, max_retries=2)
        with self.assertRaises(RateLimited):
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertEqual(len(tr.calls), 3)

    def test_429_on_write_is_retried_because_it_was_not_processed(self):
        h, tr, _ = http([err(429), ok({"id": "1"})])
        h.request("POST", "/crm/v3/objects/notes", body={}, write=True)
        self.assertEqual(len(tr.calls), 2)

    def test_5xx_read_retried(self):
        h, tr, _ = http([err(503), err(502), ok({"x": 1})])
        self.assertEqual(h.request("GET", "/crm/v3/objects/contacts"), {"x": 1})
        self.assertEqual(len(tr.calls), 3)

    def test_5xx_write_never_retried_and_uncertain(self):
        h, tr, _ = http([err(500), ok({"id": "1"})])
        with self.assertRaises(ServerError) as cm:
            h.request("POST", "/crm/v3/objects/notes", body={}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_5xx_read_not_uncertain(self):
        h, _, _ = http([err(500)] * 4)
        with self.assertRaises(ServerError) as cm:
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertFalse(cm.exception.uncertain)

    def test_transport_error_write_uncertain_no_retry(self):
        h, tr, _ = http([TransportError("network error: timeout"), ok({})])
        with self.assertRaises(TransportError) as cm:
            h.request("PATCH", "/crm/v3/objects/deals/1", body={}, write=True)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_transport_error_read_retried(self):
        h, tr, _ = http([TransportError("x"), ok({"a": 1})])
        self.assertEqual(h.request("GET", "/crm/v3/objects/contacts"), {"a": 1})

    def test_invalid_and_non_object_json(self):
        for body in (b"not json", b"[1,2]", b"\xff\xfe"):
            h, _, _ = http([(200, {}, body)])
            with self.assertRaises(ServerError):
                h.request("GET", "/crm/v3/objects/contacts")

    def test_oversized_response_refused(self):
        h, _, _ = http([(200, {}, json.dumps({"a": "x" * 3000}).encode())], max_response_bytes=1024)
        with self.assertRaises(BadRequest):
            h.request("GET", "/crm/v3/objects/contacts")

    def test_unparseable_error_body(self):
        h, _, _ = http([(400, {}, b"<html>")])
        with self.assertRaises(BadRequest) as cm:
            h.request("GET", "/crm/v3/objects/contacts")
        self.assertIn("request failed", str(cm.exception))
