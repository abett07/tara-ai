"""RcsTools: the policy layer. ALL rules (allow-list, opt-in, opt-out, capability, limits, approval, untrusted wrap,
size caps) live here so transports and storage cannot bypass them."""
import logging
import re
import secrets
import time

from . import content
from .companion import AndroidCompanion, NullSmsFallback
from .config import normalize_number
from .drafts import DraftStore
from .errors import (ApprovalRequired, DraftStateError, FeatureDisabled, NotFound, NotOptedIn, NotRcsCapable, OptedOut,
                     PayloadError, RateLimited, RcsError, ServerError, TargetNotAllowed, Unsupported, WritesDisabled)
from .ratelimit import SlidingLimiter
from .rbm import RbmHTTP, phone_path
from .redact import mask_number
from .sanitize import short, strip_invisible, truncate, wrap

log = logging.getLogger("tara_rcs")

SOURCE = "RCS message (sent by an external person via Google/carrier RCS)"
ACTIONS = {"send": "send_rcs", "tester": "invite_tester", "optin": "record_optin"}
_FEATURE = re.compile(r"^[A-Z0-9_]{3,60}\Z")


def _iso(ts):
    return time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(ts)) if ts else None


class RcsTools:
    def __init__(self, config, store, rbm=None, drafts=None, clock=time.time, limiter=None, sms=None, companion=None):
        self.cfg, self.store, self._clock = config, store, clock
        self.rbm = rbm if rbm is not None else RbmHTTP(config)
        self.drafts = drafts or DraftStore(clock, config.draft_ttl_seconds, config.max_drafts)
        self.limiter = limiter or SlidingLimiter(clock)
        self.sms = sms if sms is not None else NullSmsFallback()
        self.companion = companion if companion is not None else AndroidCompanion()

    # ---- guards ---------------------------------------------------------------------------------------------
    def _need_enabled(self):
        if not self.cfg.enabled:
            raise FeatureDisabled("RCS connector is disabled (enabled=True is required)")

    def _number(self, number):
        try:
            n = normalize_number(number)
        except ValueError as e:
            raise PayloadError(str(e)) from None
        if not self.cfg.number_allowed(n):
            raise TargetNotAllowed("number is not on the allow-list")
        return n

    def _limit(self, v, default=20):
        try:
            v = int(v)
        except (TypeError, ValueError):
            v = default
        return max(1, min(v, self.cfg.max_results))

    def _sms_ready(self):
        return self.cfg.sms_fallback_enabled and self.sms is not None and not isinstance(self.sms, NullSmsFallback)

    def _cached_capability(self, n):
        if self.cfg.capability_cache_seconds <= 0:
            return None             # caching switched off
        return self.store.capability(n, self.cfg.capability_cache_seconds)

    def _consent(self, n):
        """Raise unless the number has a valid, current opt-in and no opt-out."""
        if self.store.is_opted_out(n):
            raise OptedOut("this number opted out; do not message it")
        if not self.store.is_opted_in(n, self.cfg.optin_max_age_seconds):
            raise NotOptedIn("no current opt-in on record for this number (rcs_draft_optin_record, or the person "
                             "sends START)")

    # ---- read tools -----------------------------------------------------------------------------------------
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "sms_fallback_enabled": c.sms_fallback_enabled,
                "sms_provider_configured": self._sms_ready(), "agent_id_set": bool(c.agent_id),
                "allowed_numbers": sorted(mask_number(n) for n in c.allowed_numbers),
                "allowed_url_hosts": sorted(c.allowed_url_hosts), "signature_mode": c.signature_mode,
                "limits": {"send_per_minute": c.send_per_minute, "send_per_recipient_per_day": c.send_per_recipient_per_day,
                           "send_per_day": c.send_per_day, "capability_per_minute": c.capability_per_minute,
                           "tester_per_day": c.tester_per_day, "webhook_per_minute": c.webhook_per_minute},
                "route": "Google RCS Business Messaging (RBM) agent only. No on-device sending as the user.",
                "requirements": "Needs a registered and LAUNCHED brand agent, carrier approval and recipient opt-in "
                                "(unverified details; see README).",
                "privacy": "Messages and phone numbers pass through Google and carriers; stored locally in clear text."}

    def companion_status(self):
        return {"available": bool(self.companion.is_available()), "reason": self.companion.reason}

    def list_conversations(self, limit=25):
        self._need_enabled()
        rows = self.store.conversations(self.cfg.allowed_numbers, self._limit(limit, 25))
        out = [{"number": r["number"], "messages": r["messages"], "last_activity_iso": _iso(r["last_ts"]),
                "opted_in": bool(r["opted_in"]), "opted_out": bool(r["opted_out"])} for r in rows]
        return wrap(SOURCE, conversations=out)

    def read_conversation(self, number, limit=20, before_ts=None):
        self._need_enabled()
        n = self._number(number)
        if before_ts is not None and (not isinstance(before_ts, int) or isinstance(before_ts, bool)):
            raise PayloadError("before_ts must be an integer")
        rows = self.store.messages(n, self._limit(limit), before_ts)
        msgs, total, cut = [], 0, False
        for r in rows:
            text, tr = truncate(r["text"], 1000)
            total += len(text)
            if total > self.cfg.max_total_chars:
                cut = True
                break
            msgs.append({"message_id": r["msg_id"], "direction": r["direction"], "type": r["mtype"], "text": text,
                         "truncated": tr, "ts": r["ts"], "iso": _iso(r["ts"]), "status": r["status"] or None})
        return wrap(SOURCE, number=n, messages=msgs, truncated_total=cut, consent=self._consent_view(n))

    def search_messages(self, query, limit=20):
        self._need_enabled()
        if not isinstance(query, str) or not query.strip() or len(query) > 200:
            raise PayloadError("query must be 1-200 characters")
        rows = self.store.search(self.cfg.allowed_numbers, strip_invisible(query.strip()), self._limit(limit))
        res = [{"number": r["number"], "message_id": r["msg_id"], "direction": r["direction"], "iso": _iso(r["ts"]),
                "text": truncate(r["text"], 300)[0]} for r in rows]
        return wrap(SOURCE, results=res)

    def _consent_view(self, n):
        c = self.store.contact(n) or {}
        age_ok = self.store.is_opted_in(n, self.cfg.optin_max_age_seconds)
        return {"opted_in": bool(c.get("opted_in")), "opted_in_iso": _iso(c.get("opted_in_at")),
                "optin_source": short(c.get("optin_source"), 200) or None,
                "optin_current": age_ok, "opted_out": bool(c.get("opted_out")),
                "opted_out_iso": _iso(c.get("opted_out_at")), "can_draft_send": age_ok}

    def consent_status(self, number):
        self._need_enabled()
        n = self._number(number)
        return dict(self._consent_view(n), number=n)

    def list_optouts(self):
        self._need_enabled()
        return {"optouts": [{"number": r["number"], "since_iso": _iso(r["opted_out_at"])}
                            for r in self.store.optouts()]}

    def check_capability(self, number):
        """Ask Google whether this number can receive RCS from the agent (the number is sent to Google)."""
        self._need_enabled()
        n = self._number(number)
        if self.store.is_opted_out(n):
            raise OptedOut("this number opted out; do not contact it")
        hit = self._cached_capability(n)
        if hit is not None:
            return {"number": n, "rcs_capable": hit[0], "features": [f for f in hit[1].split(",") if f],
                    "cached": True, "age_seconds": hit[2]}
        if not self.limiter.hit("capability", self.cfg.capability_per_minute, 60):
            raise RateLimited("local capability-check limit reached; retry in about %d s"
                              % self.limiter.retry_after("capability", 60))
        try:
            resp = self.rbm.request("GET", phone_path(n, "capability"), {"requestId": "tara-" + secrets.token_hex(8)})
        except NotFound:
            # ASSUMPTION (unverified): 404 means the number is not RCS-reachable for this agent (or the agent is
            # not launched for that carrier). The two cases cannot be told apart here.
            self.store.set_capability(n, False, "")
            return {"number": n, "rcs_capable": False, "features": [], "cached": False,
                    "note": "Not reachable via RCS for this agent (or agent not launched for that carrier)."}
        feats = resp.get("features") if isinstance(resp.get("features"), list) else []
        feats = [f for f in feats[:30] if isinstance(f, str) and _FEATURE.match(f)]
        self.store.set_capability(n, True, ",".join(feats))
        return {"number": n, "rcs_capable": True, "features": feats, "cached": False}

    # ---- drafts ---------------------------------------------------------------------------------------------
    def _new_send_draft(self, n, spec, sms_fallback):
        if not self.cfg.agent_id:
            raise Unsupported("agent_id is not configured")
        if sms_fallback is not False and sms_fallback is not True:
            raise PayloadError("sms_fallback must be true or false")
        if sms_fallback and not self._sms_ready():
            raise FeatureDisabled("SMS fallback is off (needs sms_fallback_enabled=True and a configured provider)")
        self._consent(n)
        cap = self._cached_capability(n)
        if cap is not None and cap[0] is False and not sms_fallback:
            raise NotRcsCapable("this number was checked and is not RCS-reachable for the agent")
        payload = {"kind": "send", "to": n, "agent_id": self.cfg.agent_id, "message_id": "tara-" + secrets.token_hex(12),
                   "spec": spec, "fallback": "sms" if sms_fallback else "none"}
        d = self.drafts.create("send", payload)
        return dict(d.preview(ACTIONS["send"]), capability_known=cap is not None,
                    note="Nothing was sent. Sending needs writes_enabled and the user's approval for this exact draft.")

    def draft_text(self, number, text, suggestions=None, sms_fallback=False):
        self._need_enabled()
        n = self._number(number)
        spec = content.build_text(text, suggestions, self.cfg)
        return self._new_send_draft(n, spec, sms_fallback)

    def draft_card(self, number, title=None, description=None, media_url=None, media_height=None, suggestions=None,
                   sms_fallback=False):
        self._need_enabled()
        n = self._number(number)
        spec = content.build_card(title, description, media_url, media_height, suggestions, self.cfg)
        return self._new_send_draft(n, spec, sms_fallback)

    def draft_tester_invite(self, number):
        """Invite a phone to test an UNLAUNCHED agent (this is how a developer tries RBM on their own phone)."""
        self._need_enabled()
        n = self._number(number)
        if not self.cfg.agent_id:
            raise Unsupported("agent_id is not configured")
        if self.store.is_opted_out(n):
            raise OptedOut("this number opted out; do not contact it")
        d = self.drafts.create("tester", {"kind": "tester", "to": n, "agent_id": self.cfg.agent_id})
        return dict(d.preview(ACTIONS["tester"]), note="Nothing was sent. Google sends the person an invitation "
                    "they must accept on their phone; only testers can receive an agent that is not launched.")

    def draft_optin_record(self, number, source):
        """Record that the person opted in, with evidence. Local only, but still approval-gated (the model must
        never be able to invent consent)."""
        self._need_enabled()
        n = self._number(number)
        if not isinstance(source, str):
            raise PayloadError("source must be a string")
        src = strip_invisible(source).strip()
        if not 3 <= len(src) <= 200 or re.search(r"[\r\n\t]", src):
            raise PayloadError("source must be a single line of 3-200 characters (where/when they opted in)")
        if self.store.is_opted_out(n):
            raise OptedOut("this number opted out; only an inbound opt-in keyword from the person clears that")
        d = self.drafts.create("optin", {"kind": "optin", "to": n, "source": src})
        return dict(d.preview(ACTIONS["optin"]), note="Nothing was recorded. Approving records consent evidence.")

    def show_draft(self, draft_id):
        d = self.drafts.get(draft_id)
        return d.preview(ACTIONS[d.kind])

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- apply (the only writes) ----------------------------------------------------------------------------
    def _limits_for(self, d, n):
        if d.kind == "send":
            return (("send_min", self.cfg.send_per_minute, 60), ("send_to:" + n, self.cfg.send_per_recipient_per_day, 86400),
                    ("send_day", self.cfg.send_per_day, 86400))
        if d.kind == "tester":
            return (("tester_day", self.cfg.tester_per_day, 86400),)
        return ()

    def apply_draft(self, draft_id, approval=None):
        self._need_enabled()
        if not self.cfg.writes_enabled:
            raise WritesDisabled("writes are disabled (writes_enabled=True is required)")
        d = self.drafts.get(draft_id)
        action = ACTIONS[d.kind]
        with self.drafts.lock:
            st = d.state.get("apply")
            if st == "done":
                raise DraftStateError("draft already applied")
            if st == "sending":
                raise DraftStateError("draft is being applied")
            if st == "unknown":
                raise DraftStateError("a previous attempt has an UNKNOWN outcome: check the agent console / the "
                                      "recipient's thread manually; create a new draft if it did not arrive")
            p = d.payload
            n = self._number(p["to"])
            if d.kind == "send":
                self._consent(n)
                if p["fallback"] == "sms" and not self._sms_ready():
                    raise FeatureDisabled("SMS fallback is off")
            elif d.kind == "optin":
                if self.store.is_opted_out(n):
                    raise OptedOut("this number opted out")
            elif self.store.is_opted_out(n):
                raise OptedOut("this number opted out")
            if d.kind != "optin" and p.get("agent_id") != self.cfg.agent_id:
                raise TargetNotAllowed("agent_id changed since drafting; create a new draft")
            approver = self.cfg.approver
            if not callable(approver):
                raise ApprovalRequired("no approver configured")
            if approver(draft_id, approval, d.preview(action)) is not True:
                raise ApprovalRequired("approval missing or not valid for this draft")
            keys = self._limits_for(d, n)
            for key, lim, win in keys:
                if not self.limiter.check(key, lim, win):
                    raise RateLimited("local limit reached; retry in about %d s" % self.limiter.retry_after(key, win))
            for key, lim, win in keys:
                self.limiter.hit(key, lim, win)
            d.state["apply"] = "sending"
        try:
            if d.kind == "optin":
                result = self._do_optin(p, n)
            elif d.kind == "tester":
                result = self._do_tester(p, n)
            else:
                result = self._do_send(d, p, n)
        except RcsError as e:
            d.state["apply"] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            d.state["apply"] = "unknown"
            raise
        d.state["apply"] = "done"
        return result

    def _do_optin(self, p, n):
        self.store.set_optin(n, p["source"], int(self._clock()))
        return {"recorded": True, "number": n, "source": p["source"]}

    def _do_tester(self, p, n):
        resp = self.rbm.request("POST", phone_path(n, "testers"), None, {"agentId": p["agent_id"]}, write=True)
        log.info("tester invite sent to %s", mask_number(n))
        return {"invited": True, "number": n, "note": "The person must accept the invitation on their phone.",
                "api_reply_keys": sorted(str(k) for k in list(resp)[:10])}

    def _do_send(self, d, p, n):
        spec = p["spec"]
        try:
            resp = self.rbm.request("POST", phone_path(n, "agentMessages"),
                                    {"messageId": p["message_id"], "agentId": p["agent_id"]},
                                    content.to_rbm_body(spec), write=True)
        except NotFound:
            if p["fallback"] != "sms":
                self.store.set_capability(n, False, "")
                raise NotRcsCapable("Google reported the recipient as unreachable via RCS; nothing was sent") from None
            return self._do_sms(p, n, spec)
        name = resp.get("name")
        if not isinstance(name, str) or not name:
            e = ServerError("Google accepted the request but returned no message name")
            e.uncertain = True
            raise e
        self._remember_out(p, n, spec, "accepted")
        log.info("rcs message sent to %s", mask_number(n))
        return {"sent": True, "channel": "rcs", "message_id": p["message_id"], "to": n, "kind": spec["kind"],
                "note": "Accepted by Google; delivery is reported later by webhook events (DELIVERED/READ)."}

    def _do_sms(self, p, n, spec):
        if not self.cfg.sms_fallback_enabled:
            raise FeatureDisabled("SMS fallback is off")
        try:
            ref = self.sms.send(n, content.plain_text_of(spec))
        except RcsError:
            raise
        except Exception as e:       # provider errors may carry secrets: type only; outcome unknown
            err = ServerError("SMS provider failed (%s); outcome unknown" % type(e).__name__)
            err.uncertain = True
            raise err from None
        self._remember_out(p, n, spec, "accepted")
        return {"sent": True, "channel": "sms", "message_id": p["message_id"], "to": n, "kind": spec["kind"],
                "provider_ref": short(ref, 64),
                "note": "RCS was not available; sent as plain SMS (suggestions and media dropped)."}

    def _remember_out(self, p, n, spec, status):
        text = spec["text"] if spec["kind"] == "text" else "[card] " + content.plain_text_of(spec)
        try:
            self.store.add_message(p["message_id"], n, "out", spec["kind"], text[:self.cfg.max_stored_chars],
                                   int(self._clock()), status)
        except Exception:
            log.error("sent but could not store the outgoing message locally")
