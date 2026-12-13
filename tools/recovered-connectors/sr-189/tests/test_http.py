import unittest

from tara_shopping.errors import (DomainNotAllowed, FetchError, InvalidUrl, RateLimited, ResponseTooLarge,
                                  RobotsDisallowed, TooManyRedirects, TransportError, UnsupportedContent)
from tara_shopping.http import parse_retry_after

from .helpers import A, B, ld, make, page, product, u

P1, P2 = u(A, "/p/1"), u(A, "/p/2")
OK = page(ld(product()))


def robots(text, status=200):
    return (status, {"Content-Type": "text/plain"}, text)


def fetch(tools, url):
    return tools.fetcher.get(url)


class RobotsTests(unittest.TestCase):
    def test_allow_when_no_robots(self):
        tools, tr, _ = make({P1: OK})
        self.assertEqual(fetch(tools, P1).status, 200)

    def test_disallow_path_blocks_without_fetching_page(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("User-agent: *\nDisallow: /private\n"), u(A, "/private/x"): OK, P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, u(A, "/private/x"))
        self.assertEqual(tr.product_calls(), [])
        self.assertEqual(fetch(tools, P1).status, 200)

    def test_our_user_agent_specifically_blocked(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("User-agent: TaraShoppingResearch\nDisallow: /\n"), P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)

    def test_other_agent_block_does_not_apply(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("User-agent: SomeoneElse\nDisallow: /\n"), P1: OK})
        self.assertEqual(fetch(tools, P1).status, 200)

    def test_403_robots_means_disallow(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("", 403), P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)

    def test_5xx_and_transport_error_are_conservative_and_retried_later(self):
        tools, tr, clock = make({u(A, "/robots.txt"): [robots("", 500), robots("")], P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)
        clock.t += 301
        self.assertEqual(fetch(tools, P1).status, 200)
        tools, tr, _ = make({u(A, "/robots.txt"): OSError("down"), P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)

    def test_oversized_robots_is_disallow(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("#" * 5000 + "\n"), P1: OK}, max_robots_bytes=1000)
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)

    def test_robots_redirect_to_other_host_is_disallow(self):
        tools, tr, _ = make({u(A, "/robots.txt"): (301, {"Location": u(B, "/robots.txt")}, b""), P1: OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)

    def test_robots_same_host_redirect_followed(self):
        tools, tr, _ = make({u(A, "/robots.txt"): (301, {"Location": u(A, "/r2.txt")}, b""),
                             u(A, "/r2.txt"): robots("User-agent: *\nDisallow: /p/2\n"), P1: OK, P2: OK})
        self.assertEqual(fetch(tools, P1).status, 200)
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P2)

    def test_robots_cached_per_host_then_expires(self):
        tools, tr, clock = make({P1: OK, P2: OK}, cache_ttl=0, robots_ttl=100)
        fetch(tools, P1)
        fetch(tools, P2)
        self.assertEqual(sum(c["url"].endswith("/robots.txt") for c in tr.calls), 1)
        clock.t += 101
        fetch(tools, P1)
        self.assertEqual(sum(c["url"].endswith("/robots.txt") for c in tr.calls), 2)

    def test_crawl_delay_honored_and_capped(self):
        tools, tr, _ = make({u(A, "/robots.txt"): robots("User-agent: *\nCrawl-delay: 10\n"), P1: OK, P2: OK})
        fetch(tools, P1)
        fetch(tools, P2)
        t = [c["t"] for c in tr.product_calls()]
        self.assertGreaterEqual(t[1] - t[0], 10)
        tools, tr, _ = make({u(A, "/robots.txt"): robots("User-agent: *\nCrawl-delay: 999\n"), P1: OK, P2: OK})
        fetch(tools, P1)
        fetch(tools, P2)
        t = [c["t"] for c in tr.product_calls()]
        self.assertLessEqual(t[1] - t[0], 30.5)


