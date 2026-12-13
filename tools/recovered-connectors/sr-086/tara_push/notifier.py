"""Policy + delivery: minimal notifications, dedup, quiet hours, rate limits, digest queue, approved detail drafts."""
import time

from .drafts import DraftStore
from .errors import (ApprovalRequired, DraftStateError, FeatureDisabled, InvalidNotification)
from .models import OutMessage, check_category, check_dedup_key, check_ref, parse_priority, priority_name
from .policy import bypasses_quiet, dedup_hash, in_quiet_hours
from .redact import redact_content
from .sanitize import clean_text

MINIMAL_BODY = "Open T.A.R.A. for details."
URGENT = 5


class Notifier:
    def __init__(self, cfg, sender, log, clock=time.time, approver=None, drafts=None, extra_secrets=()):
        self.cfg, self.sender, self.log, self.clock, self.approver = cfg, sender, log, clock, approver
        self.drafts = drafts or DraftStore(clock, cfg.draft_ttl, cfg.max_drafts)
        self.extra_secrets = list(extra_secrets)

    # ---- helpers
    def _require(self):
        if not (self.cfg.enabled and self.cfg.writes_enabled):
            raise FeatureDisabled("push notifications are off (enabled and writes_enabled must both be True)")

    def _known_secrets(self):
        fn = getattr(self.sender, "known_secrets", None)
        return list(fn()) if fn else self.cfg.secrets()

    def _rate_blocked(self, now, priority):
        if self.log.count_sent_since(now - 86400) >= self.cfg.max_per_day:
            return True
        return priority < URGENT and self.log.count_sent_since(now - 3600) >= self.cfg.max_per_hour

    def _queue(self, now, category, prio, reason, ref, dh, status):
        if self.log.pending_count() >= self.cfg.max_pending:
            self.log.record(now, category, prio, self.cfg.backend, "minimal", "suppressed_rate_limit", dedup=dh)
            return {"status": "suppressed_rate_limit", "queued": False}
        self.log.add_pending(now, category, prio, reason, ref, dh)
        self.log.record(now, category, prio, self.cfg.backend, "minimal", status, dedup=dh)
        return {"status": status, "queued": True}

    def _deliver(self, msg, category, mode, dh=None):
        now = self.clock()
        res = self.sender.send(msg)
        self.log.record(now, category, msg.priority, self.cfg.backend, mode, res["status"], res["attempts"],
                        res["http_status"], res["error_code"], dh)
        self.log.purge(now, self.cfg.log_retention_days, self.cfg.max_log_rows)
        out = dict(res)
        out["mode"] = mode
        return out

    # ---- minimal notifications (the only text that leaves the machine without a human approval)
    def notify(self, category, priority="default", dedup_key=None, ref=None):
        """Send (or queue) a minimal notification: a fixed label for the category and "Open T.A.R.A. for details."
        Free text from callers is never accepted here."""
        self._require()
        category = check_category(category)
        if category not in self.cfg.allowed_categories:
            raise InvalidNotification("category is not allowed")
        prio, ref, key = parse_priority(priority), check_ref(ref), check_dedup_key(dedup_key)
        now, dh = self.clock(), dedup_hash(category, key, ref)
        if self.cfg.dedup_window_s and self.log.seen_dedup(dh, now - self.cfg.dedup_window_s):
            self.log.record(now, category, prio, self.cfg.backend, "minimal", "suppressed_duplicate", dedup=dh)
            return {"status": "suppressed_duplicate"}
        if self.cfg.digest_enabled and prio <= self.cfg.digest_below_priority:
            return self._queue(now, category, prio, "digest", ref, dh, "queued_digest")
        if in_quiet_hours(self.cfg, now) and not bypasses_quiet(self.cfg, prio):
            return self._queue(now, category, prio, "quiet", ref, dh, "deferred_quiet")
        if self._rate_blocked(now, prio):
            return self._queue(now, category, prio, "rate", ref, dh, "rate_queued")
        msg = OutMessage("T.A.R.A. - " + self.cfg.category_labels[category], MINIMAL_BODY, prio,
                         self.cfg.click_url(ref), "minimal")
        return self._deliver(msg, category, "minimal", dh)

    def flush_digest(self):
        """Send ONE notification summarising queued items (digest, quiet-hours and rate-limited ones)."""
        self._require()
        now = self.clock()
        if self.log.pending_count() == 0:
            return {"status": "empty"}
        rows = self.log.pending_rows(self.cfg.digest_max_items)
        top = min(max(r["priority"] for r in rows), 4)
        if in_quiet_hours(self.cfg, now) and not bypasses_quiet(self.cfg, top):
            return {"status": "quiet_hours", "pending": self.log.pending_count()}
        if self._rate_blocked(now, top):
            return {"status": "rate_limited", "pending": self.log.pending_count()}
        counts = {}
        for r in rows:
            counts[r["category"]] = counts.get(r["category"], 0) + 1
        n = len(rows)
        body = MINIMAL_BODY
        if self.cfg.digest_show_counts:
            body = ", ".join("%s x%d" % (c, k) for c, k in sorted(counts.items())) + ". " + MINIMAL_BODY
        msg = OutMessage("T.A.R.A. - %d update%s" % (n, "" if n == 1 else "s"), body, max(top, 2),
                         self.cfg.click_url(None), "digest")
        res = self._deliver(msg, "digest", "digest")
        if res["status"] in ("sent", "uncertain"):
            # uncertain: possibly delivered, so the items are dropped rather than auto-retried (see README)
            self.log.delete_pending(r["id"] for r in rows)
            res["items"] = n
        res["pending"] = self.log.pending_count()
        return res

    # ---- detailed notifications: local draft first, send only with approval
    def _clean(self, text, limit, what):
        t = clean_text(text, 4 * limit)
        if t is None:
            raise InvalidNotification("%s must be non-empty text" % what)
        red = clean_text(redact_content(t, self.extra_secrets + self._known_secrets()), limit)
        return red, red != t

    def draft_detail(self, title, body, category="system", priority="default", ref=None):
        self._require()
        category = check_category(category)
        if category not in self.cfg.allowed_categories:
            raise InvalidNotification("category is not allowed")
        prio, ref = parse_priority(priority), check_ref(ref)
        t, c1 = self._clean(title, self.cfg.max_title_chars, "title")
        b, c2 = self._clean(body, self.cfg.max_body_chars, "body")
        payload = {"title": t, "body": b, "category": category, "priority": prio, "ref": ref}
        d = self.drafts.create("push_detail", payload)
        out = d.preview()
        out["redactions_applied"] = bool(c1 or c2)
        out["priority_name"] = priority_name(prio)
        out["requires"] = "approval from the user's approval UI; a notification tap cannot approve"
        return out

    def apply_draft(self, draft_id, approval):
        self._require()
        d = self.drafts.get(draft_id, "push_detail")
        if d.state.get("send") not in (None, "failed"):
            raise DraftStateError("draft was already sent or its outcome is unknown; make a new draft")
        if not isinstance(approval, str) or not approval:
            raise ApprovalRequired("an approval token from the user's approval UI is required")
        p, now = d.payload, self.clock()
        if in_quiet_hours(self.cfg, now) and not bypasses_quiet(self.cfg, p["priority"]):
            return {"status": "suppressed_quiet_hours", "note": "approval not consumed; apply after quiet hours"}
        if self._rate_blocked(now, p["priority"]):
            return {"status": "suppressed_rate_limit", "note": "approval not consumed"}
        if self.approver is None:
            raise FeatureDisabled("no approver configured")
        if self.approver(draft_id, approval, d.preview("send")) is not True:
            raise ApprovalRequired("approval was not granted")
        d.state["send"] = "sending"
        msg = OutMessage("T.A.R.A. - " + p["title"], p["body"], p["priority"], self.cfg.click_url(p["ref"]), "detailed")
        res = self._deliver(msg, p["category"], "detailed")
        d.state["send"] = {"sent": "done", "failed": "failed"}.get(res["status"], "unknown")
        res["draft_id"] = draft_id
        return res
