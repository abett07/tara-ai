"""Canva tools: read-first (designs, folders, brand templates, jobs, exports) + draft-first, approval-gated writes."""
import base64
import json
import os
import time

from .config import CanvaConfig
from .content import (brand_template_summary, build_autofill_data, check_id, check_title, clean, dataset_summary,
                      design_summary, design_type, folder_summary, item_summary, job_summary, wrap)
from .drafts import DraftStore
from .errors import (ApprovalRequired, CanvaError, DraftStateError, ExportError, FeatureDisabled, JobTimeout,
                     ServerError, TargetNotAllowed, WritesDisabled)
from .http import CanvaHTTP
from .jobs import check_magic, poll_job, read_upload, safe_export_dir, write_export_file

_JOB_PATHS = {"export": "/v1/exports/", "autofill": "/v1/autofills/", "asset_upload": "/v1/asset-uploads/"}
_ITEM_TYPES = ("folder", "design", "image")
_OWNERSHIP = ("any", "owned", "shared")
_SORT = ("relevance", "modified_descending", "modified_ascending", "title_descending", "title_ascending")


def _limit(n, default=25):
    try:
        n = int(n)
    except (TypeError, ValueError):
        n = default
    return max(1, min(n, 100))


def _cont(v):
    if v is None or v == "":
        return None
    if not isinstance(v, str) or len(v) > 500:
        raise ValueError("invalid continuation token")
    return v