class PolitenessTests(unittest.TestCase):
    def test_per_host_spacing(self):
        tools, tr, _ = make({P1: OK, P2: OK})
        fetch(tools, P1)
        fetch(tools, P2)
        t = [c["t"] for c in tr.calls]
        self.assertTrue(all(b - a >= 2.0 for a, b in zip(t, t[1:])), t)

    def test_different_hosts_do_not_wait_for_each_other(self):
        tools, tr, clock = make({P1: OK, u(B, "/x"): OK})
        t0 = clock.t
        fetch(tools, P1)
        fetch(tools, u(B, "/x"))
        self.assertEqual(clock.t - t0, 4.0)      # 2 s robots->page gap on each host; none across hosts

    def test_headers_are_honest_and_minimal(self):
        tools, tr, _ = make({P1: OK})
        fetch(tools, P1)
        for c in tr.calls:
            self.assertEqual(c["method"], "GET")
            h = {k.lower(): v for k, v in c["headers"].items()}
            self.assertTrue(h["user-agent"].startswith("TaraShoppingResearch/"))
            self.assertEqual(h["accept-encoding"], "identity")
            for forbidden in ("cookie", "authorization", "referer", "x-api-key"):
                self.assertNotIn(forbidden, h)

    def test_set_cookie_is_ignored_and_never_replayed(self):
        tools, tr, _ = make({P1: page(ld(product()), headers={"Set-Cookie": "sid=abc; Path=/"}), P2: OK}, cache_ttl=0)
        fetch(tools, P1)
        fetch(tools, P2)
        for c in tr.calls:
            self.assertNotIn("cookie", {k.lower() for k in c["headers"]})

    def test_size_cap_passed_to_transport(self):
        tools, tr, _ = make({P1: OK}, max_response_bytes=20000)
        fetch(tools, P1)
        self.assertEqual(tr.product_calls()[0]["max_bytes"], 20000)

    def test_cache_within_ttl(self):
        tools, tr, clock = make({P1: OK}, cache_ttl=300)
        a = fetch(tools, P1)
        b = fetch(tools, P1 + "?utm_source=mail")
        self.assertFalse(a.from_cache)
        self.assertTrue(b.from_cache)
        self.assertEqual(len(tr.product_calls()), 1)
        clock.t += 301
        self.assertFalse(fetch(tools, P1).from_cache)
        self.assertEqual(len(tr.product_calls()), 2)

    def test_cache_disabled(self):
        tools, tr, _ = make({P1: OK}, cache_ttl=0)
        fetch(tools, P1)
        fetch(tools, P1)
        self.assertEqual(len(tr.product_calls()), 2)


class RetryTests(unittest.TestCase):
    def test_429_retry_after_waited_then_ok(self):
        tools, tr, clock = make({P1: [(429, {"Retry-After": "5"}, b""), OK]}, cache_ttl=0)
        fetch(tools, P1)
        t = [c["t"] for c in tr.product_calls()]
        self.assertGreaterEqual(t[1] - t[0], 5)

    def test_retry_after_too_long_raises_with_value(self):
        tools, tr, _ = make({P1: (429, {"Retry-After": "300"}, b"")})
        with self.assertRaises(RateLimited) as cm:
            fetch(tools, P1)
        self.assertEqual(cm.exception.retry_after, 300.0)
        self.assertEqual(len(tr.product_calls()), 1)

    def test_429_forever_gives_up(self):
        tools, tr, _ = make({P1: (429, {"Retry-After": "1"}, b"")}, max_retries=2)
        with self.assertRaises(RateLimited):
            fetch(tools, P1)
        self.assertEqual(len(tr.product_calls()), 3)

    def test_503_backoff(self):
        tools, tr, _ = make({P1: [(503, {}, b""), OK]}, cache_ttl=0)
        self.assertEqual(fetch(tools, P1).status, 200)

    def test_5xx_then_ok_and_5xx_forever(self):
        tools, tr, _ = make({P1: [(500, {}, b""), OK]})
        self.assertEqual(fetch(tools, P1).status, 200)
        tools, tr, _ = make({P1: (502, {}, b"")}, max_retries=1)
        with self.assertRaises(FetchError) as cm:
            fetch(tools, P1)
        self.assertEqual(cm.exception.status, 502)
        self.assertEqual(len(tr.product_calls()), 2)

    def test_404_not_retried(self):
        tools, tr, _ = make({P1: (404, {}, b"nope")})
        with self.assertRaises(FetchError) as cm:
            fetch(tools, P1)
        self.assertEqual(cm.exception.status, 404)
        self.assertEqual(len(tr.product_calls()), 1)

    def test_retry_after_parsing(self):
        self.assertEqual(parse_retry_after("7"), 7.0)
        self.assertIsNone(parse_retry_after("soon"))
        self.assertIsNone(parse_retry_after(None))
        self.assertEqual(parse_retry_after("Wed, 21 Oct 2015 07:28:00 GMT", now=2e9), 0.0)

    def test_transport_errors_mapped(self):
        tools, tr, _ = make({P1: OSError("boom secret=1")})
        with self.assertRaises(TransportError) as cm:
            fetch(tools, P1)
        self.assertNotIn("secret", str(cm.exception))


