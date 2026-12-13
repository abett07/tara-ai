"""Base class for the tool groups: config/http shortcuts and the one place a LOCAL draft is created."""


class ToolsBase:
    def __init__(self, core):
        self.core = core
        self.cfg, self.http = core.cfg, core.http

    def _draft(self, kind, action, payload, extra=None):
        """Store a local draft and describe it. Changes nothing in Vanta: no network call is made here."""
        self.core.enabled()
        d = self.core.drafts.create(kind, payload, action)
        out = {"draft_id": d.id, "kind": kind, "action": action, "payload": d.payload, "payload_sha256": d.sha256,
               "applied": False,
               "notice": "LOCAL draft only. Nothing was uploaded or changed in Vanta. Show the exact payload to the user; "
                         "applying needs their explicit approval for this draft id and action."}
        out.update(extra or {})
        return out
