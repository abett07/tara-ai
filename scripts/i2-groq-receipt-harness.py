#!/usr/bin/env python3
"""I2 Groq free-tier receipt harness (ready-to-run, fail-closed).

Proves, once a Groq Free-plan key is provisioned by the owner, exactly one
completion on an exact allowlisted free model, recording model id + usage
tokens, capturing every zero-charge-relevant field the API returns and
flagging the fields it does not (plan / payment method / cost) as requiring
a dashboard screenshot + operator attestation before an I2 live receipt is
sealed. Credit stays 0 until that live zero-charge receipt exists.

Safety contract:
- No account/key creation, no payment. Key from GROQ_API_KEY env or a
  --key-file with mode 600 (group/other-readable files are refused).
  The key is never printed, logged, or written to evidence.
- Routing is asserted BEFORE the key is read and before any network:
  provider must be exactly "groq", base URL exactly
  https://api.groq.com/openai/v1, model an exact free entry in the
  reviewed catalog, and any fallback provider/URL is a hard denial.
  OmniRoute "auto:free" / port 20128 are rejected, matching provider.rs.
- Exactly ONE attempt. No retries ever: a 429 (or any failure) is
  terminal, recorded with Retry-After / x-ratelimit-* headers, and the
  harness exits without switching provider. There is no paid fallback.
- Default is --dry-run (validate routing/catalog/key custody, no network).
  Network happens only with explicit --live.

Catalog digest and receipt seal use the identical canonical encoding as
src/i2_free_receipt.rs (domain + u64be length-prefixed fields, SHA-256),
cross-checked by a shared test vector in both test suites.

Exit codes: 0 ok / dry-run ready, 2 config/catalog/key denial (no network
attempted), 3 HTTP 429 terminal, 4 other HTTP/parse failure terminal.
"""
import argparse
import hashlib
import json
import os
import stat
import sys
import time
import urllib.error
import urllib.request

MARKER = "I2-RECEIPT-0825"
GROQ_BASE_URL = "https://api.groq.com/openai/v1"
GROQ_CHAT_URL = GROQ_BASE_URL + "/chat/completions"
PROMPT = "Reply with exactly: TARA-I2-OK"
MAX_COMPLETION_TOKENS = 128
REASONING_EFFORT = "low"
NOT_RETURNED = "NOT_RETURNED_BY_API"
RATE_HEADERS = (
    "retry-after",
    "x-ratelimit-limit-requests",
    "x-ratelimit-remaining-requests",
    "x-ratelimit-reset-requests",
    "x-ratelimit-limit-tokens",
    "x-ratelimit-remaining-tokens",
    "x-ratelimit-reset-tokens",
)


class Deny(Exception):
    """Fail-closed denial before any network attempt (exit 2)."""


def digest_fields(domain, fields):
    h = hashlib.sha256()
    h.update(domain.encode())
    for field in fields:
        b = str(field).encode()
        h.update(len(b).to_bytes(8, "big"))
        h.update(b)
    return h.hexdigest()


def catalog_digest(entries):
    fields = []
    for e in sorted(entries, key=lambda x: (x["provider"], x["model"])):
        fields += [e["provider"], e["model"], str(e["free"]).lower(),
                   str(e["cost_microunits_per_1k_tokens"])]
    return digest_fields("tara.i2.free-catalog.v1", fields)


def load_catalog(path):
    """Reviewed catalog JSON: list of {provider, model, free,
    cost_microunits_per_1k_tokens}. No file = empty catalog = deny all,
    the justified default until a live free catalog is verified."""
    if not path:
        return []
    with open(path, encoding="utf-8") as fh:
        entries = json.load(fh)
    if not isinstance(entries, list):
        raise Deny("catalog must be a JSON list")
    seen = set()
    for e in entries:
        if not isinstance(e, dict) or set(e) != {
                "provider", "model", "free", "cost_microunits_per_1k_tokens"}:
            raise Deny("catalog entry has wrong key set")
        if (e["provider"], e["model"]) in seen:
            raise Deny("catalog has duplicate entry")
        seen.add((e["provider"], e["model"]))
        cost = e["cost_microunits_per_1k_tokens"]
        if not isinstance(e["free"], bool) or not isinstance(cost, int) or cost < 0:
            raise Deny("catalog entry has invalid free/cost")
        if e["free"] and cost != 0:
            raise Deny("free catalog entry must price at exactly 0")
        if not e["free"] and cost == 0:
            raise Deny("paid catalog entry must price above 0")
    return entries


