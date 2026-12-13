import json
import unittest

from tests.helpers import (B, DL, DRIVE, ITEM, TOKEN, TOKEN2, Clock, FakeTransport, gerr, item, jr, make)
from tara_onedrive import (AccessDenied, AuthRequired, BadRequest, Conflict, DisallowedRequest, DownloadRefused, InvalidResponse,
                           NotFound, OneDriveConfig, RateLimited, ResponseTooLarge, ResyncRequired, ScopeMissing, ServerError,
                           TransportError, WritesDisabled, match_endpoint)
from tara_onedrive.http import GraphHTTP, check_download_url, url_for


def ok(method, path):
    return match_endpoint(method, B + path)[0].name


class Allowlist(unittest.TestCase):
    def test_known_shapes_match(self):
        cases = [("GET", "/me/drive", "drive_get"), ("GET", "/drives/" + DRIVE, "drive_get"), ("GET", "/me/drives", "my_drives"),
                 ("GET", "/sites?search=abc", "site_search"), ("GET", "/sites/s1,g1,g2/drives", "site_drives"),
                 ("GET", "/sites/s1,g1,g2/drive", "site_drive"), ("GET", "/me/drive/root/children?$top=5", "children"),
                 ("GET", "/drives/%s/items/%s/children" % (DRIVE, ITEM), "children"), ("GET", "/me/drive/items/" + ITEM, "item_get"),
                 ("GET", "/me/drive/root", "item_get"), ("GET", "/me/drive/root/search(q='abc')", "search"),
                 ("GET", "/me/drive/root/search(q='it''s')", "search"), ("GET", "/me/drive/root/delta?token=abc", "delta"),
                 ("GET", "/me/drive/items/%s/content" % ITEM, "download"),
                 ("PUT", "/me/drive/items/root:/a%20b.txt:/content?@microsoft.graph.conflictBehavior=fail", "upload"),
                 ("POST", "/me/drive/items/%s/children" % ITEM, "mkdir"), ("POST", "/me/drive/root/children", "mkdir"),
                 ("PATCH", "/me/drive/items/" + ITEM, "update"), ("DELETE", "/drives/%s/items/%s" % (DRIVE, ITEM), "delete"),
                 ("POST", "/me/drive/items/%s/createLink" % ITEM, "create_link")]
        for m, p, name in cases:
            with self.subTest(p=p):
                self.assertEqual(ok(m, p), name)

    def test_host_and_scheme(self):
        for u in ("http://graph.microsoft.com/v1.0/me/drive", "https://graph.microsoft.com.evil.invalid/v1.0/me/drive",
                  "https://evil.invalid/v1.0/me/drive", "https://graph.microsoft.com:444/v1.0/me/drive",
                  "https://user:pw@graph.microsoft.com/v1.0/me/drive", "https://graph.microsoft.com/v1.0/me/drive#frag",
                  "https://graph.microsoft.com/beta/me/drive", "https://graph.microsoft.com/v1.0/me/drive/../../me",
                  "https://graph.microsoft.com/v1.0/me/%2e%2e/drive", "https://graph.microsoft.com/v1.0/me/drive%25",
                  "ftp://graph.microsoft.com/v1.0/me/drive", "", None, 5, "https://graph.microsoft.com/v1.0/" + "a" * 9000):
            with self.subTest(u=u):
                with self.assertRaises(DisallowedRequest):
                    match_endpoint("GET", u)

    def test_methods_params_values(self):
        with self.assertRaises(DisallowedRequest):
            match_endpoint("DELETE", B + "/me/drive/root/children")
        with self.assertRaises(DisallowedRequest):
            match_endpoint("GET", B + "/me/drive/root/children?$filter=x")
        with self.assertRaises(DisallowedRequest):
            match_endpoint("GET", B + "/me/drive/root/children?$top=1&$top=2")
        with self.assertRaises(DisallowedRequest):
            match_endpoint("PUT", B + "/me/drive/items/root:/a.txt:/content?@microsoft.graph.conflictBehavior=replace")
        with self.assertRaises(DisallowedRequest):
            match_endpoint("PUT", B + "/me/drive/items/root:/a.txt:/content?@microsoft.graph.conflictBehavior=overwrite")
        self.assertEqual(ok("PUT", "/me/drive/items/root:/a.txt:/content?@microsoft.graph.conflictBehavior=rename"), "upload")

    def test_dangerous_endpoints_are_absent(self):
        for m, p in [("POST", "/me/drive/items/%s/permanentDelete" % ITEM), ("POST", "/me/drive/items/%s/copy" % ITEM),
                     ("POST", "/me/drive/items/%s/invite" % ITEM), ("GET", "/me/drive/items/%s/permissions" % ITEM),
                     ("POST", "/me/drive/items/%s/restore" % ITEM), ("POST", "/me/drive/items/%s/createUploadSession" % ITEM),
                     ("DELETE", "/me/drive/root"), ("DELETE", "/me/drive/items/root"), ("PATCH", "/me/drive/items/root"),
                     ("POST", "/me/drive/items/root/createLink"), ("DELETE", "/me/drive"), ("DELETE", "/me/drive/recycleBin/x"),
                     ("GET", "/me"), ("GET", "/users"), ("POST", "/me/sendMail"), ("PUT", "/me/drive/root/content"),
                     ("PUT", "/me/drive/items/x:/a/b.txt:/content"), ("PUT", "/me/drive/items/x:/a%3Ab.txt:/content")]:
            with self.subTest(p=p):
                with self.assertRaises(DisallowedRequest):
                    match_endpoint(m, B + p)

    def test_url_for_roundtrip(self):
        u = url_for("/me/drive/root/search(q='it''s a b')", {"$top": "5"})
        self.assertEqual(match_endpoint("GET", u)[0].name, "search")
        u = url_for("/me/drive/items/root:/caf\u00e9 plan #1.txt:/content", {"@microsoft.graph.conflictBehavior": "fail"})
        self.assertEqual(match_endpoint("PUT", u)[0].name, "upload")
        self.assertNotIn("#1", u)


