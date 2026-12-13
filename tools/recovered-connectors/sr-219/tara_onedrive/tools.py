"""OneDrive/SharePoint tools: read-only listing/search/metadata/download/delta, plus LOCAL drafts and ONE approval-gated
apply. Every result that contains drive content is wrapped as untrusted data. Pre-authenticated download URLs and
tokens are never returned."""
import hashlib
import re
import time
from urllib.parse import parse_qsl, unquote, urlsplit

from . import localfs
from .config import DRIVE_RE
from .content import clean_text, looks_secret_name, valid_remote_name
from .core import wrap
from .errors import (DownloadRefused, DraftStateError, InvalidResponse, NotAllowed, ResyncRequired)
from .scopes import CONFLICT_PARAM, ENDPOINTS

ID_RE = DRIVE_RE
TOKEN_RE = re.compile(r"^[^\s&#?\x00-\x1f]{1,4096}$")
PAGE_MAX, LIMIT_MAX, PAGES_MAX = 200, 500, 5
DELTA_LIMIT_MAX, DELTA_PAGES_MAX = 5000, 20
LINK_TYPES = ("view", "edit")
LINK_SCOPES = ("organization", "anonymous")
DRAFT_KINDS = ("upload", "mkdir", "rename", "move", "share_link", "delete")
_APPLY_EP = {"upload": "upload", "mkdir": "mkdir", "rename": "update", "move": "update", "share_link": "create_link",
             "delete": "delete"}
SEARCH_RE = re.compile(r"^[^\x00-\x1f\x7f/\\%]{1,200}$")


def _id(v, what):
    if not isinstance(v, str) or not ID_RE.match(v) or v == "me" or set(v) <= {"."}:
        raise ValueError("invalid %s" % what)
    return v


def _drive(v):
    if not isinstance(v, str) or not ID_RE.match(v) or set(v) <= {"."}:
        raise ValueError("invalid drive_id")
    return v


def _int(v, lo, hi, default, what):
    if v is None:
        return default
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ValueError("%s must be an integer %d..%d" % (what, lo, hi))
    return v


def base_path(drive):
    return "/me/drive" if drive == "me" else "/drives/" + drive


def item_path(drive, item):
    return base_path(drive) + ("/root" if item in (None, "root") else "/items/" + item)


def _hashes(it):
    f = it.get("file") if isinstance(it.get("file"), dict) else {}
    h = f.get("hashes") if isinstance(f.get("hashes"), dict) else {}
    return {k: clean_text(h.get(k), 100) for k in ("sha1Hash", "sha256Hash", "quickXorHash") if h.get(k)}


def _who(it, key):
    w = it.get(key)
    u = w.get("user") if isinstance(w, dict) and isinstance(w.get("user"), dict) else {}
    return clean_text(u.get("displayName"), 100)      # display name only: no e-mail address, no id


def norm_item(it):
    """driveItem -> plain dict. Drops @microsoft.graph.downloadUrl (a bearer URL), webDavUrl and anything unknown."""
    par = it.get("parentReference") if isinstance(it.get("parentReference"), dict) else {}
    f = it.get("file") if isinstance(it.get("file"), dict) else {}
    fo = it.get("folder") if isinstance(it.get("folder"), dict) else {}
    size = it.get("size")
    return {"id": clean_text(it.get("id"), 256), "name": clean_text(it.get("name"), 255),
            "size": size if isinstance(size, int) and not isinstance(size, bool) else None,
            "is_folder": "folder" in it, "is_package": "package" in it, "is_root": "root" in it,
            "deleted": "deleted" in it, "child_count": fo.get("childCount") if isinstance(fo.get("childCount"), int) else None,
            "mime_type": clean_text(f.get("mimeType"), 100), "hashes": _hashes(it),
            "created": clean_text(it.get("createdDateTime"), 40), "modified": clean_text(it.get("lastModifiedDateTime"), 40),
            "etag": clean_text(it.get("eTag"), 120), "web_url": clean_text(it.get("webUrl"), 500),
            "parent_id": clean_text(par.get("id"), 256), "parent_drive_id": clean_text(par.get("driveId"), 256),
            "parent_path": clean_text(par.get("path"), 500), "shared": "shared" in it,
            "created_by": _who(it, "createdBy"), "modified_by": _who(it, "lastModifiedBy")}


