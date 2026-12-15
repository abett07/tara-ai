#!/usr/bin/env python3
"""M3/I2 in-app shared-queue execution harness (disposable DB, inspector drive).
M3: Connectors -> composio-calendar-read -> approve run -> terminal result.
I2: seed provider settings (Groq exact) -> /reason -> approve -> terminal + receipt file.
Secrets: never read/printed here; app reads mode-0600 config files itself.
"""
import argparse, contextlib, hashlib, json, os, sqlite3, subprocess, tempfile, time
from pathlib import Path


# --- Lane pass criteria (pure; synthetic-tested in test_m3i2_inapp_harness.py) ---
# M3 = Composio Google Calendar read. I2 = Groq-direct via shared Reason queue.
# These are deliberately different: I2 must never reuse M3 criteria
# (GOOGLECALENDAR tool / ACTIVE account / item_count), which made I2 unpassable.
import re as _re
_HEX64 = _re.compile(r"^[0-9a-f]{64}$")
_SECRET_KEYS = {"api_key", "apikey", "authorization", "access_token", "token",
                "secret", "password", "composio_api_key", "groq_api_key",
                "stillroom_api_key"}
I2_BASE_URL = "https://api.groq.com/openai/v1"
I2_MODEL = "openai/gpt-oss-20b"

def _is_int(v):
    return isinstance(v, int) and not isinstance(v, bool)

def _secret_recorded(obj):
    if isinstance(obj, dict):
        return any((str(k).lower() in _SECRET_KEYS and v not in (None, "", False))
                   or _secret_recorded(v) for k, v in obj.items())
    if isinstance(obj, list):
        return any(_secret_recorded(v) for v in obj)
    return False

def m3_pass_checks(lane):
    parsed = lane.get("result_parsed") or {}
    if not isinstance(parsed, dict): parsed = {}
    return {
        "status_completed": lane.get("status") == "completed",
        "tool_googlecalendar": parsed.get("tool") == "GOOGLECALENDAR_EVENTS_LIST",
        "http_200": parsed.get("http_status") == 200,
        "account_active": parsed.get("account_status_checked") == "ACTIVE",
        "item_count_int_ge0": _is_int(parsed.get("item_count")) and parsed["item_count"] >= 0,
    }

def i2_pass_checks(lane):
    """Groq-direct criteria, aligned with the independent receipt validator."""
    pr = lane.get("provider_receipt") or {}
    if not isinstance(pr, dict): pr = {}
    usage = pr.get("usage") or {}
    result = lane.get("result")
    # note text names the rejected OmniRoute routes; exclude it from route scan
    blob = json.dumps({k: v for k, v in lane.items() if k != "note"}).lower()
    return {
        "status_completed": lane.get("status") == "completed",
        "operation_reason": lane.get("operation") == "reason",
        "queue_job_id_pos": _is_int(lane.get("queue_job_id")) and lane["queue_job_id"] > 0,
        "provider_groq_direct": lane.get("provider") == "groq-direct-in-app",
        "omniroute_false": lane.get("omniroute") is False,
        "base_url_exact": lane.get("base_url") == I2_BASE_URL,
        "model_exact": lane.get("model") == I2_MODEL,
        "groq_config_exists": lane.get("groq_config_exists") is True,
        "no_env_key": lane.get("stillroom_key_present") is False,
        "error_empty": lane.get("error") in (None, ""),
        "result_sha256_match": isinstance(result, str) and bool(result)
            and lane.get("result_sha256") == hashlib.sha256(result.encode()).hexdigest(),
        "no_omniroute_route": all(s not in blob for s in ("omniroute/free", "auto:free", "20128")),
        "pr_provider_groq": pr.get("provider") == "groq",
        "pr_route_in_app": pr.get("route") == "in_app_shared_queue_reason",
        "pr_http_200": pr.get("http_status") == 200,
        "pr_model_exact": pr.get("model") == I2_MODEL,
        "pr_request_id": bool(pr.get("request_id")),
        "pr_usage": isinstance(usage, dict) and any(
            _is_int(usage.get(k)) and usage[k] >= 0
            for k in ("total_tokens", "prompt_tokens", "completion_tokens")),
        "pr_content_len_pos": _is_int(pr.get("content_len")) and pr["content_len"] > 0,
        "pr_content_digest_hex64": isinstance(pr.get("content_digest"), str)
            and bool(_HEX64.match(pr["content_digest"])),
        "pr_fallback_none": pr.get("fallback") == "none",
        "pr_auto_retry_false": pr.get("auto_retry") is False,
        "pr_executed_at_unix_pos": _is_int(pr.get("executed_at_unix")) and pr["executed_at_unix"] > 0,
        "secret_not_recorded": pr.get("secret_recorded", False) is False
            and not _secret_recorded(lane),
    }

def m3_lane_pass(lane): return all(m3_pass_checks(lane).values())
def i2_lane_pass(lane): return all(i2_pass_checks(lane).values())