class Retries(unittest.TestCase):
    def test_429_retry_after_seconds_then_ok(self):
        od, tr, sleeps, _ = make([gerr(429, "slow down", headers={"Retry-After": "3"}), jr({"id": "x"})])
        self.assertEqual(od.http.get("/me/drive"), {"id": "x"})
        self.assertEqual(len(tr.calls), 2)
        self.assertGreaterEqual(sleeps[0], 3)

    def test_retry_after_http_date(self):
        clk = Clock(1_800_000_000.0)
        import email.utils
        date = email.utils.formatdate(clk.t + 7, usegmt=True)
        od, tr, sleeps, _ = make([gerr(429, headers={"Retry-After": date}), jr({})], clock=clk)
        od.http.get("/me/drive")
        self.assertAlmostEqual(sleeps[0], 7, delta=1)

    def test_long_retry_after_is_returned_not_slept(self):
        od, tr, sleeps, _ = make([gerr(429, headers={"Retry-After": "900"})])
        with self.assertRaises(RateLimited) as cm:
            od.http.get("/me/drive")
        self.assertEqual(cm.exception.retry_after, 900.0)
        self.assertTrue(cm.exception.retryable)
        self.assertEqual(sleeps, [])
        self.assertEqual(len(tr.calls), 1)

    def test_retries_exhausted(self):
        od, tr, sleeps, _ = make([gerr(429)] * 10, max_retries=2)
        with self.assertRaises(RateLimited):
            od.http.get("/me/drive")
        self.assertEqual(len(tr.calls), 3)
        self.assertEqual(len(sleeps), 2)

    def test_503_and_509_and_network_retried_on_reads(self):
        od, tr, _s, _p = make([gerr(503), gerr(509, headers={"Retry-After": "1"}), TransportError("x"), jr({"ok": 1})])
        self.assertEqual(od.http.get("/me/drive"), {"ok": 1})
        self.assertEqual(len(tr.calls), 4)

    def test_non_retryable(self):
        for status, cls in ((400, BadRequest), (403, AccessDenied), (404, NotFound), (409, Conflict), (412, Conflict),
                            (423, Conflict), (413, BadRequest)):
            with self.subTest(status=status):
                od, tr, _s, _p = make([gerr(status, rid="req-1")])
                with self.assertRaises(cls) as cm:
                    od.http.get("/me/drive")
                self.assertEqual(len(tr.calls), 1)
                self.assertEqual(cm.exception.request_id, "req-1")

    def test_410_on_delta_is_resync_but_not_elsewhere(self):
        od, _t, _s, _p = make([gerr(410, "gone")])
        with self.assertRaises(ResyncRequired):
            od.http.get("/me/drive/root/delta", {"token": "x"})
        od, _t, _s, _p = make([gerr(410, "gone")])
        with self.assertRaises(NotFound):
            od.http.get("/me/drive/items/" + ITEM)

    def test_throttle_code_maps_to_rate_limited(self):
        od, _t, _s, _p = make([gerr(400, "x", code="activityLimitReached")])
        with self.assertRaises(RateLimited):
            od.http.get("/me/drive")

    def test_write_retries_only_429(self):
        od, tr, sleeps, _ = make([gerr(429, headers={"Retry-After": "1"}), jr({"id": "n"}, 201)], writes=True)
        self.assertEqual(od.http.post_json("/me/drive/root/children", {"name": "x", "folder": {}}), {"id": "n"})
        self.assertEqual(len(tr.calls), 2)
        od, tr, _s, _p = make([gerr(503)], writes=True)
        with self.assertRaises(ServerError) as cm:
            od.http.post_json("/me/drive/root/children", {"name": "x"})
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_transport_error_is_uncertain_and_not_retried(self):
        od, tr, _s, _p = make([TransportError("net")], writes=True)
        with self.assertRaises(TransportError) as cm:
            od.http.delete("/me/drive/items/" + ITEM)
        self.assertTrue(cm.exception.uncertain)
        self.assertEqual(len(tr.calls), 1)

    def test_write_429_exhausted_is_not_uncertain(self):
        od, _t, _s, _p = make([gerr(429)] * 6, writes=True, max_retries=1)
        with self.assertRaises(RateLimited) as cm:
            od.http.delete("/me/drive/items/" + ITEM)
        self.assertFalse(cm.exception.uncertain)