def norm_drive(d):
    q = d.get("quota") if isinstance(d.get("quota"), dict) else {}
    own = d.get("owner") if isinstance(d.get("owner"), dict) else {}
    ou = own.get("user") or own.get("group") or {}
    return {"id": clean_text(d.get("id"), 256), "name": clean_text(d.get("name"), 255),
            "drive_type": clean_text(d.get("driveType"), 40), "web_url": clean_text(d.get("webUrl"), 500),
            "owner": clean_text(ou.get("displayName") if isinstance(ou, dict) else None, 100),
            "quota_total": q.get("total") if isinstance(q.get("total"), int) else None,
            "quota_used": q.get("used") if isinstance(q.get("used"), int) else None}


def _delta_token(link):
    """Extract ONLY the opaque token from a nextLink/deltaLink (query token/$skiptoken, or path delta(token='x')).
    We never follow the link itself: the URL is rebuilt from our own allow-listed endpoint."""
    if not isinstance(link, str) or len(link) > 8192:
        raise InvalidResponse("delta link invalid")
    u = urlsplit(link)
    if u.scheme != "https" or u.netloc != "graph.microsoft.com" or u.username or u.password:
        raise InvalidResponse("delta link points to an unexpected host")
    tok = None
    for k, v in parse_qsl(u.query, keep_blank_values=True):
        if k in ("token", "$skiptoken"):
            tok = v
    if tok is None:
        m = re.search(r"delta\(token='?([^')]+)'?\)", unquote(u.path))
        tok = m.group(1) if m else None
    if not tok or not TOKEN_RE.match(tok):
        raise InvalidResponse("delta link has no usable token")
    return tok


