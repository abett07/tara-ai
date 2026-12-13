"""Draft management and the ONLY code that writes to Vanta: vanta_apply_draft.

Two draft kinds, nothing else exists (no delete, no user or offboarding action, no test deactivation, no edits):
  upload_document - one local evidence file -> a document's uploads
  add_comment     - one comment on a document or a test
Order of checks for every apply (nothing is sent before all pass): enabled -> writes_enabled -> OAuth scope -> for
uploads, the file is re-read and must match the draft (path, size, SHA-256) -> approver returns the literal True for THIS
draft id, content hash and action (token consumed) -> file re-read and re-hashed again -> one request. Uncertain outcomes
are never retried."""
from .base import ToolsBase
from .common import bad_chars, check_enum, check_id
from .errors import DraftStateError
from .scopes import ENDPOINTS
from .uploads import read_upload

COMMENT_TARGETS = {"document": ("comment_on_document", "document_comment", "/documents/%s/comments"),
                   "test": ("comment_on_test", "test_comment", "/tests/%s/comments")}
NOTE = "Vanta accepted the request. This call does not confirm how or whether people or auditors are notified."


class DraftTools(ToolsBase):
    def vanta_info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "granted_scopes": sorted(c.granted_scopes),
                "upload_dirs_configured": len(c.upload_dirs), "max_upload_bytes": c.max_upload_bytes,
                "people_email_included": c.include_people_email, "approver_configured": callable(c.approver),
                "open_drafts": len(self.core.drafts.list()),
                "endpoint_table": "ASSUMED, unverified against Vanta docs"}

    def vanta_list_drafts(self):
        self.core.enabled()
        return {"drafts": self.core.drafts.list()}

    def vanta_show_draft(self, draft_id):
        self.core.enabled()
        d = self.core.drafts.get(draft_id)
        return dict(d.preview(), applied=d.state.get(d.action) == "done")

    def vanta_discard_draft(self, draft_id):
        self.core.enabled()
        return {"discarded": self.core.drafts.discard(draft_id)}

    # ---- local drafts (no network) ----
    def vanta_draft_upload_document(self, document_id, file_path):
        """Local draft: upload one evidence file. Reads the file (allow-listed dir only) to hash it; sends nothing."""
        self.core.enabled()
        check_id(document_id, "document_id")
        info, _data = read_upload(self.cfg, file_path)
        p = {"document_id": document_id, "file_name": info["file_name"], "size": info["size"], "sha256": info["sha256"],
             "content_type": info["content_type"], "real_path": info["real_path"]}
        return self._draft("document_upload", "upload_document", p, {
            "data_leaves_device": True,
            "warning": "Applying sends this file's CONTENT to Vanta (a cloud service). Check name, size and hash."})

    def vanta_draft_comment(self, target_type, target_id, text):
        """Local draft: add a comment to a document or a test. Sends nothing."""
        self.core.enabled()
        tt = check_enum(target_type, set(COMMENT_TARGETS), "target_type")
        if tt is None:
            raise ValueError("target_type is required")
        check_id(target_id, "target_id")
        if not isinstance(text, str) or not text.strip():
            raise ValueError("text must be a non-empty string")
        if len(text) > self.cfg.max_comment_chars:
            raise ValueError("text exceeds %d characters" % self.cfg.max_comment_chars)
        if bad_chars(text):
            raise ValueError("text contains control or invisible characters")
        p = {"target_type": tt, "target_id": target_id, "text": text.replace("\r\n", "\n").replace("\r", "\n")}
        return self._draft("comment", COMMENT_TARGETS[tt][0], p, {
            "data_leaves_device": True,
            "warning": "Comments are stored in Vanta and may be visible to teammates and auditors."})

    # ---- the only writes ----
    def vanta_apply_draft(self, draft_id, approval=None):
        self.core.enabled()
        d = self.core.drafts.get(draft_id)
        p, action, kind = d.payload, d.action, d.kind
        http = self.http
        if kind == "document_upload":
            ep = "document_upload"
        elif kind == "comment":
            ep = COMMENT_TARGETS[p["target_type"]][1]
        else:
            raise DraftStateError("unknown draft kind")
        self.core.writes(ep)                    # enabled + writes + scope, before approval is consumed
        assert ENDPOINTS[ep].side_effect and ENDPOINTS[ep].method == "POST"
        if kind == "document_upload":
            self._same_file(p)                  # cheap refusal before the approval token is consumed

            def call():
                data = self._same_file(p)
                r = http.post_multipart("/documents/%s/uploads" % p["document_id"], p["file_name"], data, p["content_type"])
                return {"applied": True, "action": action, "document_id": p["document_id"], "upload_id": str(r.get("id"))[:128],
                        "file_name": p["file_name"], "size": p["size"], "note": NOTE}
        else:
            def call():
                r = http.post(COMMENT_TARGETS[p["target_type"]][2] % p["target_id"], {"text": p["text"]})
                return {"applied": True, "action": action, "target_type": p["target_type"], "target_id": p["target_id"],
                        "comment_id": str(r.get("id"))[:128], "note": NOTE}
        return self.core.perform(d, action, approval, call)

    def _same_file(self, p):
        """Re-read the evidence file and require the exact content and path that were drafted. Returns the bytes."""
        info, data = read_upload(self.cfg, p["real_path"])
        if info["sha256"] != p["sha256"] or info["size"] != p["size"] or info["real_path"] != p["real_path"]:
            raise DraftStateError("the file changed since the draft was created; draft again")
        return data
