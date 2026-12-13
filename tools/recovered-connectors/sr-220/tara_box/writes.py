"""Write drafts and the approval-gated apply. A draft is local text; Box is only changed by apply(), and only when
config.writes_enabled is True AND the approver returns the literal True. Existing items are updated with If-Match;
uploads/copies/moves/creates never overwrite (a name clash is a 409, never auto-renamed). Uncertain outcomes are
never auto-retried. Shared links are collaborators-only (company only if configured); 'open' does not exist here.
Trash moves to Box's trash (recoverable); permanent delete and recursive folder delete are not implemented."""
import hashlib
import os
import re
import stat
import threading

from .config import BoxConfig
from .drafts import DraftStore
from .errors import (ApprovalDenied, BoxError, DraftStateError, NotEnabled, OutOfScope, PreconditionFailed,
                     TooLarge, UncertainWrite, WritesDisabled)
from .sanitize import clean_text, wrap
from .tools import BoxTools, _norm
from .validate import check_id, check_iso8601, check_name, check_type

_SECRET_NAMES = re.compile(r"(?i)(^\.env|\.pem$|\.key$|\.p12$|\.pfx$|^id_(rsa|dsa|ecdsa|ed25519)|^\.netrc$|"
                           r"^\.npmrc$|credential|secret|token|password|\.kdbx$|^\.git-credentials$)")
LINK_ACCESS = ("collaborators", "company")   # "open" is deliberately not accepted anywhere