class OneDriveTools:
    def __init__(self, core):
        self.core = core
        self.cfg, self.http = core.cfg, core.http

    # ---- guards ----
    def _read_ok(self, drive):
        _drive(drive)
        if self.cfg.allowed_drive_ids is not None and drive not in self.cfg.allowed_drive_ids:
            raise NotAllowed("drive is not on the read allow-list")

    def _write_ok(self, drive):
        _drive(drive)
        if drive not in self.cfg.allowed_write_drive_ids:
            raise NotAllowed("drive is not on the write allow-list (allowed_write_drive_ids)")

    def _collect(self, path, params, limit, max_pages, page_token, norm):
        """Follow @odata.nextLink until limit items or max_pages. limit is SOFT: whole pages are returned."""
        http, expect = self.http, self.http.expected(path)
        if page_token is not None and not isinstance(page_token, str):
            raise ValueError("page_token must be a string")
        data = http.get_next(page_token, expect) if page_token else http.get(path, params)
        items, pages = [], 0
        while True:
            pages += 1
            vals = data.get("value", [])
            if not isinstance(vals, list):
                raise InvalidResponse("Graph returned an unexpected list")
            for v in vals:
                if isinstance(v, dict):
                    n = norm(v)
                    if n is not None:
                        items.append(n)
            nxt = data.get("@odata.nextLink")
            nxt = nxt if isinstance(nxt, str) and nxt else None
            if nxt is None or len(items) >= limit or pages >= max_pages:
                return items, nxt
            data = http.get_next(nxt, expect)

    def _page_args(self, limit, max_pages, default_limit=50):
        limit = _int(limit, 1, LIMIT_MAX, default_limit, "limit")
        return limit, _int(max_pages, 1, PAGES_MAX, 3, "max_pages"), {"$top": str(min(limit, PAGE_MAX))}

    def _get_item(self, drive, item):
        r = self.http.get(item_path(drive, item))
        if not isinstance(r, dict) or not r.get("id"):
            raise InvalidResponse("Graph returned an unexpected item")
        return r

    # ---- info (no network) ----
    def onedrive_status(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "granted_scopes": sorted(c.granted_scopes),
                "read_allow_list": None if c.allowed_drive_ids is None else sorted(c.allowed_drive_ids),
                "write_allow_list": sorted(c.allowed_write_drive_ids), "downloads_enabled": bool(c.download_dir),
                "uploads_enabled": bool(c.upload_dir), "max_download_bytes": c.max_download_bytes,
                "max_upload_bytes": c.max_upload_bytes, "anonymous_links_allowed": c.allow_anonymous_links}

    # ---- read tools ----
    def onedrive_list_drives(self, site_id=None, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        limit, max_pages, params = self._page_args(limit, max_pages)
        allow = self.cfg.allowed_drive_ids
        if site_id is not None:
            _id(site_id, "site_id")
        path = "/me/drives" if site_id is None else "/sites/%s/drives" % site_id

        def norm(d):
            return None if allow is not None and d.get("id") not in allow else norm_drive(d)
        items, nxt = self._collect(path, params, limit, max_pages, page_token, norm)
        return wrap("onedrive:drives", drives=items, count=len(items), has_more=bool(nxt), next_page_token=nxt)

    def onedrive_find_sites(self, query, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        if not isinstance(query, str) or not 1 <= len(query.strip()) <= 100 or re.search(r"[\x00-\x1f\x7f&#]", query):
            raise ValueError("query must be 1..100 printable characters (no & or #)")
        limit, max_pages, params = self._page_args(limit, max_pages, 20)
        params["search"] = query.strip()
        items, nxt = self._collect("/sites", params, limit, max_pages, page_token, lambda s: {
            "id": clean_text(s.get("id"), 256), "name": clean_text(s.get("displayName") or s.get("name"), 255),
            "web_url": clean_text(s.get("webUrl"), 500), "description": clean_text(s.get("description"), 300)})
        return wrap("onedrive:sites", sites=items, count=len(items), has_more=bool(nxt), next_page_token=nxt)

    def onedrive_site_drive(self, site_id):
        """The default document library of a SharePoint site."""
        self.core.enabled()
        _id(site_id, "site_id")
        d = norm_drive(self.http.get("/sites/%s/drive" % site_id))
        if self.cfg.allowed_drive_ids is not None and d["id"] not in self.cfg.allowed_drive_ids:
            raise NotAllowed("drive is not on the read allow-list")
        return wrap("onedrive:site_drive", site_id=site_id, drive=d)

    def onedrive_list_children(self, drive_id, folder_id="root", limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        self._read_ok(drive_id)
        folder_id = "root" if folder_id is None else folder_id
        if folder_id != "root":
            _id(folder_id, "folder_id")
        limit, max_pages, params = self._page_args(limit, max_pages)
        items, nxt = self._collect(item_path(drive_id, folder_id) + "/children", params, limit, max_pages, page_token, norm_item)
        return wrap("onedrive:children", drive_id=drive_id, folder_id=folder_id, items=items, count=len(items),
                    has_more=bool(nxt), next_page_token=nxt)

    def onedrive_get_item(self, drive_id, item_id):
        self.core.enabled()
        self._read_ok(drive_id)
        if item_id != "root":
            _id(item_id, "item_id")
        return wrap("onedrive:item", drive_id=drive_id, item=norm_item(self._get_item(drive_id, item_id)))

    def onedrive_search(self, drive_id, query, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        self._read_ok(drive_id)
        if not isinstance(query, str) or not SEARCH_RE.match(query.strip()):
            raise ValueError("query must be 1..200 printable characters without / \\ or %")
        q = query.strip().replace("'", "''")
        limit, max_pages, params = self._page_args(limit, max_pages)
        items, nxt = self._collect(base_path(drive_id) + "/root/search(q='%s')" % q, params, limit, max_pages, page_token, norm_item)
        return wrap("onedrive:search", drive_id=drive_id, items=items, count=len(items), has_more=bool(nxt),
                    next_page_token=nxt)

    # ---- download (the only read tool with a local side effect) ----
    def onedrive_download(self, drive_id, item_id):
        """Save one FILE into the configured download_dir (new file, mode 0600, never overwrites). The content is not
        read, parsed or opened here: it is untrusted and may be malicious. Returns metadata + the local path."""
        self.core.enabled()
        self._read_ok(drive_id)
        _id(item_id, "item_id")
        if not self.cfg.download_dir:
            raise DownloadRefused("downloads are not enabled (set download_dir)")
        localfs.checked_dir(self.cfg.download_dir, "download_dir")
        it = norm_item(self._get_item(drive_id, item_id))
        if it["is_folder"] or it["is_package"] or it["deleted"]:
            raise DownloadRefused("only plain files can be downloaded (not folders, packages or deleted items)")
        cap = self.cfg.max_download_bytes
        if it["size"] is None or it["size"] > cap:
            raise DownloadRefused("file size is unknown or exceeds the %d byte download cap" % cap)
        kind, val = self.http.get_download(item_path(drive_id, item_id) + "/content")
        data = val if kind == "inline" else self.http.fetch_download_url(val)
        if len(data) != it["size"]:
            raise InvalidResponse("downloaded size does not match the item size")
        sha1 = it["hashes"].get("sha1Hash")
        if sha1 and hashlib.sha1(data).hexdigest().upper() != sha1.upper():
            raise InvalidResponse("downloaded content does not match the item's sha1 hash")
        path, size, digest = localfs.write_new_file(self.cfg.download_dir, it["name"] or "download", data)
        return wrap("onedrive:download", drive_id=drive_id, item=it, saved_to=path, size=size, sha256=digest,
                    note="File content is untrusted. It was saved, not opened or interpreted.")

    # ---- delta tracking ----
    def onedrive_delta(self, drive_id="me", from_now=False, reset=False, limit=None, max_pages=None, commit=True):
        """Changes since the last committed delta token. First call (or reset=True) enumerates the whole drive; from_now=True
        only records a baseline token. The token is committed only after the LAST page was returned (commit=False stages it
        until onedrive_delta_commit). 410 Gone clears local state and raises ResyncRequired."""
        self.core.enabled()
        self._read_ok(drive_id)
        limit = _int(limit, 1, DELTA_LIMIT_MAX, 500, "limit")
        max_pages = _int(max_pages, 1, DELTA_PAGES_MAX, 5, "max_pages")
        store, key = self.cfg.delta_store, "delta:" + drive_id
        if reset:
            store.clear(key)
        rec = store.load(key)
        path = base_path(drive_id) + "/root/delta"
        params = {"$top": str(PAGE_MAX)}
        if rec.get("pending"):
            params["token"], mode = rec["pending"], "continue"
        elif rec.get("token"):
            params["token"], mode = rec["token"], "incremental"
        elif from_now:
            params["token"], mode = "latest", "baseline"
        else:
            mode = "initial"
        changes, pages, final, pending = [], 0, None, None
        try:
            data = self.http.get(path, params)
            while True:
                pages += 1
                vals = data.get("value", [])
                if not isinstance(vals, list):
                    raise InvalidResponse("Graph returned an unexpected list")
                changes.extend(norm_item(v) for v in vals if isinstance(v, dict))
                dl, nl = data.get("@odata.deltaLink"), data.get("@odata.nextLink")
                if dl:
                    final = _delta_token(dl)
                    break
                if not nl:
                    raise InvalidResponse("delta response has neither nextLink nor deltaLink")
                pending = _delta_token(nl)
                if pages >= max_pages or len(changes) >= limit:
                    break
                data = self.http.get(path, {"$top": str(PAGE_MAX), "token": pending})
        except ResyncRequired:
            store.clear(key)
            raise
        committed = False
        if final is not None:
            new = {"token": rec.get("token"), "pending": None, "staged": final}
            if commit:
                new = {"token": final, "pending": None, "staged": None}
                committed = True
            store.save(key, new)
        else:
            store.save(key, {"token": rec.get("token"), "pending": pending, "staged": None})
        return wrap("onedrive:delta", drive_id=drive_id, mode=mode, changes=changes, count=len(changes), pages=pages,
                    complete=final is not None, committed=committed,
                    note=None if final is not None else "More pages remain: call onedrive_delta again to continue.")

    def onedrive_delta_commit(self, drive_id="me"):
        self.core.enabled()
        self._read_ok(drive_id)
        store, key = self.cfg.delta_store, "delta:" + drive_id
        rec = store.load(key)
        if not rec.get("staged"):
            raise DraftStateError("no staged delta token to commit")
        store.save(key, {"token": rec["staged"], "pending": None, "staged": None})
        return {"committed": True, "drive_id": drive_id}

    # ---- local drafts (no writes to OneDrive) ----
    def _draft(self, kind, payload, summary, warnings=()):
        d = self.core.drafts.create(kind, dict(payload, kind=kind))
        return {"draft_id": d.id, "kind": kind, "summary": summary, "payload": d.payload, "payload_sha256": d.sha256,
                "warnings": list(warnings), "applied": False,
                "notice": "LOCAL draft only. Nothing was changed on OneDrive/SharePoint. Show it to the user; applying needs their explicit approval."}

    def _folder(self, drive, folder_id):
        it = norm_item(self._get_item(drive, folder_id))
        if not it["is_folder"]:
            raise ValueError("target is not a folder")
        return it

    def _target(self, drive, item_id):
        it = norm_item(self._get_item(drive, item_id))
        if it["is_root"] or it["deleted"]:
            raise NotAllowed("the drive root (or a deleted item) can not be changed")
        return it

    def onedrive_draft_upload(self, drive_id, parent_id, local_path, name=None):
        """New file only: an existing name is a conflict (never overwritten). local_path is relative to upload_dir."""
        self.core.enabled()
        self._write_ok(drive_id)
        if parent_id != "root":
            _id(parent_id, "parent_id")
        base, data, size, digest = localfs.read_upload_source(self.cfg.upload_dir, local_path, self.cfg.max_upload_bytes)
        del data
        name = base if name is None else name
        if not valid_remote_name(name):
            raise ValueError("name is not a valid OneDrive file name")
        parent = self._folder(drive_id, parent_id)
        return self._draft("upload", {"drive_id": drive_id, "parent_id": parent_id, "name": name, "local_path": local_path,
                                      "size": size, "sha256": digest, "conflict": "fail"},
                           "Upload %d bytes from upload_dir/%s as '%s' into folder '%s'" % (size, local_path, name, parent["name"]),
                           ["Never overwrites: an existing file with that name makes the apply fail (409)."])

    def onedrive_draft_create_folder(self, drive_id, parent_id, name):
        self.core.enabled()
        self._write_ok(drive_id)
        if parent_id != "root":
            _id(parent_id, "parent_id")
        if not valid_remote_name(name):
            raise ValueError("name is not a valid OneDrive folder name")
        parent = self._folder(drive_id, parent_id)
        return self._draft("mkdir", {"drive_id": drive_id, "parent_id": parent_id, "name": name, "conflict": "fail"},
                           "Create folder '%s' in '%s'" % (name, parent["name"]))

    def onedrive_draft_rename(self, drive_id, item_id, new_name):
        self.core.enabled()
        self._write_ok(drive_id)
        _id(item_id, "item_id")
        if not valid_remote_name(new_name):
            raise ValueError("new_name is not a valid OneDrive name")
        it = self._target(drive_id, item_id)
        return self._draft("rename", {"drive_id": drive_id, "item_id": item_id, "old_name": it["name"], "new_name": new_name,
                                      "etag": it["etag"]}, "Rename '%s' to '%s'" % (it["name"], new_name),
                           ["Links and shares that use the old name or path may stop working."])

    def onedrive_draft_move(self, drive_id, item_id, new_parent_id, new_name=None):
        """Move inside the SAME drive (Graph can not move between drives)."""
        self.core.enabled()
        self._write_ok(drive_id)
        _id(item_id, "item_id")
        if new_parent_id != "root":
            _id(new_parent_id, "new_parent_id")
        if new_name is not None and not valid_remote_name(new_name):
            raise ValueError("new_name is not a valid OneDrive name")
        it = self._target(drive_id, item_id)
        parent = self._folder(drive_id, new_parent_id)
        if parent["id"] == it["id"]:
            raise ValueError("can not move an item into itself")
        return self._draft("move", {"drive_id": drive_id, "item_id": item_id, "old_name": it["name"],
                                    "old_parent_id": it["parent_id"], "new_parent_id": parent["id"], "new_name": new_name,
                                    "etag": it["etag"]},
                           "Move '%s' into folder '%s'%s" % (it["name"], parent["name"], " as '%s'" % new_name if new_name else ""),
                           ["Moving can change who has access (inherited permissions of the new folder apply)."])

    def onedrive_draft_share_link(self, drive_id, item_id, link_type="view", scope="organization", expires_days=None,
                                  acknowledge_anonymous=False):
        """Default: read-only, organization-only. 'anonymous' (anyone with the link) is refused unless the config allows it,
        acknowledge_anonymous=True is passed AND an expiry of at most max_anonymous_days is set."""
        self.core.enabled()
        self._write_ok(drive_id)
        _id(item_id, "item_id")
        if link_type not in LINK_TYPES:
            raise ValueError("link_type must be view or edit")
        if scope not in LINK_SCOPES:
            raise ValueError("scope must be organization or anonymous")
        expires_days = _int(expires_days, 1, 365, None, "expires_days")
        if scope == "anonymous":
            if self.cfg.allow_anonymous_links is not True:
                raise NotAllowed("anonymous (anyone-with-the-link) sharing is disabled by configuration")
            if acknowledge_anonymous is not True:
                raise NotAllowed("anonymous links need acknowledge_anonymous=True")
            if expires_days is None or expires_days > self.cfg.max_anonymous_days:
                raise ValueError("anonymous links need expires_days between 1 and %d" % self.cfg.max_anonymous_days)
        it = self._target(drive_id, item_id)
        warn = ["Anyone who gets the link can use it; treat the link as a secret."]
        if scope == "anonymous":
            warn.append("ANONYMOUS: anyone on the internet with the link gets %s access until it expires." % link_type)
        if link_type == "edit":
            warn.append("EDIT link: holders can change the content.")
        return self._draft("share_link", {"drive_id": drive_id, "item_id": item_id, "item_name": it["name"],
                                          "link_type": link_type, "scope": scope, "expires_days": expires_days},
                           "Create a %s %s sharing link for '%s'" % (scope, link_type, it["name"]), warn)

    def onedrive_draft_delete(self, drive_id, item_id):
        """Moves to the RECYCLE BIN (DELETE on a driveItem). permanentDelete is not on the endpoint allow-list."""
        self.core.enabled()
        self._write_ok(drive_id)
        _id(item_id, "item_id")
        it = self._target(drive_id, item_id)
        warn = ["Goes to the OneDrive/SharePoint recycle bin, not permanent deletion; how long it can be restored depends on the tenant (not verified here)."]
        if it["is_folder"]:
            warn.append("Folder: everything inside (%s direct children) goes with it." % it["child_count"])
        return self._draft("delete", {"drive_id": drive_id, "item_id": item_id, "name": it["name"], "is_folder": it["is_folder"],
                                      "etag": it["etag"]}, "Move '%s' to the recycle bin" % it["name"], warn)

    def onedrive_show_draft(self, draft_id):
        self.core.enabled()
        d = self.core.drafts.get(draft_id, DRAFT_KINDS)
        return d.preview()

    def onedrive_discard_draft(self, draft_id):
        self.core.enabled()
        return {"discarded": self.core.drafts.discard(draft_id)}

    # ---- the only write ----
    def onedrive_apply_draft(self, draft_id, approval=None):
        self.core.enabled()
        d = self.core.drafts.get(draft_id, DRAFT_KINDS)
        p, ep = d.payload, _APPLY_EP[d.kind]
        self.core.writes(ep)                      # enabled + writes_enabled + scope, before any approval is consumed
        self._write_ok(p["drive_id"])             # the allow-list may have changed since the draft was made
        assert ENDPOINTS[ep].side_effect
        drive, base = p["drive_id"], base_path(p["drive_id"])
        if d.kind == "upload":
            _n, data, size, digest = localfs.read_upload_source(self.cfg.upload_dir, p["local_path"], self.cfg.max_upload_bytes)
            if size != p["size"] or digest != p["sha256"]:
                raise DraftStateError("the local file changed since the draft was made; create a new draft")
            path = "%s/items/%s:/%s:/content" % (base, p["parent_id"], p["name"])
            call = lambda: norm_item(self.http.put_bytes(path, {CONFLICT_PARAM: p["conflict"]}, data))  # noqa: E731
        elif d.kind == "mkdir":
            body = {"name": p["name"], "folder": {}, CONFLICT_PARAM: p["conflict"]}
            call = lambda: norm_item(self.http.post_json(item_path(drive, p["parent_id"]) + "/children", body))  # noqa: E731
        elif d.kind in ("rename", "move"):
            body = {"name": p["new_name"]} if d.kind == "rename" else {"parentReference": {"id": p["new_parent_id"]}}
            if d.kind == "move" and p.get("new_name"):
                body["name"] = p["new_name"]
            call = lambda: norm_item(self.http.patch_json("%s/items/%s" % (base, p["item_id"]), body, p.get("etag")))  # noqa: E731
        elif d.kind == "share_link":
            body = {"type": p["link_type"], "scope": p["scope"], "retainInheritedPermissions": True}
            if p.get("expires_days"):
                body["expirationDateTime"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.core.clock() + p["expires_days"] * 86400))

            def call():
                r = self.http.post_json("%s/items/%s/createLink" % (base, p["item_id"]), body)
                lk = r.get("link") if isinstance(r.get("link"), dict) else {}
                url = lk.get("webUrl")
                if not isinstance(url, str) or not url.startswith("https://"):
                    raise InvalidResponse("Graph returned no sharing link")
                return {"link_url": url, "sensitive": True, "type": clean_text(lk.get("type"), 20),
                        "scope": clean_text(lk.get("scope"), 20), "expires": body.get("expirationDateTime"),
                        "warning": "Anyone holding this URL has the access described. Do not log or post it casually."}
        else:   # delete -> recycle bin
            call = lambda: self.http.delete("%s/items/%s" % (base, p["item_id"]), p.get("etag")) and None  # noqa: E731
        result = self.core.perform(d, "apply", approval, call)
        if d.kind == "delete":
            return {"applied": True, "kind": "delete", "recycled": True, "name": p["name"]}
        if d.kind == "share_link":
            return dict(result, applied=True, kind="share_link")
        return wrap("onedrive:" + d.kind, applied=True, kind=d.kind, item=result)