def assert_routing(provider, base_url, model, fallback_provider,
                   fallback_url, entries):
    """No-paid-fallback routing assertion. Raises Deny; returns the exact
    free catalog entry on success. Runs before key read / network."""
    if fallback_provider or fallback_url:
        raise Deny("fallback provider/URL configured: paid fallback is "
                   "forbidden, failure must fail closed")
    if provider != "groq":
        raise Deny(f"provider {provider!r} is not the exact reviewed 'groq'")
    if base_url.rstrip("/") != GROQ_BASE_URL:
        raise Deny(f"base URL {base_url!r} is not the exact pinned "
                   f"{GROQ_BASE_URL} (auto:free/20128 gateways rejected)")
    if not model or model.strip().lower() == "auto:free":
        raise Deny("model must be an exact catalog model, never auto:free")
    for e in entries:
        if e["provider"] == "groq" and e["model"] == model:
            if not e["free"] or e["cost_microunits_per_1k_tokens"] != 0:
                raise Deny(f"model {model!r} is a paid catalog entry")
            return e
    raise Deny(f"model {model!r} is not in the reviewed free catalog "
               "(empty catalog denies everything)")


def read_key(env, key_file):
    """Key custody: env or mode-600 file. Value is never logged."""
    if key_file:
        mode = stat.S_IMODE(os.stat(key_file).st_mode)
        if mode & 0o077:
            raise Deny(f"key file mode {mode:03o} is group/other-readable; "
                       "chmod 600 required")
        with open(key_file, encoding="utf-8") as fh:
            key = fh.read().strip()
    else:
        key = (env.get("GROQ_API_KEY") or "").strip()
    if not key:
        raise Deny("no Groq key provisioned (GROQ_API_KEY env or "
                   "--key-file mode600); harness stays ready, credit 0")
    return key


def classify_status(status, headers):
    """Terminal classification. auto_retry/fallback are always off."""
    retry_after = headers.get("retry-after")
    try:
        retry_after = int(retry_after) if retry_after is not None else None
    except ValueError:
        retry_after = None
    if status == 200:
        kind = "completed"
    elif status == 429:
        kind = "rate_limited_429"
    elif status in (401, 403):
        kind = "auth_rejected"
    elif status >= 500:
        kind = "upstream_error"
    else:
        kind = "http_error"
    return {"kind": kind, "status": status, "retry_after_secs": retry_after,
            "auto_retry": False, "fallback": "none", "terminal": status != 200}


def seal_receipt(receipt):
    fields = [receipt["schema_version"], receipt["source"],
              receipt["provider"], receipt["model"], receipt["request_id"],
              receipt["prompt_tokens"], receipt["completion_tokens"],
              receipt["total_tokens"], receipt["cost_microunits"],
              receipt["currency"], receipt["billing_plan"],
              receipt["catalog_digest"], receipt["issued_at_unix"]]
    receipt = dict(receipt)
    receipt["receipt_digest"] = digest_fields(
        "tara.i2.zero-cost-receipt.v1", fields)
    return receipt


def live_transport(request):
    """One POST, redirects refused, HTTP errors returned not raised."""
    class NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(NoRedirect)
    req = urllib.request.Request(
        request["url"], data=json.dumps(request["body"]).encode(),
        headers=request["headers"], method="POST")
    try:
        with opener.open(req, timeout=30) as resp:
            return resp.status, {k.lower(): v for k, v in resp.headers.items()}, resp.read()
    except urllib.error.HTTPError as err:
        return err.code, {k.lower(): v for k, v in err.headers.items()}, err.read()


