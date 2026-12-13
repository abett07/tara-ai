import unittest

from tara_shopping import DEFAULT_UA, ShoppingConfig
from tara_shopping.config import valid_domain
from tara_shopping.errors import DomainNotAllowed, InvalidUrl
from tara_shopping.redact import install_log_redaction, log_url, redact
from tara_shopping.urls import canonical_url, product_key, validate_url

from .helpers import A, B


def cfg(**kw):
    kw.setdefault("enabled", True)
    kw.setdefault("allowed_domains", [A, B])
    return ShoppingConfig(**kw)


class ConfigTests(unittest.TestCase):
    def test_off_by_default(self):
        c = ShoppingConfig()
        self.assertFalse(c.enabled)
        self.assertEqual(c.allowed_domains, frozenset())
        self.assertEqual(c.history_path, ":memory:")

    def test_enabled_must_be_literal_true(self):
        for v in ("true", 1, "1", None, [1]):
            self.assertFalse(ShoppingConfig(enabled=v).enabled)
        self.assertTrue(ShoppingConfig(enabled=True).enabled)

    def test_domain_validation(self):
        for good in ["example.com", "Shop.Example.COM", "a-b.example.org", "alpha-shop.example"]:
            self.assertTrue(valid_domain(good), good)
        for bad in ["localhost", "127.0.0.1", "10.0.0.1", "[::1]", "intranet", "nas.local", "x.internal", "a_b.com",
                    "http://a.com", "a.com/path", "", None, "-a.com", "a..com", "router.lan"]:
            self.assertFalse(valid_domain(bad), repr(bad))
        with self.assertRaises(ValueError):
            ShoppingConfig(allowed_domains=["127.0.0.1"])

    def test_host_allowed_subdomain_but_not_lookalike(self):
        c = cfg(allowed_domains=["example.com"])
        self.assertTrue(c.host_allowed("example.com"))
        self.assertTrue(c.host_allowed("www.example.com"))
        self.assertTrue(c.host_allowed("WWW.EXAMPLE.COM."))
        self.assertFalse(c.host_allowed("evilexample.com"))
        self.assertFalse(c.host_allowed("example.com.evil.org"))
        self.assertFalse(c.host_allowed(""))

    def test_user_agent_validation(self):
        self.assertEqual(ShoppingConfig().user_agent, DEFAULT_UA)
        for bad in ["short", "bad\r\nHeader: x" + "y" * 10, "\u00e9" * 20, "x" * 300, None]:
            with self.assertRaises(ValueError):
                ShoppingConfig(user_agent=bad)

    def test_limits_clamped(self):
        c = ShoppingConfig(min_interval=0, max_retries=99, max_redirects=99, timeout=9999, max_response_bytes=10 ** 12,
                           max_urls_per_call=999)
        self.assertEqual((c.min_interval, c.max_retries, c.max_redirects, c.timeout), (0.5, 5, 5, 60))
        self.assertEqual((c.max_response_bytes, c.max_urls_per_call), (8 * 1024 * 1024, 25))

    def test_from_env(self):
        c = ShoppingConfig.from_env({"TARA_SHOPPING_ENABLED": "1", "TARA_SHOPPING_DOMAINS": "a-b.example, c-d.example",
                                     "TARA_SHOPPING_HISTORY": "/tmp/x.db"})
        self.assertTrue(c.enabled)
        self.assertEqual(sorted(c.allowed_domains), ["a-b.example", "c-d.example"])
        self.assertEqual(c.history_path, "/tmp/x.db")
        self.assertFalse(ShoppingConfig.from_env({}).enabled)

    def test_repr_has_no_details(self):
        self.assertNotIn(A, repr(cfg()))


class UrlTests(unittest.TestCase):
    def setUp(self):
        self.c = cfg()

    def test_valid_and_canonical(self):
        got = validate_url("https://ALPHA-SHOP.example/p/1?b=2&a=1&utm_source=x&fbclid=zz#frag", self.c)
        self.assertEqual(got, "https://alpha-shop.example/p/1?a=1&b=2")

    def test_subdomain(self):
        self.assertEqual(validate_url("https://www.alpha-shop.example", self.c), "https://www.alpha-shop.example/")

    def test_rejections(self):
        cases = ["http://alpha-shop.example/p", "ftp://alpha-shop.example/p", "//alpha-shop.example/p", "javascript:alert(1)",
                 "https://user:pw@alpha-shop.example/p", "https://alpha-shop.example@evil.example/p",
                 "https://alpha-shop.example:8443/p", "https://127.0.0.1/p", "https://[::1]/p", "https://192.168.1.5/",
                 "https://alpha-shop.example/p q", "https://alpha-shop.example/a\\b", "", "   ", None, 5, "https://",
                 "https://alpha-shop.example/" + "a" * 2100]
        for bad in cases:
            with self.assertRaises(InvalidUrl, msg=repr(bad)[:60]):
                validate_url(bad, self.c)

    def test_not_allowlisted(self):
        for bad in ["https://evil.example/p", "https://alpha-shop.example.evil.example/p", "https://xalpha-shop.example/"]:
            with self.assertRaises(DomainNotAllowed):
                validate_url(bad, self.c)

    def test_non_ascii_host_rejected(self):
        with self.assertRaises((InvalidUrl, DomainNotAllowed)):
            validate_url("https://alpha-sh\u00f6p.example/p", self.c)

    def test_port_443_ok(self):
        self.assertEqual(validate_url("https://alpha-shop.example:443/p", self.c), "https://alpha-shop.example/p")

    def test_product_key_stable_and_tracking_insensitive(self):
        k1 = product_key("https://alpha-shop.example/p/1?utm_campaign=a")
        k2 = product_key("https://alpha-shop.example/p/1")
        self.assertEqual(k1, k2)
        self.assertNotEqual(k1, product_key("https://alpha-shop.example/p/2"))
        self.assertTrue(k1.startswith("p_"))

    def test_keeps_non_tracking_params(self):
        self.assertEqual(canonical_url("https://a-b.example/p?variant=3&utm_medium=e"), "https://a-b.example/p?variant=3")


class RedactTests(unittest.TestCase):
    def test_redact(self):
        s = redact("GET https://alpha-shop.example/p?token=abc&x=1 Authorization: Bearer abc.def mail a@b.com Cookie: sid=1")
        for leak in ("token=abc", "abc.def", "a@b.com", "sid=1", "x=1"):
            self.assertNotIn(leak, s)

    def test_secrets_param(self):
        self.assertNotIn("hunter22", redact("pw hunter22", ["hunter22"]))

    def test_log_url_drops_query_and_userinfo(self):
        self.assertEqual(log_url("https://u:p@a-b.example/x/y?q=1#f"), "https://a-b.example/x/y")

    def test_filter_installed_once(self):
        a = install_log_redaction("tara_shopping.t")
        b = install_log_redaction("tara_shopping.t")
        self.assertIs(a, b)
        self.assertEqual(len(a.filters), 1)


if __name__ == "__main__":
    unittest.main()
