#!/usr/bin/env python3
"""Offline tests for the I2 Groq receipt harness. Mock transport only:
no account, key, or network. Run: python3 -m unittest -v (this file)."""
import importlib.util
import json
import os
import tempfile
import unittest
from types import SimpleNamespace

_spec = importlib.util.spec_from_file_location(
    "harness", os.path.join(os.path.dirname(os.path.abspath(__file__)),
                            "i2-groq-receipt-harness.py"))
H = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(H)

# Same mock catalog as src/i2_free_receipt.rs tests; digest is the shared
# cross-language vector also asserted in the Rust suite.
MOCK_CATALOG = [
    {"provider": "groq", "model": "mock-free-model-a", "free": True,
     "cost_microunits_per_1k_tokens": 0},
    {"provider": "groq", "model": "mock-free-model-b", "free": True,
     "cost_microunits_per_1k_tokens": 0},
    {"provider": "groq", "model": "mock-paid-model", "free": False,
     "cost_microunits_per_1k_tokens": 500},
]
MOCK_CATALOG_DIGEST = (
    "221b0d2159146e758da3329c932557583ba12742abee4f1aa0f7ce07f0073e04")
FAKE_KEY = "gsk_fake_test_key_never_logged"


def args(**over):
    base = dict(model="mock-free-model-a", catalog=None, key_file=None,
                provider="groq", base_url=H.GROQ_BASE_URL,
                fallback_provider=None, fallback_url=None, live=True,
                attest_dashboard=False, out_dir=None, probe_429_design=False)
    base.update(over)
    return SimpleNamespace(**base)


class CatalogCase(unittest.TestCase):
    def setUp(self):
        fd, self.catalog_path = tempfile.mkstemp(suffix=".json")
        with os.fdopen(fd, "w") as fh:
            json.dump(MOCK_CATALOG, fh)
        self.addCleanup(os.unlink, self.catalog_path)

    def run_harness(self, transport, **over):
        over.setdefault("catalog", self.catalog_path)
        return H.run(args(**over), env={"GROQ_API_KEY": FAKE_KEY},
                     transport=transport, now=1_800_000_000)


def ok_body(**over):
    body = {"id": "chatcmpl-mock-1", "model": "mock-free-model-a",
            "choices": [{"message": {"content": "TARA-I2-OK"}}],
            "usage": {"prompt_tokens": 12, "completion_tokens": 4,
                      "total_tokens": 16}}
    body.update(over)
    return json.dumps(body).encode()


class RoutingAssertion(CatalogCase):
    def test_catalog_digest_matches_rust_vector(self):
        self.assertEqual(H.catalog_digest(MOCK_CATALOG), MOCK_CATALOG_DIGEST)
        self.assertEqual(H.catalog_digest(list(reversed(MOCK_CATALOG))),
                         MOCK_CATALOG_DIGEST)

    def test_paid_fallback_config_denied_before_network(self):
        calls = []
        for over in ({"fallback_provider": "openai"},
                     {"fallback_url": "https://api.openai.com/v1"},
                     {"provider": "openai"},
                     {"base_url": "http://127.0.0.1:20128/v1"},
                     {"model": "auto:free"},
                     {"model": "mock-paid-model"},
                     {"model": "unknown-model"}):
            with self.assertRaises(H.Deny, msg=str(over)):
                self.run_harness(lambda r: calls.append(r), **over)
        self.assertEqual(calls, [])  # fail closed: zero network attempts

    def test_empty_catalog_denies_everything(self):
        with self.assertRaises(H.Deny):
            H.run(args(catalog=None), env={"GROQ_API_KEY": FAKE_KEY},
                  transport=lambda r: self.fail("network attempted"))


class KeyCustody(CatalogCase):
    def test_missing_key_denied_no_network(self):
        with self.assertRaises(H.Deny):
            H.run(args(catalog=self.catalog_path), env={},
                  transport=lambda r: self.fail("network attempted"))

    def test_key_file_must_be_mode600_and_key_never_logged(self):
        fd, path = tempfile.mkstemp()
        self.addCleanup(os.unlink, path)
        with os.fdopen(fd, "w") as fh:
            fh.write(FAKE_KEY)
        os.chmod(path, 0o644)
        with self.assertRaises(H.Deny):
            self.run_harness(lambda r: self.fail("network"), key_file=path)
        os.chmod(path, 0o600)
        code, evidence, _ = H.run(
            args(catalog=self.catalog_path, key_file=path, live=False),
            env={}, transport=lambda r: self.fail("dry-run network"))
        self.assertEqual(code, 0)
        self.assertNotIn(FAKE_KEY, json.dumps(evidence))