class BoxWriter:
    def __init__(self, tools, config, approver, store=None):
        if not isinstance(tools, BoxTools) or not isinstance(config, BoxConfig):
            raise TypeError("tools must be BoxTools and config a BoxConfig")
        if not callable(approver):
            raise TypeError("approver must be callable(draft_id, approval, preview)")
        self.tools, self.config, self.http, self.approver = tools, config, tools.http, approver
        self.store = store or DraftStore(ttl=config.draft_ttl)
        self._lock = threading.RLock()

    # ---- helpers -----------------------------------------------------------------------------------------------
    def _need_drafting(self):
        if self.config.enabled is not True:
            raise NotEnabled("Box connector is disabled")

    def _local_file(self, local_name):
        d = self.config.upload_dir
        if not d:
            raise NotEnabled("upload_dir is not configured")
        if (not isinstance(local_name, str) or not local_name or os.path.isabs(local_name)
                or ".." in local_name.replace("\\", "/").split("/") or "\x00" in local_name):
            raise ValueError("local_name must be a relative path inside upload_dir")
        path = os.path.join(d, local_name)
        try:
            st = os.lstat(path)
        except OSError:
            raise ValueError("local file not found") from None
        if (not stat.S_ISREG(st.st_mode) or not os.path.realpath(path).startswith(d + os.sep)
                or os.path.realpath(path) != os.path.normpath(path)):
            raise OutOfScope("local file must be a regular, non-symlink file inside upload_dir")
        if _SECRET_NAMES.search(os.path.basename(path)):
            raise OutOfScope("file name looks like a secret/credential; refusing to upload it")
        if st.st_size > self.config.max_upload_bytes:
            raise TooLarge("local file is %d bytes; the upload cap is %d" % (st.st_size, self.config.max_upload_bytes))
        return path, st.st_size

    @staticmethod
    def _sha1(path):
        h = hashlib.sha1()
        with open(path, "rb") as fh:
            for chunk in iter(lambda: fh.read(65536), b""):
                h.update(chunk)
        return h.hexdigest()

    def _target(self, item_type, item_id):
        check_type(item_type)
        raw = self.tools._item(item_type, check_id(item_id))
        return raw, _norm(raw)

    def _dest(self, folder_id):
        """Destination folder must be inside the allow-list too."""
        check_id(folder_id, "folder_id")
        raw = self.tools._item("folder", folder_id) if folder_id != "0" or "0" not in self.config.allowed_folder_ids else {"id": "0", "name": "All Files"}
        return {"id": folder_id, "name": clean_text(raw.get("name"), 255)}

    def _make(self, kind, payload):
        d = self.store.create(kind, payload)
        return wrap(**d.preview("apply"), next="show to the user; apply only after approval")

    # ---- drafts (local only) ------------------------------------------------------------------------------------
    def draft_upload(self, local_name, parent_id, name=None):
        self._need_drafting()
        path, size = self._local_file(local_name)
        nm = check_name(name or os.path.basename(path), "name")
        return self._make("upload", {"action": "upload", "local_name": local_name, "name": nm, "size": size,
                                     "sha1": self._sha1(path), "parent": self._dest(parent_id),
                                     "note": "creates a NEW file; fails with 409 if the name exists (never overwrites)"})

    def draft_new_version(self, file_id, local_name):
        self._need_drafting()
        path, size = self._local_file(local_name)
        raw, meta = self._target("file", file_id)
        return self._make("new_version", {"action": "new_version", "file": meta, "etag": raw.get("etag"),
                                          "local_name": local_name, "size": size, "sha1": self._sha1(path),
                                          "note": "uploads a new version only if the etag still matches (If-Match)"})

    def draft_move(self, item_id, item_type, new_parent_id):
        self._need_drafting()
        raw, meta = self._target(item_type, item_id)
        return self._make("move", {"action": "move", "item": meta, "etag": raw.get("etag"),
                                   "new_parent": self._dest(new_parent_id)})

    def draft_copy(self, item_id, item_type, new_parent_id, new_name=None):
        self._need_drafting()
        raw, meta = self._target(item_type, item_id)
        return self._make("copy", {"action": "copy", "item": meta, "etag": raw.get("etag"),
                                   "new_parent": self._dest(new_parent_id),
                                   "new_name": check_name(new_name, "new_name") if new_name else None})

    def draft_rename(self, item_id, item_type, new_name):
        self._need_drafting()
        raw, meta = self._target(item_type, item_id)
        return self._make("rename", {"action": "rename", "item": meta, "etag": raw.get("etag"),
                                     "new_name": check_name(new_name, "new_name")})

    def draft_create_folder(self, name, parent_id):
        self._need_drafting()
        return self._make("create_folder", {"action": "create_folder", "name": check_name(name),
                                            "parent": self._dest(parent_id)})

    def draft_shared_link(self, item_id, item_type, access="collaborators", expires_at=None, can_download=None,
                          remove=False):
        self._need_drafting()
        if remove is not True and remove is not False:
            raise ValueError("remove must be a boolean")
        if not remove:
            if access == "open":
                raise ValueError("open (public) shared links are not supported by this connector")
            if access not in LINK_ACCESS:
                raise ValueError("access must be one of: %s" % ", ".join(LINK_ACCESS))
            if access == "company" and not self.config.allow_company_links:
                raise ValueError("company-wide links are disabled (BoxConfig allow_company_links)")
            if can_download is not None and can_download is not True and can_download is not False:
                raise ValueError("can_download must be a boolean")
        raw, meta = self._target(item_type, item_id)
        return self._make("shared_link", {"action": "shared_link", "item": meta, "etag": raw.get("etag"),
                                          "remove": remove, "access": None if remove else access,
                                          "expires_at": check_iso8601(expires_at) if expires_at else None,
                                          "can_download": can_download})

    def draft_trash(self, item_id, item_type):
        self._need_drafting()
        raw, meta = self._target(item_type, item_id)
        return self._make("trash", {"action": "trash", "item": meta, "etag": raw.get("etag"),
                                    "note": "moves to Box's trash (recoverable); never permanent; folders must be empty"})

    def show_draft(self, draft_id):
        d = self.store.get(draft_id)
        return wrap(**d.preview("apply"))

    def discard_draft(self, draft_id):
        return wrap(discarded=self.store.discard(draft_id))

    # ---- apply --------------------------------------------------------------------------------------------------
    def apply(self, draft_id, approval):
        if self.config.enabled is not True:
            raise NotEnabled("Box connector is disabled")
        if self.config.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (BoxConfig writes_enabled=False)")
        d = self.store.get(draft_id)
        with self._lock:
            st = d.state.get("apply")
            if st == "done":
                raise DraftStateError("this draft was already applied")
            if st == "sending":
                raise DraftStateError("this draft is being applied")
            if st == "unknown":
                raise DraftStateError("a previous attempt has an UNKNOWN outcome; check Box with box_search / "
                                      "box_file_info, then create a new draft. It is never retried automatically")
            if self.approver(draft_id, approval, d.preview("apply")) is not True:
                raise ApprovalDenied("approval missing, expired, used, or not for this exact draft")
            d.state["apply"] = "sending"
        try:
            result = self._execute(d)
        except UncertainWrite:
            d.state["apply"] = "unknown"
            raise
        except BaseException:
            d.state["apply"] = "failed"   # definite failure: a NEW approval is required to try again
            raise
        d.state["apply"] = "done"
        return wrap(draft_id=d.id, applied=True, **result)

    def _recheck(self, p):
        """Re-read the target right before writing: still in scope, etag unchanged since the draft was made."""
        item = p.get("file") or p.get("item")
        if not item:
            return None
        raw = self.tools._item(item["type"], item["id"])
        if raw.get("etag") != p["etag"]:
            raise PreconditionFailed("the item changed in Box since this draft was made; create a new draft")
        return raw

    def _check_local(self, p):
        path, size = self._local_file(p["local_name"])
        if size != p["size"] or self._sha1(path) != p["sha1"]:
            raise PreconditionFailed("the local file changed since this draft was made; create a new draft")
        return path

    def _execute(self, d):
        p, a = d.payload, d.payload["action"]
        h = self.http
        if a in ("upload", "new_version"):
            path = self._check_local(p)
            if a == "new_version":
                self._recheck(p)
            if a == "upload":
                self._dest(p["parent"]["id"])
            with open(path, "rb") as fh:
                data = fh.read(self.config.max_upload_bytes + 1)
            if len(data) > self.config.max_upload_bytes or hashlib.sha1(data).hexdigest() != p["sha1"]:
                raise PreconditionFailed("the local file changed since this draft was made; create a new draft")
            if a == "upload":
                res = h.upload("/api/2.0/files/content", {"name": p["name"], "parent": {"id": p["parent"]["id"]}},
                               data, p["sha1"])
            else:
                res = h.upload("/api/2.0/files/%s/content" % p["file"]["id"], {"name": p["file"]["name"]},
                               data, p["sha1"], etag=p["etag"])
            return {"result": self._entry(res)}
        if a in ("move", "rename", "shared_link", "trash"):
            self._recheck(p)
        if a == "move":
            self._dest(p["new_parent"]["id"])
        it = p.get("item") or {}
        kind = it.get("type")
        base = "/2.0/%ss/%s" % (kind, it.get("id"))
        fields = {"fields": "id,type,name,etag,parent"}
        if a == "move":
            return {"result": self._entry(h.write_json("PUT", base, {"parent": {"id": p["new_parent"]["id"]}}, fields, p["etag"]))}
        if a == "rename":
            return {"result": self._entry(h.write_json("PUT", base, {"name": p["new_name"]}, fields, p["etag"]))}
        if a == "copy":
            self._recheck(p)
            self._dest(p["new_parent"]["id"])
            body = {"parent": {"id": p["new_parent"]["id"]}}
            if p.get("new_name"):
                body["name"] = p["new_name"]
            return {"result": self._entry(h.write_json("POST", base + "/copy", body, fields))}
        if a == "create_folder":
            self._dest(p["parent"]["id"])
            return {"result": self._entry(h.write_json("POST", "/2.0/folders", {"name": p["name"], "parent": {"id": p["parent"]["id"]}}, fields))}
        if a == "trash":
            h.write_json("DELETE", base, None, None, p["etag"])
            return {"result": {"trashed": True, "id": it["id"], "type": kind, "recoverable": True}}
        if a == "shared_link":
            if p["remove"]:
                body = {"shared_link": None}
            else:
                sl = {"access": p["access"]}
                if p.get("expires_at"):
                    sl["unshared_at"] = p["expires_at"]
                if p.get("can_download") is not None:
                    sl["permissions"] = {"can_download": p["can_download"]}
                body = {"shared_link": sl}
            res = h.write_json("PUT", base, body, {"fields": "id,type,name,etag,shared_link"}, p["etag"])
            return {"result": self._link_result(res, p)}
        raise BoxError("unknown draft action")

    @staticmethod
    def _entry(res):
        if isinstance(res, dict) and isinstance(res.get("entries"), list) and res["entries"]:
            res = res["entries"][0]
        return _norm(res) if isinstance(res, dict) and res.get("id") else {}

    @staticmethod
    def _link_result(res, p):
        sl = res.get("shared_link") if isinstance(res, dict) else None
        out = {"id": str(res.get("id")), "type": res.get("type"), "etag": res.get("etag")}
        if p["remove"]:
            out["link_removed"] = sl is None
            return out
        out.update(access=(sl or {}).get("access"), effective_access=(sl or {}).get("effective_access"),
                   url=(sl or {}).get("url"), url_is_secret="anyone who has this URL can use it as the access level allows")
        if "open" in (out["access"], out["effective_access"]):
            out["exposure_warning"] = "Box reports an OPEN link; draft a link removal now"
        return out