class Auth(unittest.TestCase):
    def test_401_refreshes_once(self):
        od, tr, _s, pc = make([gerr(401), jr({"id": "ok"})])
        self.assertEqual(od.http.get("/me/drive"), {"id": "ok"})
        self.assertEqual(pc, [False, True])
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], "Bearer " + TOKEN)
        self.assertEqual(tr.calls[1]["headers"]["Authorization"], "Bearer " + TOKEN2)

    def test_401_twice_fails(self):
        od, tr, _s, _p = make([gerr(401), gerr(401)])
        with self.assertRaises(AuthRequired):
            od.http.get("/me/drive")
        self.assertEqual(len(tr.calls), 2)

    def test_scope_checked_before_token_or_network(self):
        od, tr, _s, pc = make([], scopes=["User.Read"])
        with self.assertRaises(ScopeMissing):
            od.http.get("/me/drive")
        self.assertEqual((tr.calls, pc), ([], []))

    def test_site_search_needs_sites_scope(self):
        od, tr, _s, _p = make([], scopes=["Files.Read.All"])
        with self.assertRaises(ScopeMissing):
            od.http.get("/sites", {"search": "x"})

    def test_write_endpoint_needs_write_scope_and_switch(self):
        od, tr, _s, _p = make([], writes=True, scopes=["Files.Read.All"])
        with self.assertRaises(ScopeMissing):
            od.http.delete("/me/drive/items/" + ITEM)
        od, tr, _s, pc = make([], writes=False)
        with self.assertRaises(WritesDisabled):
            od.http.delete("/me/drive/items/" + ITEM)
        self.assertEqual((tr.calls, pc), ([], []))

    def test_get_cannot_reach_write_endpoint_and_vice_versa(self):
        od, tr, _s, _p = make([], writes=True)
        with self.assertRaises(DisallowedRequest):
            od.http._request("GET", B + "/me/drive/items/" + ITEM + "/createLink")
        with self.assertRaises(DisallowedRequest):
            od.http._request("DELETE", B + "/me/drive/items/" + ITEM, write=False)
        self.assertEqual(tr.calls, [])

    def test_provider_errors_do_not_leak(self):
        def bad(refresh=False):
            raise RuntimeError("secret " + TOKEN)
        od, _t, _s, _p = make([], token_provider=bad)
        with self.assertRaises(AuthRequired) as cm:
            od.http.get("/me/drive")
        self.assertNotIn(TOKEN, str(cm.exception))
        od, _t, _s, _p = make([], token_provider=lambda refresh=False: "")
        with self.assertRaises(AuthRequired):
            od.http.get("/me/drive")
        od, _t, _s, _p = make([], token_provider=None)
        with self.assertRaises(AuthRequired):
            od.http.get("/me/drive")

    def test_error_text_is_redacted(self):
        od, _t, _s, _p = make([gerr(400, "bad token " + TOKEN + " for alex@example.invalid " + DL)])
        with self.assertRaises(BadRequest) as cm:
            od.http.get("/me/drive")
        for s in (TOKEN, "alex@example.invalid", "tempauth=FAKETEMPAUTH"):
            self.assertNotIn(s, str(cm.exception))


