"""Tool methods exposed to T.A.R.A. Results about drafts are wrapped as untrusted (text may derive from mail/chat)."""
from .errors import ConfirmationRequired
from .models import PRIORITIES
from .sanitize import wrap


class PushTools:
    def __init__(self, cfg, notifier, log):
        self.cfg, self.n, self.log = cfg, notifier, log

    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "backend": c.backend,
                "server_host": c.server_host, "topic_configured": bool(c.topic),
                "quiet_hours": list(c.quiet_hours) if c.quiet_hours else None,
                "limits": {"per_hour": c.max_per_hour, "per_day": c.max_per_day, "dedup_window_s": c.dedup_window_s},
                "digest_enabled": c.digest_enabled, "categories": sorted(c.allowed_categories),
                "priorities": sorted(PRIORITIES, key=PRIORITIES.get), "approval_ui_link": bool(c.approval_ui_base),
                "pending": self.log.pending_count(),
                "privacy": "notification text is minimal by default; detailed text needs a local draft + approval; "
                           "nothing is sent to any cloud unless allow_cloud=True"}

    def notify(self, category, priority="default", dedup_key=None, ref=None):
        return self.n.notify(category, priority, dedup_key, ref)

    def flush_digest(self):
        return self.n.flush_digest()

    def draft_detail(self, title, body, category="system", priority="default", ref=None):
        return wrap("notification draft text", **self.n.draft_detail(title, body, category, priority, ref))

    def apply_draft(self, draft_id, approval):
        return self.n.apply_draft(draft_id, approval)

    def discard_draft(self, draft_id):
        return {"discarded": self.n.drafts.discard(draft_id)}

    def delivery_log(self, limit=50):
        return {"events": self.log.recent(limit), "note": "no notification text is ever stored in this log"}

    def forget_log(self, confirm=False):
        if confirm is not True:
            raise ConfirmationRequired("pass confirm=true to delete the delivery log and pending queue")
        self.log.forget_all()
        return {"deleted": True}
