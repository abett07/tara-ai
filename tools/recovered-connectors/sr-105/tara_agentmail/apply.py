"""Draft management and the ONLY code that sends mail: agentmail_apply_draft.

Order of checks (nothing is sent before all pass): enabled -> writes_enabled -> draft intact -> recipient allow-list
(re-checked: it may have changed since drafting) -> send quotas -> approver returns the literal True for THIS draft id,
content hash and action (token consumed) -> the send is logged (so unknown outcomes count against quotas) -> ONE SMTP
transaction. No retries, ever: a certain refusal marks the draft failed (new approval needed), an uncertain one "unknown"."""
from .base import ToolsBase
from .errors import DraftStateError
from .outgoing import all_recipients, build_message
from .core import rcpt_hash

NOTE = "The SMTP server accepted the message for delivery. Delivery to the recipient's inbox is not confirmed."
ACTIONS = {"mail_send": "send_mail", "mail_reply": "send_reply"}


class DraftTools(ToolsBase):
    def agentmail_info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled,
                "address_domain": c.address.rsplit("@", 1)[-1] if c.address else None,
                "imap": {"host_configured": bool(c.imap_host), "port": c.imap_port, "tls": "implicit", "mode": "read-only"},
                "smtp": {"host_configured": bool(c.smtp_host), "port": c.smtp_port, "security": c.smtp_security},
                "folder": c.folder, "recipient_allow_list": len(c.allowed_recipients),
                "trusted_senders": len(c.trusted_senders), "downloads_configured": bool(c.download_dir),
                "quotas": {"per_hour": c.send_per_hour, "per_day": c.send_per_day, "per_recipient_per_day": c.send_per_recipient_per_day},
                "min_poll_interval_s": c.min_poll_interval, "retention_days": c.retention_days,
                "approver_configured": callable(c.approver), "credentials_configured": callable(c.credential_provider),
                "open_drafts": len(self.core.drafts.list()), "consumers": [getattr(x, "name", "?") for x in self.core.consumers],
                "auto_replies": "never", "out_of_office": "never"}

    def agentmail_list_drafts(self):
        self.core.enabled()
        return {"drafts": self.core.drafts.list()}

    def agentmail_show_draft(self, draft_id):
        self.core.enabled()
        d = self.core.drafts.get(draft_id)
        return dict(d.preview(), applied=d.state.get(d.action) == "done", will_send_to=all_recipients(d.payload))

    def agentmail_discard_draft(self, draft_id):
        self.core.enabled()
        return {"discarded": self.core.drafts.discard(draft_id)}

    # ---- the only send ----
    def agentmail_apply_draft(self, draft_id, approval=None):
        core = self.core
        core.enabled()
        d = core.drafts.get(draft_id)
        p, action, kind = d.payload, d.action, d.kind
        if ACTIONS.get(kind) != action:
            raise DraftStateError("unknown draft kind")
        core.writes()
        who = all_recipients(p)
        core.check_recipients(who)          # allow-list may have changed since the draft was made
        core.check_send_limits(who)

        def call():
            now = core.clock()
            msg = build_message(p, now)
            core.store.record_send(d.id, [rcpt_hash(a) for a in who], now)   # logged BEFORE sending: unknown still counts
            res = core.smtp.send(msg, p["from"], who)
            out = {"applied": True, "action": action, "recipients": len(who), "note": NOTE}
            if res.get("refused"):
                out["partially_refused"] = res["refused"]
            return out
        return core.perform(d, action, approval, call)