class Completion(CatalogCase):
    def test_exact_completion_recorded_pending_dashboard(self):
        calls = []
        def transport(req):
            calls.append(req)
            return 200, {"x-ratelimit-remaining-requests": "99"}, ok_body()
        code, evidence, receipt = self.run_harness(transport)
        self.assertEqual((code, len(calls)), (0, 1))
        self.assertEqual(calls[0]["url"], H.GROQ_CHAT_URL)
        self.assertEqual(calls[0]["body"]["model"], "mock-free-model-a")
        self.assertEqual(calls[0]["body"]["max_completion_tokens"], 128)
        self.assertEqual(calls[0]["body"]["reasoning_effort"], "low")
        self.assertNotIn("max_tokens", calls[0]["body"])
        self.assertFalse(calls[0]["body"]["stream"])
        self.assertEqual(evidence["response"]["usage"]["total_tokens"], 16)
        self.assertEqual(evidence["response"]["model_returned"],
                         "mock-free-model-a")
        # API returns no cost/plan/payment fields: flagged, not fabricated.
        self.assertEqual(evidence["zero_charge"]["billing_plan"],
                         "NOT_RETURNED_BY_API")
        self.assertTrue(evidence["zero_charge"]["dashboard_screenshot_required"])
        self.assertIsNone(receipt)  # no attestation -> no sealed receipt
        self.assertEqual(evidence["credit"], 0)
        self.assertNotIn(FAKE_KEY, json.dumps(evidence))

    def test_attested_completion_seals_live_receipt(self):
        code, evidence, receipt = self.run_harness(
            lambda r: (200, {}, ok_body()), attest_dashboard=True)
        self.assertEqual(code, 0)
        self.assertEqual(receipt["source"], "live_provider")
        self.assertEqual(receipt["cost_microunits"], 0)
        self.assertEqual(receipt["billing_plan"], "free")
        self.assertEqual(receipt["catalog_digest"], MOCK_CATALOG_DIGEST)
        resealed = H.seal_receipt({**receipt, "receipt_digest": ""})
        self.assertEqual(receipt["receipt_digest"], resealed["receipt_digest"])

    def test_model_or_token_lie_seals_no_receipt(self):
        for body in (ok_body(model="mock-paid-model"),
                     ok_body(usage={"prompt_tokens": 12,
                                    "completion_tokens": 4,
                                    "total_tokens": 99})):
            code, evidence, receipt = self.run_harness(
                lambda r, b=body: (200, {}, b), attest_dashboard=True)
            self.assertEqual(code, 4)
            self.assertIsNone(receipt)


class RateLimitAndFailure(CatalogCase):
    def test_mock_429_terminal_one_call_no_retry_no_fallback(self):
        calls = []
        def transport(req):
            calls.append(req)
            return 429, {"retry-after": "30",
                         "x-ratelimit-remaining-requests": "0"}, b"{}"
        code, evidence, receipt = self.run_harness(transport)
        self.assertEqual((code, len(calls)), (3, 1))
        self.assertEqual(evidence["outcome"]["kind"], "rate_limited_429")
        self.assertEqual(evidence["outcome"]["retry_after_secs"], 30)
        self.assertFalse(evidence["outcome"]["auto_retry"])
        self.assertEqual(evidence["outcome"]["fallback"], "none")
        self.assertEqual(evidence["rate_limit_headers"]["retry-after"], "30")
        self.assertIsNone(receipt)

    def test_401_and_500_terminal_one_call(self):
        for status in (401, 500):
            calls = []
            code, evidence, receipt = self.run_harness(
                lambda r, s=status: (calls.append(r), (s, {}, b"{}"))[1])
            self.assertEqual((code, len(calls)), (4, 1))
            self.assertTrue(evidence["outcome"]["terminal"])
            self.assertIsNone(receipt)

    def test_dry_run_validates_without_network(self):
        code, evidence, receipt = self.run_harness(
            lambda r: self.fail("dry-run must not network"), live=False)
        self.assertEqual(code, 0)
        self.assertEqual(evidence["receipt_status"], "NOT_RUN_DRY_RUN")
        self.assertIsNone(receipt)


if __name__ == "__main__":
    unittest.main()
