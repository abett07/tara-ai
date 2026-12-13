"""Draft management and the ONLY code that writes to Outlook: outlook_apply_draft.

Order of checks for every apply (nothing is sent before all pass): enabled -> writes_enabled -> (sending_enabled when
other people are notified) -> granted scope -> recipient allow-list re-check (it may have changed since drafting) ->
for event updates, the event is re-read and must still match the draft -> approver returns the literal True for THIS
draft id, content hash and action (token consumed) -> one request. Uncertain outcomes are never retried."""
from .base import ToolsBase
from .common import check_recipients_allowed, to_recipients
from .errors import DraftStateError
from .scopes import ENDPOINTS

NOTIFY_NOTE = "Graph accepted the request. Delivery or notification is not confirmed by this call."


def _msg_body(p):
    m = {"subject": p["subject"], "body": {"contentType": "text", "content": p["body"]},
         "toRecipients": to_recipients(p["to"])}
    if p.get("cc"):
        m["ccRecipients"] = to_recipients(p["cc"])
    if p.get("bcc"):
        m["bccRecipients"] = to_recipients(p["bcc"])
    return m


def _event_fields(p):
    b = {}
    if p.get("subject") is not None:
        b["subject"] = p["subject"]
    for k in ("start", "end"):
        if p.get(k):
            b[k] = p[k]
    if p.get("body"):
        b["body"] = {"contentType": "text", "content": p["body"]}
    if p.get("location"):
        b["location"] = {"displayName": p["location"]}
    return b


class DraftTools(ToolsBase):
    def outlook_info(self):
        from .tz import tzdata_available
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "sending_enabled": c.sending_enabled,
                "default_timezone": c.default_timezone, "tz_database": tzdata_available(c.default_timezone),
                "granted_scopes": sorted(c.granted_scopes), "recipient_allow_list": (
                    None if c.allowed_recipients is None else len(c.allowed_recipients)),
                "downloads_configured": bool(c.download_dir), "max_attachment_bytes": c.max_attachment_bytes,
                "approver_configured": callable(c.approver), "open_drafts": len(self.core.drafts.list())}

    def outlook_list_drafts(self):
        self.core.enabled()
        return {"drafts": self.core.drafts.list()}

    def outlook_show_draft(self, draft_id):
        self.core.enabled()
        d = self.core.drafts.get(draft_id)
        return dict(d.preview(), applied=d.state.get(d.action) == "done")

    def outlook_discard_draft(self, draft_id):
        self.core.enabled()
        return {"discarded": self.core.drafts.discard(draft_id)}

    # ---- the only writes ----
    def outlook_apply_draft(self, draft_id, approval=None):
        self.core.enabled()
        d = self.core.drafts.get(draft_id)
        p, action, kind = d.payload, d.action, d.kind
        notify = action.endswith("_notify") or kind in ("mail_send", "mail_reply", "mail_forward")
        http = self.http
        if kind == "mail_draft":
            ep = "message_create"
        elif kind == "mail_send":
            ep = "send_mail"
        elif kind == "mail_reply":
            ep = "message_reply"
        elif kind == "mail_forward":
            ep = "message_forward"
        elif kind == "event_create":
            ep = "event_create"
        elif kind == "event_update":
            ep = "event_update"
        elif kind == "event_rsvp":
            ep = {"accept": "event_accept", "tentative": "event_tentative", "decline": "event_decline"}[p["response"]]
        else:
            raise DraftStateError("unknown draft kind")
        self.core.writes(ep, notify=notify)             # enabled + writes + sending + scope, before approval is consumed
        assert ENDPOINTS[ep].side_effect
        if notify:                                       # the allow-list may have changed since the draft was made
            who = {"mail_send": lambda: p["to"] + p["cc"] + p["bcc"], "mail_reply": lambda: p["to"] + p["cc"],
                   "mail_forward": lambda: p["to"] + p["cc"], "event_create": lambda: p["attendees"],
                   "event_update": lambda: p["attendees_at_draft"],
                   "event_rsvp": lambda: [p["organizer"]]}[kind]()
            check_recipients_allowed(self.cfg, who)
        if kind == "event_update":
            self._recheck_event(p)

        if kind == "mail_draft":
            def call():
                r = http.post("/me/messages", _msg_body(p))
                return {"applied": True, "action": action, "outlook_draft_id": str(r.get("id"))[:512],
                        "is_draft": r.get("isDraft"), "note": "Saved in the Drafts folder. Nothing was sent."}
        elif kind == "mail_send":
            def call():
                http.post("/me/sendMail", {"message": _msg_body(p), "saveToSentItems": True})
                return {"applied": True, "action": action, "note": NOTIFY_NOTE}
        elif kind == "mail_reply":
            def call():
                msg = {"toRecipients": to_recipients(p["to"])}
                if p["cc"]:
                    msg["ccRecipients"] = to_recipients(p["cc"])
                http.post("/me/messages/%s/reply" % p["message_id"], {"message": msg, "comment": p["comment"]})
                return {"applied": True, "action": action, "note": NOTIFY_NOTE}
        elif kind == "mail_forward":
            def call():
                body = {"toRecipients": to_recipients(p["to"]), "comment": p["comment"]}
                if p["cc"]:
                    body["message"] = {"ccRecipients": to_recipients(p["cc"])}
                http.post("/me/messages/%s/forward" % p["message_id"], body)
                return {"applied": True, "action": action, "note": NOTIFY_NOTE}
        elif kind == "event_create":
            def call():
                b = _event_fields(p)
                if p["attendees"]:
                    b["attendees"] = [{"emailAddress": {"address": a}, "type": "required"} for a in p["attendees"]]
                r = http.post("/me/events", b)
                return {"applied": True, "action": action, "event_id": str(r.get("id"))[:512],
                        "invitations_sent": bool(p["attendees"])}
        elif kind == "event_update":
            def call():
                http.patch("/me/events/" + p["event_id"], _event_fields(p["changes"]))
                return {"applied": True, "action": action, "attendees_notified": bool(p["attendees_at_draft"])}
        else:
            def call():
                http.post("/me/events/%s/%s" % (p["event_id"], {"accept": "accept", "tentative": "tentativelyAccept",
                                                                   "decline": "decline"}[p["response"]]),
                          {"comment": p["comment"] or "", "sendResponse": p["send_response"]})
                return {"applied": True, "action": action, "organizer_notified": p["send_response"]}
        return self.core.perform(d, action, approval, call)

    def _recheck_event(self, p):
        e = self.http.get("/me/events/" + p["event_id"], {"$select": "id,attendees,isOrganizer,isCancelled,type"})
        now = sorted({(a.get("emailAddress") or {}).get("address", "").lower() for a in (e.get("attendees") or [])
                      if isinstance(a, dict)} - {""})
        if now != p["attendees_at_draft"] or e.get("isOrganizer") is not True or e.get("isCancelled") is True:
            raise DraftStateError("the event changed since the draft was made (attendees, ownership or cancelled); draft again")