def run(args, env=None, transport=None, now=None):
    env = os.environ if env is None else env
    now = int(time.time()) if now is None else now
    entries = load_catalog(args.catalog)
    entry = assert_routing(args.provider, args.base_url, args.model,
                           args.fallback_provider, args.fallback_url, entries)
    digest = catalog_digest(entries)
    key = read_key(env, args.key_file)  # after routing assertion
    evidence = {
        "schema": "tara.i2.groq-receipt-evidence.v1",
        "marker": MARKER,
        "mode": "live" if args.live else "dry_run",
        "routing_assertion": {
            "provider": "groq", "base_url": GROQ_BASE_URL,
            "model": args.model, "catalog_entry_free": entry["free"],
            "catalog_digest": digest, "fallback": "none",
            "paid_fallback_possible": False,
        },
        "request": {
            "attempts_planned": 1, "retries": 0, "fallback": "none",
            "max_completion_tokens": MAX_COMPLETION_TOKENS,
            "reasoning_effort": REASONING_EFFORT, "temperature": 0, "stream": False,
            "prompt_sha256": hashlib.sha256(PROMPT.encode()).hexdigest(),
            "key_present": True, "key_logged": False,
        },
        "zero_charge": {
            "api_returned_cost": NOT_RETURNED,
            "billing_plan": NOT_RETURNED,
            "payment_method_on_file": NOT_RETURNED,
            "dashboard_screenshot_required": True,
            "dashboard_fields_needed": [
                "plan name shows Free",
                "no payment method on file",
                "usage/billing for the request date shows $0.00",
            ],
            "operator_attested_dashboard": bool(args.attest_dashboard),
        },
        "receipt_status": "NOT_RUN_DRY_RUN" if not args.live else "PENDING",
        "credit": 0,
    }
    if not args.live:
        return 0, evidence, None

    transport = transport or live_transport
    request = {
        "url": GROQ_CHAT_URL,
        "headers": {"Authorization": f"Bearer {key}",
                    "Content-Type": "application/json"},
        "body": {"model": args.model, "max_completion_tokens": MAX_COMPLETION_TOKENS,
                 "reasoning_effort": REASONING_EFFORT,
                 "temperature": 0, "stream": False,
                 "messages": [{"role": "user", "content": PROMPT}]},
    }
    status, headers, raw = transport(request)  # exactly one attempt
    headers = {k.lower(): v for k, v in headers.items()}
    outcome = classify_status(status, headers)
    evidence["request"]["attempts_made"] = 1
    evidence["outcome"] = outcome
    evidence["rate_limit_headers"] = {
        k: headers[k] for k in RATE_HEADERS if k in headers}
    if status == 429:
        evidence["receipt_status"] = "RATE_LIMITED_429_TERMINAL_NO_RETRY_NO_FALLBACK"
        return 3, evidence, None
    if status != 200:
        evidence["receipt_status"] = "FAILED_TERMINAL_NO_FALLBACK"
        return 4, evidence, None
    try:
        body = json.loads(raw)
        usage = body["usage"]
        prompt_tokens = int(usage["prompt_tokens"])
        completion_tokens = int(usage["completion_tokens"])
        total_tokens = int(usage["total_tokens"])
        content = body["choices"][0]["message"]["content"]
        request_id = str(body.get("id") or body.get("x_groq", {}).get("id") or "")
        returned_model = str(body["model"])
    except (ValueError, KeyError, IndexError, TypeError) as err:
        evidence["receipt_status"] = f"MALFORMED_RESPONSE_TERMINAL: {type(err).__name__}"
        return 4, evidence, None
    evidence["response"] = {
        "request_id": request_id, "model_requested": args.model,
        "model_returned": returned_model, "content": content,
        "usage": {"prompt_tokens": prompt_tokens,
                  "completion_tokens": completion_tokens,
                  "total_tokens": total_tokens},
        "api_returned_cost_field_present": any(
            k in body for k in ("cost", "cost_microunits", "billing", "plan")),
    }
    if returned_model != args.model:
        evidence["receipt_status"] = "MODEL_MISMATCH_TERMINAL_NO_RECEIPT"
        return 4, evidence, None
    if prompt_tokens <= 0 or prompt_tokens + completion_tokens != total_tokens:
        evidence["receipt_status"] = "TOKEN_TOTAL_MISMATCH_TERMINAL_NO_RECEIPT"
        return 4, evidence, None
    if not request_id:
        evidence["receipt_status"] = "MISSING_REQUEST_ID_TERMINAL_NO_RECEIPT"
        return 4, evidence, None
    if not args.attest_dashboard:
        # API alone cannot prove Free plan / no payment method / $0.
        evidence["receipt_status"] = (
            "COMPLETION_RECORDED_PENDING_DASHBOARD_ATTESTATION_CREDIT_0")
        return 0, evidence, None
    receipt = seal_receipt({
        "schema_version": 1, "source": "live_provider", "provider": "groq",
        "model": args.model, "request_id": request_id,
        "prompt_tokens": prompt_tokens,
        "completion_tokens": completion_tokens,
        "total_tokens": total_tokens, "cost_microunits": 0,
        "currency": "USD", "billing_plan": "free",
        "catalog_digest": digest, "issued_at_unix": now,
        "receipt_digest": "",
    })
    evidence["receipt_status"] = "LIVE_RECEIPT_SEALED_PENDING_INDEPENDENT_QA"
    return 0, evidence, receipt