class RedirectTests(unittest.TestCase):
    def test_redirect_to_other_allowed_host(self):
        tools, tr, _ = make({P1: (302, {"Location": u(B, "/new")}, b""), u(B, "/new"): OK})
        p = fetch(tools, P1)
        self.assertEqual(p.url, u(B, "/new"))
        self.assertTrue(any(c["url"] == u(B, "/robots.txt") for c in tr.calls))

    def test_relative_redirect(self):
        tools, tr, _ = make({P1: (301, {"Location": "/p/2?utm_source=x"}, b""), P2: OK})
        self.assertEqual(fetch(tools, P1).url, P2)

    def test_redirect_off_allowlist_refused(self):
        tools, tr, _ = make({P1: (302, {"Location": "https://evil.example/steal?secret=1"}, b"")})
        with self.assertRaises(DomainNotAllowed) as cm:
            fetch(tools, P1)
        self.assertNotIn("secret", str(cm.exception))

    def test_redirect_to_http_or_ip_refused(self):
        for loc in ("http://alpha-shop.example/p", "https://10.0.0.1/p", "https://user@alpha-shop.example/p"):
            tools, tr, _ = make({P1: (302, {"Location": loc}, b"")})
            with self.assertRaises(InvalidUrl):
                fetch(tools, P1)

    def test_redirect_loop(self):
        tools, tr, _ = make({P1: (302, {"Location": P1}, b"")}, max_redirects=3)
        with self.assertRaises(TooManyRedirects):
            fetch(tools, P1)

    def test_redirect_without_location(self):
        tools, tr, _ = make({P1: (302, {}, b"")})
        with self.assertRaises(FetchError):
            fetch(tools, P1)

    def test_redirect_target_robots_checked(self):
        tools, tr, _ = make({P1: (302, {"Location": u(B, "/new")}, b""), u(B, "/robots.txt"): robots("User-agent: *\nDisallow: /\n"),
                             u(B, "/new"): OK})
        with self.assertRaises(RobotsDisallowed):
            fetch(tools, P1)


class BodyTests(unittest.TestCase):
    def test_too_large(self):
        tools, tr, _ = make({P1: page("x" * 20001)}, max_response_bytes=10000)
        # the transport honors max_bytes + 1 in real life; simulate that
        inner = tools.fetcher._transport
        tools.fetcher._transport = lambda m, url, h, t, mb: (inner(m, url, h, t, mb) if url.endswith("robots.txt")
                                                             else (200, {"Content-Type": "text/html"}, b"x" * (mb + 1)))
        with self.assertRaises(ResponseTooLarge):
            fetch(tools, P1)

    def test_content_types(self):
        for ctype in ("image/png", "application/pdf", "application/octet-stream", ""):
            tools, tr, _ = make({P1: page("x", ctype=ctype)})
            with self.assertRaises(UnsupportedContent):
                fetch(tools, P1)
        for ctype in ("application/json", "application/ld+json; charset=utf-8", "TEXT/HTML"):
            tools, tr, _ = make({P1: page("{}", ctype=ctype)})
            self.assertEqual(fetch(tools, P1).status, 200)

    def test_charset(self):
        tools, tr, _ = make({P1: page(b"caf\xe9", ctype="text/html; charset=iso-8859-1")})
        self.assertEqual(fetch(tools, P1).text, "caf\u00e9")
        tools, tr, _ = make({P1: page(b"caf\xc3\xa9", ctype="text/html; charset=bogus-enc")})
        self.assertEqual(fetch(tools, P1).text, "caf\u00e9")

    def test_invalid_urls_never_hit_transport(self):
        tools, tr, _ = make({})
        for bad in ("http://alpha-shop.example/", "https://evil.example/", "https://127.0.0.1/"):
            with self.assertRaises((InvalidUrl, DomainNotAllowed)):
                fetch(tools, bad)
        self.assertEqual(tr.calls, [])


if __name__ == "__main__":
    unittest.main()
