import ast
import os
import re
import unittest

import tara_shopping
from tara_shopping import build_tool_registry, call_tool
from tara_shopping.errors import RateLimited

from .helpers import A, ld, make, page, product, u

PA = u(A, "/p/1")
FORBIDDEN = re.compile(r"buy|purchase|cart|checkout|order|pay|login|signin|sign_in|password|card|account|cookie|session", re.I)
PKG = os.path.dirname(tara_shopping.__file__)


def read_src(name):
    with open(os.path.join(PKG, name), encoding="utf-8") as f:
        return f.read()


def reg(routes=None, **cfg):
    tools, tr, clock = make(routes, **cfg)
    return build_tool_registry(tools), tr, tools


class RegistryTests(unittest.TestCase):
    def test_tool_names_and_no_purchase_surface(self):
        r, _, _ = reg()
        self.assertEqual(sorted(r), ["shopping_check_price_drop", "shopping_compare", "shopping_fetch_product",
                                     "shopping_forget_history", "shopping_info", "shopping_price_history", "shopping_research"])
        for name, spec in r.items():
            self.assertIsNone(FORBIDDEN.search(name), name)
            self.assertEqual(spec["inputSchema"]["additionalProperties"], False)
            for prop in spec["inputSchema"]["properties"]:
                self.assertIsNone(FORBIDDEN.search(prop), prop)

    def test_call_ok_and_wrapped(self):
        r, _, _ = reg({PA: page(ld(product()))})
        out = call_tool(r, "shopping_fetch_product", {"url": PA})
        self.assertFalse(out["isError"])
        self.assertTrue(out["result"]["untrusted"])

    def test_unknown_tool_and_purchase_names_rejected(self):
        r, _, _ = reg()
        for n in ("shopping_buy", "shopping_add_to_cart", "shopping_checkout", "shopping_login", "", "shopping_pay"):
            self.assertEqual(call_tool(r, n, {})["error"]["type"], "unknown_tool")

    def test_unexpected_and_missing_arguments(self):
        r, tr, _ = reg()
        out = call_tool(r, "shopping_fetch_product", {"url": PA, "cookie": "x"})
        self.assertEqual(out["error"]["type"], "invalid_arguments")
        self.assertEqual(call_tool(r, "shopping_fetch_product", {})["error"]["type"], "invalid_arguments")
        self.assertEqual(tr.calls, [])

    def test_error_mapping(self):
        r, _, _ = reg({PA: (429, {"Retry-After": "900"}, b"")})
        out = call_tool(r, "shopping_fetch_product", {"url": PA})
        self.assertEqual((out["isError"], out["error"]["type"], out["error"]["retry_after"]), (True, "rate_limited", 900.0))
        out = call_tool(r, "shopping_fetch_product", {"url": "https://evil.example/x?token=abc"})
        self.assertEqual(out["error"]["type"], "domain_not_allowed")
        self.assertNotIn("abc", str(out))

    def test_disabled_error(self):
        r, tr, _ = reg(enabled=False)
        self.assertEqual(call_tool(r, "shopping_info")["error"]["type"], "feature_disabled")

    def test_forget_all_error(self):
        r, _, _ = reg()
        self.assertEqual(call_tool(r, "shopping_forget_history", {"all": True})["error"]["type"], "confirmation_required")

    def test_rate_limited_error_carries_retry_after(self):
        self.assertEqual(RateLimited("x", 5).retry_after, 5)


class StaticSafetyTests(unittest.TestCase):
    """The package is read-only research: no purchase/cart/checkout/login/payment code, no cookie handling."""

    def _modules(self):
        for fn in sorted(os.listdir(PKG)):
            if fn.endswith(".py"):
                text = read_src(fn)
                yield fn, text, ast.parse(text)

    def test_no_forbidden_imports(self):
        banned = {"http.cookiejar", "http.cookies", "smtplib", "socket", "ssl", "subprocess", "ftplib", "webbrowser", "requests"}
        for fn, _, tree in self._modules():
            for node in ast.walk(tree):
                names = []
                if isinstance(node, ast.Import):
                    names = [a.name for a in node.names]
                elif isinstance(node, ast.ImportFrom):
                    names = [node.module or ""]
                for n in names:
                    self.assertNotIn(n, banned, "%s imports %s" % (fn, n))

    def test_no_purchase_or_login_identifiers(self):
        for fn, _, tree in self._modules():
            for node in ast.walk(tree):
                name = getattr(node, "name", None) if isinstance(node, (ast.FunctionDef, ast.ClassDef)) else None
                if name:
                    self.assertIsNone(re.search(r"buy|purchase|cart|checkout|login|signin|password|payment|cookie", name, re.I),
                                      "%s:%s" % (fn, name))

    def test_only_get_requests_and_https(self):
        src = read_src("http.py")
        self.assertEqual(re.findall(r'"(POST|PUT|PATCH|DELETE)"', src), [])
        self.assertNotIn("HTTPCookieProcessor", src)
        self.assertNotIn("http://", src.replace("Accept", ""))

    def test_no_embedded_secrets(self):
        for fn, text, _ in self._modules():
            self.assertIsNone(re.search(r"(?i)(api[_-]?key|secret|token)\s*=\s*[\"'][A-Za-z0-9]{12,}", text), fn)


if __name__ == "__main__":
    unittest.main()