class CanvaTools:
    def __init__(self, config=None, http=None, drafts=None, clock=time.time, sleep=time.sleep, mono=time.monotonic):
        self.cfg = config or CanvaConfig()
        self.http = http or CanvaHTTP(self.cfg)
        self.drafts = drafts or DraftStore(clock=clock, ttl=self.cfg.draft_ttl_seconds)
        self._sleep, self._mono = sleep, mono
        self._exports = 0

    # ---- guards ----
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("Canva integration is disabled (opt-in: enabled=True)")

    def _wfolder(self, folder_id):
        """A folder id that writes may target; 'root' only if explicitly allow-listed."""
        self._enabled()
        check_id(folder_id, "folder id")
        if folder_id not in self.cfg.write_allowed_folder_ids:
            raise TargetNotAllowed("folder is not on the write allow-list")
        return folder_id

    def _wtemplate(self, template_id):
        self._enabled()
        check_id(template_id, "brand template id")
        if template_id not in self.cfg.allowed_brand_template_ids:
            raise TargetNotAllowed("brand template is not on the allow-list")
        return template_id

    # ---- info ----
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "exports_available": bool(c.export_dir),
                "uploads_available": bool(c.upload_dir), "export_formats": sorted(c.allowed_export_formats),
                "write_folders": len(c.write_allowed_folder_ids), "brand_templates": len(c.allowed_brand_template_ids),
                "exports_used_this_session": self._exports,
                "plan_note": "Brand templates and autofill may need a paid Canva plan (ASSUMPTION; verify)."}

    # ---- reads ----
    def list_designs(self, query=None, ownership=None, sort_by=None, limit=25, continuation=None):
        self._enabled()
        params = {"limit": _limit(limit)}
        if query:
            params["query"] = clean(str(query), 255)
        if ownership is not None:
            if ownership not in _OWNERSHIP:
                raise ValueError("ownership must be one of: %s" % ", ".join(_OWNERSHIP))
            params["ownership"] = ownership
        if sort_by is not None:
            if sort_by not in _SORT:
                raise ValueError("sort_by must be one of: %s" % ", ".join(_SORT))
            params["sort_by"] = sort_by
        if _cont(continuation):
            params["continuation"] = continuation
        out = self.http.request("GET", "/v1/designs", params=params)
        return wrap("canva:designs", designs=[design_summary(d) for d in out.get("items") or []][:100],
                    continuation=clean(out.get("continuation"), 500) or None)

    def get_design(self, design_id):
        self._enabled()
        out = self.http.request("GET", "/v1/designs/" + check_id(design_id, "design id"))
        return wrap("canva:design", design=design_summary(out.get("design")))

    def get_folder(self, folder_id):
        self._enabled()
        out = self.http.request("GET", "/v1/folders/" + check_id(folder_id, "folder id"))
        return wrap("canva:folder", folder=folder_summary(out.get("folder")))

    def list_folder_items(self, folder_id="root", item_types=None, limit=25, continuation=None):
        self._enabled()
        params = {"limit": _limit(limit)}
        if item_types is not None:
            types = [item_types] if isinstance(item_types, str) else list(item_types)
            if not types or any(t not in _ITEM_TYPES for t in types):
                raise ValueError("item_types must be from: %s" % ", ".join(_ITEM_TYPES))
            params["item_types"] = ",".join(sorted(set(types)))
        if _cont(continuation):
            params["continuation"] = continuation
        out = self.http.request("GET", "/v1/folders/%s/items" % check_id(folder_id, "folder id"), params=params)
        return wrap("canva:folder_items", folder_id=folder_id, items=[item_summary(i) for i in out.get("items") or []][:100],
                    continuation=clean(out.get("continuation"), 500) or None)

    def list_folders(self, parent_id="root", limit=25, continuation=None):
        res = self.list_folder_items(parent_id, ["folder"], limit, continuation)
        res["source"] = "canva:folders"
        res["folders"] = [i for i in res.pop("items") if i.get("type") == "folder"]
        return res

    def list_brand_templates(self, query=None, limit=25, continuation=None):
        self._enabled()
        params = {"limit": _limit(limit)}
        if query:
            params["query"] = clean(str(query), 255)
        if _cont(continuation):
            params["continuation"] = continuation
        out = self.http.request("GET", "/v1/brand-templates", params=params)
        return wrap("canva:brand_templates", templates=[brand_template_summary(t) for t in out.get("items") or []][:100],
                    continuation=clean(out.get("continuation"), 500) or None)

    def get_brand_template_dataset(self, template_id):
        self._enabled()
        out = self.http.request("GET", "/v1/brand-templates/%s/dataset" % check_id(template_id, "brand template id"))
        return wrap("canva:dataset", brand_template_id=template_id, fields=dataset_summary(out.get("dataset")))

    def get_job(self, kind, job_id):
        self._enabled()
        if kind not in _JOB_PATHS:
            raise ValueError("kind must be one of: %s" % ", ".join(sorted(_JOB_PATHS)))
        out = self.http.request("GET", _JOB_PATHS[kind] + check_id(job_id, "job id"))
        return wrap("canva:job", kind=kind, job=job_summary(out.get("job")))

    def _poll(self, kind, job_id):
        def fetch(i):
            job = self.http.request("GET", _JOB_PATHS[kind] + i).get("job")
            return job if isinstance(job, dict) else {}
        c = self.cfg
        return poll_job(fetch, job_id, c.poll_timeout, c.poll_interval, c.poll_max_interval, self._sleep, self._mono)

    # ---- export (read-class: renders a copy to local disk, changes nothing in the Canva account) ----
    def export_design(self, design_id, fmt="pdf", pages=None):
        self._enabled()
        c = self.cfg
        check_id(design_id, "design id")
        if fmt not in c.allowed_export_formats:
            raise TargetNotAllowed("export format is not allowed")
        if not c.export_dir:
            raise FeatureDisabled("exports are disabled (set export_dir)")
        body = {"design_id": design_id, "format": {"type": fmt}}
        if pages is not None:
            if (not isinstance(pages, list) or not pages or len(pages) > c.max_export_files
                    or any(not isinstance(p, int) or isinstance(p, bool) or not 1 <= p <= 1000 for p in pages)):
                raise ValueError("pages must be a short list of page numbers")
            body["format"]["pages"] = sorted(set(pages))
        if self._exports >= c.max_exports_per_session:
            raise FeatureDisabled("export budget for this session is used up")
        out_dir = safe_export_dir(c.export_dir)
        self._exports += 1
        job = self.http.request("POST", "/v1/exports", body=body, kind="job").get("job")
        job_id = job.get("id") if isinstance(job, dict) else None
        try:
            check_id(job_id, "job id")
        except ValueError:
            raise ServerError("Canva returned no usable export job id") from None
        done = self._poll("export", job_id)
        urls = done.get("urls")
        if not isinstance(urls, list) or not urls or not all(isinstance(u, str) for u in urls):
            raise ExportError("export finished without download URLs")
        if len(urls) > c.max_export_files:
            raise ExportError("export has too many files (cap %d)" % c.max_export_files)
        written, total = [], 0
        try:
            for idx, url in enumerate(urls, 1):
                room = min(c.max_export_file_bytes, c.max_export_total_bytes - total)
                if room <= 0:
                    raise ExportError("export exceeds the total size cap")
                data = self.http.download(url, room)
                if not data or not check_magic(fmt, data):
                    raise ExportError("downloaded file is not a valid %s" % fmt)
                path, sha = write_export_file(out_dir, "canva-%s-%s-%d.%s" % (design_id, job_id, idx, fmt), data)
                written.append({"path": path, "bytes": len(data), "sha256": sha})
                total += len(data)
        except BaseException:
            for w in written:       # only files this call created
                try:
                    os.unlink(w["path"])
                except OSError:
                    pass
            raise
        return wrap("canva:export", job_id=job_id, format=fmt, files=written, total_bytes=total)

    # ---- local drafts (no network) ----
    def _draft(self, kind, payload):
        d = self.drafts.create(kind, payload)
        out = d.preview()
        out["note"] = "Local draft only. Nothing is changed in Canva until apply_draft is approved."
        return out

    def draft_create_design(self, preset=None, width=None, height=None, title=None, asset_id=None):
        self._enabled()
        body = {}
        if asset_id is not None:
            if preset is not None or width is not None or height is not None:
                raise ValueError("asset_id cannot be combined with preset or size")
            body["asset_id"] = check_id(asset_id, "asset id")
        else:
            body["design_type"] = design_type(preset, width, height)
        t = check_title(title)
        if t:
            body["title"] = t
        return self._draft("create_design", {"endpoint": "/v1/designs", "body": body})

    def draft_autofill(self, brand_template_id, data, title=None):
        self._wtemplate(brand_template_id)
        body = {"brand_template_id": brand_template_id, "data": build_autofill_data(data)}
        t = check_title(title)
        if t:
            body["title"] = t
        return self._draft("autofill", {"endpoint": "/v1/autofills", "body": body})

    def draft_upload_asset(self, path, name=None):
        self._enabled()
        fname, data, sha = read_upload(self.cfg.upload_dir, path, self.cfg.max_upload_bytes)
        label = name if name is not None else os.path.splitext(fname)[0]
        label = check_title(label, required=True)
        if len(label) > 50:
            raise ValueError("asset name must be at most 50 characters")
        return self._draft("upload_asset", {"endpoint": "/v1/asset-uploads",
                                            "upload": {"path": path, "name": label, "bytes": len(data), "sha256": sha}})

    def draft_create_folder(self, name, parent_id):
        self._wfolder(parent_id)
        n = check_title(name, required=True)
        if len(n) > 100:
            raise ValueError("folder name must be at most 100 characters")
        return self._draft("create_folder", {"endpoint": "/v1/folders", "body": {"name": n, "parent_folder_id": parent_id}})

    def draft_move_item(self, item_id, to_folder_id):
        self._wfolder(to_folder_id)
        check_id(item_id, "item id")
        return self._draft("move_item", {"endpoint": "/v1/folders/move",
                                         "body": {"item_id": item_id, "to_folder_id": to_folder_id}})

    def show_draft(self, draft_id):
        return self.drafts.get(draft_id).preview()

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- the only write path ----
    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        d = self.drafts.get(draft_id)
        p, action, req = d.payload, "apply_" + d.kind, {}
        body = p.get("body")
        # re-check allow-lists and local inputs BEFORE any approval is consumed
        if d.kind == "autofill":
            self._wtemplate(body["brand_template_id"])
        elif d.kind == "create_folder":
            self._wfolder(body["parent_folder_id"])
        elif d.kind == "move_item":
            self._wfolder(body["to_folder_id"])
        elif d.kind == "create_design":
            self._enabled()
        elif d.kind == "upload_asset":
            up = p["upload"]
            fname, data, sha = read_upload(self.cfg.upload_dir, up["path"], self.cfg.max_upload_bytes)
            if sha != up["sha256"]:
                raise DraftStateError("the local file changed since it was drafted; create a new draft")
            meta = json.dumps({"name_base64": base64.b64encode(up["name"].encode("utf-8")).decode("ascii")},
                              separators=(",", ":"))
            req = {"raw_body": data, "extra_headers": {"Asset-Upload-Metadata": meta}}
        else:
            raise DraftStateError("unknown draft kind")

        def call():
            res = self.http.request("POST", p["endpoint"], body=body, kind="write", **req)
            if d.kind in ("autofill", "upload_asset"):
                job = res.get("job") if isinstance(res.get("job"), dict) else {}
                job_id = job.get("id")
                try:
                    check_id(job_id, "job id")
                except ValueError:
                    e = ServerError("Canva returned no usable job id; the write may have happened")
                    e.uncertain = True
                    raise e from None
                d.detail[action] = "job " + job_id
                try:
                    done = self._poll("autofill" if d.kind == "autofill" else "asset_upload", job_id)
                except JobTimeout as e:
                    e.uncertain = True
                    raise
                return {"job": job_summary(done)}
            if d.kind == "create_design":
                return {"design": design_summary(res.get("design"))}
            if d.kind == "create_folder":
                return {"folder": folder_summary(res.get("folder"))}
            return {}
        res = self._perform(d, action, approval, call)
        out = {"ok": True, "action": action}
        out.update(res)
        return wrap("canva:applied", **out)

    def _approve(self, draft, action, approval):
        if not callable(self.cfg.approver):
            raise ApprovalRequired("no approver configured; writes are refused")
        try:
            ok = self.cfg.approver(draft.id, approval, draft.preview(action))
        except Exception:
            raise ApprovalRequired("approver failed; refusing") from None
        if ok is not True:      # only the literal True approves
            raise ApprovalRequired("approval not granted for this draft and action")

    def _perform(self, draft, action, approval, call):
        """State per (draft, action): sending -> done | failed (retry needs NEW approval) | unknown (never auto-retried)."""
        with self.drafts.lock:
            st = draft.state.get(action)
            if st in ("sending", "done"):
                raise DraftStateError("this action is %s for this draft" % ("in progress" if st == "sending" else "already done"))
            if st == "unknown":
                raise DraftStateError("outcome of a previous attempt is unknown%s; check Canva before drafting again"
                                      % (" (" + draft.detail[action] + ")" if action in draft.detail else ""))
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except CanvaError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result
