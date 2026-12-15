#!/usr/bin/env python3
"""Offline synthetic tests for m3i2-inapp-harness lane pass criteria.

No app launch, network, account, or secret. Regression: I2 pass previously
copy-pasted M3 criteria (GOOGLECALENDAR/ACTIVE/item_count), so a genuine
Groq-direct I2 lane could never pass. Run: python3 -m unittest -v <this file>
"""
import copy, hashlib, importlib.util, os, unittest

_spec = importlib.util.spec_from_file_location(
    "m3i2_harness", os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                 "m3i2-inapp-harness.py"))
H = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(H)  # import must not launch the app (main guard)

def sha(s): return hashlib.sha256(s.encode()).hexdigest()

GOOD_I2 = {
    "provider": "groq-direct-in-app", "omniroute": False,
    "note": "Literal OmniRoute/Free-Auto rejected on pin (port20128/auto:free); "
            "Groq-direct generic provider via shared Reason queue.",
    "model": "openai/gpt-oss-20b", "base_url": "https://api.groq.com/openai/v1",
    "groq_config_exists": True, "stillroom_key_present": False,
    "queue_job_id": 2, "operation": "reason", "status": "completed",
    "result": "I2 LIVE OK", "error": None, "result_sha256": sha("I2 LIVE OK"),
    "result_parsed": {},
    "provider_receipt": {
        "provider": "groq", "route": "in_app_shared_queue_reason",
        "http_status": 200, "model": "openai/gpt-oss-20b",
        "request_id": "req_synthetic",
        "usage": {"prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15},
        "content_digest": sha("I2 LIVE OK"), "content_len": 10,
        "executed_at_unix": 1797300000, "fallback": "none", "auto_retry": False,
    },
}
GOOD_M3 = {
    "status": "completed",
    "result_parsed": {"tool": "GOOGLECALENDAR_EVENTS_LIST", "http_status": 200,
                      "account_status_checked": "ACTIVE", "item_count": 0},
}

class I2Pass(unittest.TestCase):
    def lane(self, mutate=None):
        lane = copy.deepcopy(GOOD_I2)
        if mutate: mutate(lane)
        return lane

    def test_good_groq_direct_passes_without_any_m3_fields(self):
        lane = self.lane()
        self.assertNotIn("tool", lane["result_parsed"])
        self.assertTrue(H.i2_lane_pass(lane), H.i2_pass_checks(lane))

    def test_m3_shaped_lane_does_not_pass_i2(self):
        # The old bug: M3-shaped result + any provider_receipt passed I2.
        lane = self.lane(lambda l: l.update(
            result_parsed={"tool": "GOOGLECALENDAR_EVENTS_LIST", "http_status": 200,
                           "account_status_checked": "ACTIVE", "item_count": 1},
            provider_receipt={}))
        self.assertFalse(H.i2_lane_pass(lane))

    def test_each_groq_direct_criterion_is_enforced(self):
        cases = [
            ("status_completed", lambda l: l.update(status="failed")),
            ("operation_reason", lambda l: l.update(operation="mcp_call")),
            ("queue_job_id_pos", lambda l: l.update(queue_job_id=0)),
            ("provider_groq_direct", lambda l: l.update(provider="omniroute")),
            ("omniroute_false", lambda l: l.update(omniroute=True)),
            ("base_url_exact", lambda l: l.update(base_url="http://localhost:20128/v1")),
            ("model_exact", lambda l: l.update(model="auto:free")),
            ("groq_config_exists", lambda l: l.update(groq_config_exists=False)),
            ("no_env_key", lambda l: l.update(stillroom_key_present=True)),
            ("error_empty", lambda l: l.update(error="boom")),
            ("result_sha256_match", lambda l: l.update(result_sha256=sha("other"))),
            ("pr_provider_groq", lambda l: l["provider_receipt"].update(provider="omniroute")),
            ("pr_route_in_app", lambda l: l["provider_receipt"].update(route="direct_cli")),
            ("pr_http_200", lambda l: l["provider_receipt"].update(http_status=429)),
            ("pr_model_exact", lambda l: l["provider_receipt"].update(model="auto:free")),
            ("pr_request_id", lambda l: l["provider_receipt"].update(request_id="")),
            ("pr_usage", lambda l: l["provider_receipt"].update(usage={})),
            ("pr_content_len_pos", lambda l: l["provider_receipt"].update(content_len=0)),
            ("pr_content_digest_hex64", lambda l: l["provider_receipt"].update(content_digest="zz")),
            ("pr_fallback_none", lambda l: l["provider_receipt"].update(fallback="omniroute")),
            ("pr_auto_retry_false", lambda l: l["provider_receipt"].update(auto_retry=True)),
            ("pr_executed_at_unix_pos", lambda l: l["provider_receipt"].update(executed_at_unix=0)),
            ("secret_not_recorded", lambda l: l["provider_receipt"].update(api_key="synthetic-not-real")),
        ]
        for check, mutate in cases:
            with self.subTest(check=check):
                checks = H.i2_pass_checks(self.lane(mutate))
                self.assertFalse(checks[check], checks)
                self.assertFalse(all(checks.values()))

    def test_missing_provider_receipt_fails(self):
        lane = self.lane(lambda l: l.pop("provider_receipt"))
        self.assertFalse(H.i2_lane_pass(lane))

    def test_bool_is_not_int_for_counts(self):
        lane = self.lane(lambda l: l["provider_receipt"].update(content_len=True))
        self.assertFalse(H.i2_pass_checks(lane)["pr_content_len_pos"])

class M3Pass(unittest.TestCase):
    def test_good_m3_passes(self):
        self.assertTrue(H.m3_lane_pass(copy.deepcopy(GOOD_M3)))

    def test_m3_criteria_unchanged_and_bool_item_count_rejected(self):
        for mutate in (
            lambda l: l.update(status="failed"),
            lambda l: l["result_parsed"].update(tool="OTHER"),
            lambda l: l["result_parsed"].update(http_status=500),
            lambda l: l["result_parsed"].update(account_status_checked="EXPIRED"),
            lambda l: l["result_parsed"].update(item_count=None),
            lambda l: l["result_parsed"].update(item_count=True),
            lambda l: l["result_parsed"].update(item_count=-1),
        ):
            lane = copy.deepcopy(GOOD_M3); mutate(lane)
            self.assertFalse(H.m3_lane_pass(lane), lane)

if __name__ == "__main__":
    unittest.main()