class Responses(unittest.TestCase):
    def test_invalid_json_and_shapes(self):
        od, _t, _s, _p = make([(200, {}, b"<html>")])
        with self.assertRaises(InvalidResponse):
            od.http.get("/me/drive")
        od, _t, _s, _p = make([(200, {}, b"[1,2]")])
        with self.assertRaises(InvalidResponse):
            od.http.get("/me/drive")
        od, _t, _s, _p = make([(200, {}, b"  ")])
        self.assertEqual(od.http.get("/me/drive"), {})

    def test_too_large(self):
        od, _t, _s, _p = make([(200, {}, b"x" * 2048)], max_response_bytes=1024)
        with self.assertRaises(ResponseTooLarge):
            od.http.get("/me/drive")

    def test_redirect_refused_on_normal_endpoints(self):
        od, _t, _s, _p = make([(302, {"Location": "https://evil.invalid/"}, b"")])
        with self.assertRaises(DisallowedRequest):
            od.http.get("/me/drive")

    def test_next_link_pinned(self):
        od, _t, _s, _p = make([jr({"value": []})])
        exp = od.http.expected("/me/drive/root/children")
        for bad in (B + "/me/drive/items/" + ITEM + "/children", B + "/drives/x/root/children", B + "/me/drive/root"):
            with self.assertRaises(DisallowedRequest):
                od.http.get_next(bad, exp)
        with self.assertRaises(DisallowedRequest):
            od.http.get_next("https://evil.invalid/v1.0/me/drive/root/children?$skiptoken=1", exp)
        self.assertEqual(od.http.get_next(B + "/me/drive/root/children?$skiptoken=abc", exp), {"value": []})

    def test_request_headers(self):
        od, tr, _s, _p = make([jr({})])
        od.http.get("/me/drive")
        h = tr.last["headers"]
        self.assertEqual(h["Authorization"], "Bearer " + TOKEN)
        self.assertTrue(h["User-Agent"].startswith("tara-onedrive"))
        self.assertEqual(tr.last["url"], B + "/me/drive")


class Download(unittest.TestCase):
    def test_302_location_returned_not_followed(self):
        od, tr, _s, _p = make([(302, {"Location": DL}, b"")])
        self.assertEqual(od.http.get_download("/me/drive/items/%s/content" % ITEM), ("redirect", DL))
        self.assertEqual(len(tr.calls), 1)

    def test_inline_200_and_cap(self):
        od, tr, _s, _p = make([(200, {}, b"abc")])
        self.assertEqual(od.http.get_download("/me/drive/items/%s/content" % ITEM), ("inline", b"abc"))
        self.assertEqual(tr.last["max_bytes"], od.cfg.max_download_bytes)
        od, _t, _s, _p = make([(200, {}, b"x" * 20)], max_download_bytes=10)
        with self.assertRaises(DownloadRefused):
            od.http.get_download("/me/drive/items/%s/content" % ITEM)

    def test_redirect_without_location(self):
        od, _t, _s, _p = make([(302, {}, b"")])
        with self.assertRaises(InvalidResponse):
            od.http.get_download("/me/drive/items/%s/content" % ITEM)

    def test_fetch_sends_no_authorization(self):
        od, tr, _s, pc = make([(200, {}, b"filedata")])
        self.assertEqual(od.http.fetch_download_url(DL), b"filedata")
        self.assertNotIn("Authorization", tr.last["headers"])
        self.assertNotIn("authorization", {k.lower() for k in tr.last["headers"]})
        self.assertEqual(pc, [])

    def test_host_allow_list(self):
        for u in ("http://x.sharepoint.com/a", "https://evil.invalid/a", "https://sharepoint.com.evil.invalid/a",
                  "https://evilsharepoint.com/a", "https://u:p@x.sharepoint.com/a", "https://x.sharepoint.com:8443/a",
                  "https://127.0.0.1/a", "file:///etc/passwd", "", None):
            with self.subTest(u=u):
                with self.assertRaises(DownloadRefused):
                    check_download_url(u, ("sharepoint.com", "1drv.com"))
        self.assertTrue(check_download_url("https://a.b.1drv.com/x", ("sharepoint.com", "1drv.com")))
        self.assertTrue(check_download_url("https://sharepoint.com/x", ("sharepoint.com",)))

    def test_fetch_refuses_redirect_and_oversize_and_retries(self):
        od, tr, _s, _p = make([(302, {"Location": "https://169.254.169.254/"}, b"")])
        with self.assertRaises(DisallowedRequest):
            od.http.fetch_download_url(DL)
        od, _t, _s, _p = make([(200, {}, b"x" * 11)], max_download_bytes=10)
        with self.assertRaises(DownloadRefused):
            od.http.fetch_download_url(DL)
        od, tr, sleeps, _ = make([gerr(429, headers={"Retry-After": "2"}), TransportError("x"), (200, {}, b"ok")])
        self.assertEqual(od.http.fetch_download_url(DL), b"ok")
        self.assertEqual(len(tr.calls), 3)
        od, _t, _s, _p = make([gerr(429, headers={"Retry-After": "999"})])
        with self.assertRaises(RateLimited):
            od.http.fetch_download_url(DL)
        od, _t, _s, _p = make([gerr(404)])
        with self.assertRaises(NotFound):
            od.http.fetch_download_url(DL)

    def test_fetch_error_text_has_no_url(self):
        od, _t, _s, _p = make([gerr(403, "denied " + DL)])
        with self.assertRaises(AccessDenied) as cm:
            od.http.fetch_download_url(DL)
        self.assertNotIn("tempauth", str(cm.exception))


if __name__ == "__main__":
    unittest.main()
