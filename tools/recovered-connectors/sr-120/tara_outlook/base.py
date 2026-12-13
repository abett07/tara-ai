"""Base class for the tool groups: config/http shortcuts and the one place a LOCAL draft is created."""


class ToolsBase:
    def __init__(self, core):
        self.core = core
        self.cfg, self.http = core.cfg, core.http

    def _draft(self, kind, action, payload, notifies=False):
        """Store a local draft and describe it. Sends and changes nothing: no network call is made here."""
        self.core.enabled()
        d = self.core.drafts.create(kind, payload, action)
        return {"draft_id": d.id, "kind": kind, "action": action, "notifies_other_people": bool(notifies),
                "payload": d.payload, "payload_sha256": d.sha256, "applied": False,
                "notice": "LOCAL draft only. Nothing was sent or changed in Outlook. Show the exact payload to the user; "
                          "applying needs their explicit approval for this draft id and action."}