PROBE_429_DESIGN = {
    "marker": MARKER,
    "live_429_probe": "DESIGN_ONLY_NOT_EXECUTED",
    "why_not_burn_quota": (
        "Deliberately exhausting the free quota to force a live 429 would "
        "waste the owner's allowance and prove nothing the mocked-429 tests "
        "do not; the harness instead treats any real 429 as terminal."),
    "design": [
        "exactly one attempt per harness invocation; no retry loop exists",
        "on 429: capture Retry-After + x-ratelimit-* headers into evidence, "
        "exit 3, seal no receipt, switch to no other provider",
        "operator waits at least Retry-After before any manual re-run; "
        "re-run is a new explicit --live invocation, never automatic",
        "mocked 429 in test_i2_groq_receipt_harness.py proves one-call, "
        "no-retry, no-fallback behavior offline",
    ],
    "paid_fallback": "none; routing assertion rejects any fallback config "
                     "before key read or network",
}


def main(argv=None):
    p = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    p.add_argument("--model", help="exact reviewed free catalog model id")
    p.add_argument("--catalog", help="reviewed catalog JSON (default: empty, deny-all)")
    p.add_argument("--key-file", help="mode-600 file containing the Groq key")
    p.add_argument("--provider", default="groq")
    p.add_argument("--base-url", default=GROQ_BASE_URL)
    p.add_argument("--fallback-provider", default=None,
                   help="exists only to be rejected by the routing assertion")
    p.add_argument("--fallback-url", default=None,
                   help="exists only to be rejected by the routing assertion")
    p.add_argument("--live", action="store_true",
                   help="actually send the one completion (default: dry-run)")
    p.add_argument("--attest-dashboard", action="store_true",
                   help="operator attests dashboard shows Free plan, no "
                        "payment method, $0.00; required to seal receipt")
    p.add_argument("--out-dir", help="write evidence.json (+ receipt.json if sealed)")
    p.add_argument("--probe-429-design", action="store_true",
                   help="print the live-safe 429 probe design; no network")
    args = p.parse_args(argv)
    if args.probe_429_design:
        print(json.dumps(PROBE_429_DESIGN, indent=2))
        return 0
    if not args.model:
        p.error("--model is required (exact catalog model, never auto:free)")
    try:
        code, evidence, receipt = run(args)
    except Deny as err:
        print(json.dumps({"marker": MARKER, "denied_fail_closed": str(err),
                          "network_attempted": False, "credit": 0}, indent=2))
        return 2
    if args.out_dir:
        os.makedirs(args.out_dir, exist_ok=True)
        with open(os.path.join(args.out_dir, "evidence.json"), "w",
                  encoding="utf-8") as fh:
            json.dump(evidence, fh, indent=2)
        if receipt is not None:
            with open(os.path.join(args.out_dir, "receipt.json"), "w",
                      encoding="utf-8") as fh:
                json.dump(receipt, fh, indent=2)
    print(json.dumps(evidence, indent=2))
    if receipt is not None:
        print(json.dumps({"sealed_receipt": receipt}, indent=2))
    return code


if __name__ == "__main__":
    sys.exit(main())