def main():
    global binary, out, db, receipt
    ap = argparse.ArgumentParser()
    ap.add_argument("--binary", type=Path, required=True)
    ap.add_argument("--out", type=Path, required=True)
    ap.add_argument("--lane", choices=["m3", "i2", "both"], default="both")
    args = ap.parse_args()
    binary, out = args.binary.resolve(), args.out.resolve()
    out.mkdir(parents=True, exist_ok=True)
    db = out / "synthetic.sqlite3"
    receipt = {"binary": str(binary), "binary_sha256": hashlib.file_digest(binary.open("rb"), "sha256").hexdigest(),
               "started_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"), "lanes": {}}

    def sql(q, p=(), write=False):
        with contextlib.closing(sqlite3.connect(db, timeout=10)) as c:
            r = c.execute(q, p).fetchall()
            if write: c.commit()
            return r

    def inspect(sock, *params):
        env = dict(os.environ); env["PATH"] = str(Path.home() / ".cargo/bin") + ":" + env.get("PATH", "")
        env.setdefault("DISPLAY", ":0"); env.setdefault("XDG_RUNTIME_DIR", "/run/user/1000")
        r = subprocess.run(["rune", "inspect", *params, "--socket", str(sock)],
                           capture_output=True, text=True, timeout=20, env=env)
        if r.returncode != 0:
            raise RuntimeError(f"inspect {params} rc={r.returncode} {r.stderr[-400:]}")
        return json.loads(r.stdout) if r.stdout.strip() else None

    def until(fn, secs=60, label=""):
        end = time.monotonic() + secs
        while time.monotonic() < end:
            try:
                v = fn()
                if v: return v
            except Exception:
                pass
            time.sleep(0.25)
        raise TimeoutError(label)

    def graph(root):
        yield root
        for ch in root.get("children", []): yield from graph(ch)

    def keys(sock):
        tree = inspect(sock, "tree")
        return tree, {n.get("key") for n in graph(tree["tree"]["accessibility"]) if n.get("key")}

    def click(sock, widget, secs=30):
        def attempt():
            tree, ks = keys(sock)
            if widget not in ks: return None
            try:
                a = inspect(sock, "action", "--revision", str(tree["revision"]), "--key", widget, "click")
            except RuntimeError as e:
                if "revision" in str(e).lower(): return None
                raise
            return a if a and a.get("dispatched") else None
        return until(attempt, secs, f"click {widget}")

    @contextlib.contextmanager
    def app(label, extra_env=None):
        env = {k: v for k, v in os.environ.items() if k in {"PATH", "HOME", "LANG", "LC_ALL", "XDG_RUNTIME_DIR", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY"}}
        env.setdefault("XDG_RUNTIME_DIR", "/run/user/1000")
        env.setdefault("WAYLAND_DISPLAY", "wayland-0")
        env.setdefault("DISPLAY", ":0")
        env["PATH"] = str(Path.home() / ".cargo/bin") + ":" + env.get("PATH", "")
        env.update(STILLROOM_DB_PATH=str(db), STILLROOM_CREDENTIAL_DIR=str(out / "credentials"))
        if extra_env: env.update(extra_env)
        with tempfile.TemporaryDirectory(prefix="tara-m3i2-") as run, (out / f"{label}.log").open("w") as log:
            sock = Path(run) / "rune.sock"
            proc = subprocess.Popen([str(binary), "--inspect-socket", str(sock), "--max-duration", "300",
                                     "--size", "1440x1000", "--scale", "1"],
                                    env=env, stdout=log, stderr=subprocess.STDOUT)
            try:
                until(lambda: sock.exists() and inspect(sock, "hello"), 65, "hello")
                yield sock
            finally:
                if proc.poll() is None:
                    proc.terminate()
                    try: proc.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        proc.kill(); proc.wait(timeout=5)

    def max_run():
        try: return sql("SELECT COALESCE(MAX(id),0) FROM agent_runs")[0][0]
        except Exception: return 0

    def wait_run(rid, secs=90):
        def get():
            rows = sql("SELECT status,result,error,operation,payload FROM agent_runs WHERE id=?", (rid,))
            if rows and rows[0][0] in ("completed", "failed", "unknown", "cancelled", "denied"):
                return rows[0]
            return None
        return until(get, secs, f"run {rid} terminal")

    def approve_new_run(sock, prev, secs=90):
        rid = until(lambda: (sql("SELECT id FROM agent_runs WHERE id>? ORDER BY id LIMIT 1", (prev,)) or [None])[0], 30, "new run")
        rid = rid[0]
        until(lambda: sql("SELECT status FROM agent_runs WHERE id=?", (rid,))[0][0] == "awaiting", 30, "awaiting")
        click(sock, f"run-{rid}-approve", 30)
        t0 = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        status, result, error, op, payload = wait_run(rid, secs)
        return {"queue_job_id": rid, "operation": op, "payload": payload, "status": status,
                "result": result, "error": error, "approved_at": t0,
                "terminal_at": time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                "result_sha256": hashlib.sha256((result or "").encode()).hexdigest() if result else None}

    # seed DB + provider settings for I2
    with app("seed") as sock:
        _, ks = keys(sock)
        receipt["seed_keys_sample"] = sorted(ks)[:80]
    if args.lane in ("i2", "both"):
        sql("UPDATE settings SET live=1, base_url='https://api.groq.com/openai/v1', model='openai/gpt-oss-20b', chatgpt_client=NULL WHERE id=1", write=True)
        receipt["i2_settings"] = sql("SELECT live,base_url,model FROM settings WHERE id=1")[0]

    if args.lane in ("m3", "both"):
        lane = {"tool": "GOOGLECALENDAR_EVENTS_LIST", "arguments": {"calendar_id": "primary", "max_results": 1}}
        try:
            extra = {k: os.environ[k] for k in ("TARA_COMPOSIO_ENV_FILE",) if os.environ.get(k)}
            cfg = Path(extra.get("TARA_COMPOSIO_ENV_FILE", Path.home() / ".config/tara/composio.env"))
            lane["config_path"] = str(cfg); lane["config_exists"] = cfg.exists()
            if cfg.exists(): lane["config_mode"] = oct(cfg.stat().st_mode & 0o777)
            with app("m3", extra) as sock:
                prev = max_run()
                nav = None
                for k in ("drawer-connectors", "settings-connectors", "menu-connectors"):
                    _, ks = keys(sock)
                    if k in ks:
                        click(sock, k); nav = k; break
                if nav is None and "settings" in keys(sock)[1]:
                    click(sock, "settings"); time.sleep(0.5)
                    click(sock, "settings-connectors"); nav = "settings>settings-connectors"
                lane["nav"] = nav
                time.sleep(0.5)
                _, ks = keys(sock)
                lane["connectors_keys"] = sorted(k for k in ks if "composio" in k or "connector" in k)
                click(sock, "composio-calendar-read", 30)
                lane.update(approve_new_run(sock, prev))
                try:
                    parsed = json.loads(lane.get("result") or "{}")
                except Exception:
                    parsed = {}
                lane["result_parsed"] = parsed
                lane["pass_checks"] = m3_pass_checks(lane)
                lane["pass"] = all(lane["pass_checks"].values())
        except Exception as e:
            lane["pass"] = False; lane["harness_error"] = f"{type(e).__name__}: {e}"
        receipt["lanes"]["m3"] = lane

    if args.lane in ("i2", "both"):
        lane = {"provider": "groq-direct-in-app", "omniroute": False,
                "note": "Literal OmniRoute/Free-Auto rejected on pin (port20128/auto:free); Groq-direct generic provider via shared Reason queue.",
                "model": "openai/gpt-oss-20b", "base_url": "https://api.groq.com/openai/v1"}
        i2file = out / "i2-provider-receipt.json"
        try:
            i2env = {"TARA_I2_RECEIPT_FILE": str(i2file), "STILLROOM_API_BASE_URL": "https://api.groq.com/openai/v1"}
            for k in ("STILLROOM_API_KEY", "TARA_GROQ_ENV_FILE"):
                if os.environ.get(k): i2env[k] = os.environ[k]
            gcfg = Path(i2env.get("TARA_GROQ_ENV_FILE", Path.home() / ".config/tara/groq.env"))
            lane["groq_config_path"] = str(gcfg); lane["groq_config_exists"] = gcfg.exists()
            lane["stillroom_key_present"] = "STILLROOM_API_KEY" in i2env
            with app("i2", i2env) as sock:
                prev = max_run()
                inspect(sock, "input", json.dumps([{"focus_key": "message-input"},
                        {"t": 0.15, "type": "type", "text": "/reason Reply with exactly: I2 LIVE OK"}]))
                click(sock, "send", 30)
                lane.update(approve_new_run(sock, prev, 120))
                if i2file.exists():
                    lane["provider_receipt"] = json.loads(i2file.read_text())
                    lane["provider_receipt_sha256"] = hashlib.file_digest(i2file.open("rb"), "sha256").hexdigest()
                try:
                    parsed = json.loads(lane.get("result") or "{}")
                except Exception:
                    parsed = {}
                lane["result_parsed"] = parsed
                lane["pass_checks"] = i2_pass_checks(lane)
                lane["pass"] = all(lane["pass_checks"].values())
        except Exception as e:
            lane["pass"] = False; lane["harness_error"] = f"{type(e).__name__}: {e}"
        receipt["lanes"]["i2"] = lane

    receipt["finished_at"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    (out / "receipt.json").write_text(json.dumps(receipt, indent=2))
    print(json.dumps(receipt, indent=2))

if __name__ == "__main__":
    main()
