"""Read-only Box tools: list folder, search, file/folder metadata, comments, events, capped download.
Everything returned is wrapped as untrusted. Everything is limited to the allow-listed folders."""
import hashlib
import os

from .config import BoxConfig
from .errors import BoxError, NotEnabled, OutOfScope, TooLarge
from .http import BoxHTTP
from .sanitize import clean_text, safe_local_name, truncate, wrap
from .validate import (check_id, check_limit, check_marker, check_stream_position, check_type)

ITEM_FIELDS = "id,type,name,size,modified_at,etag,sha1,parent,path_collection,item_status,shared_link"
TEXT_EXT = {"txt", "md", "csv", "tsv", "json", "xml", "log", "yml", "yaml", "ini", "cfg", "rst", "tex", "html", "htm"}
EVENT_TYPES_OK = ("all", "changes", "sync")


def in_scope(config, item):
    """True when *item* (a Box object with id/type and ideally path_collection/parent) is inside the allow-list."""
    allowed = set(config.allowed_folder_ids)
    if not allowed or not isinstance(item, dict):
        return False
    if "0" in allowed:
        return True
    if item.get("type") == "folder" and str(item.get("id")) in allowed:
        return True
    parent = item.get("parent") or {}
    if str(parent.get("id")) in allowed:
        return True
    for p in (item.get("path_collection") or {}).get("entries", []) or []:
        if str(p.get("id")) in allowed:
            return True
    return False


def _norm(item):
    """Normalise one Box object. The shared-link URL is deliberately dropped: it is a capability secret."""
    parent = item.get("parent") or {}
    path = "/".join(clean_text(p.get("name"), 80) or "?" for p in (item.get("path_collection") or {}).get("entries", []) or [])
    sl = item.get("shared_link")
    out = {"id": str(item.get("id")), "type": item.get("type"), "name": clean_text(item.get("name"), 255),
           "size": item.get("size"), "modified_at": item.get("modified_at"), "etag": clean_text(item.get("etag"), 50),
           "sha1": clean_text(item.get("sha1"), 50), "item_status": item.get("item_status"),
           "parent_id": str(parent["id"]) if parent.get("id") is not None else None,
           "parent_name": clean_text(parent.get("name"), 255), "path": truncate(path, 500)[0] or None}
    if isinstance(sl, dict):
        out["shared_link"] = {"access": sl.get("access"), "effective_access": sl.get("effective_access"),
                              "unshared_at": sl.get("unshared_at"), "url_hidden": True}
    return out


class BoxTools:
    def __init__(self, http, config):
        if not isinstance(http, BoxHTTP) and not hasattr(http, "get_json"):
            raise TypeError("http must be a BoxHTTP")
        if not isinstance(config, BoxConfig):
            raise TypeError("config must be a BoxConfig")
        self.http, self.config = http, config

    def _gate(self):
        if self.config.enabled is not True:
            raise NotEnabled("Box connector is disabled (set BoxConfig(enabled=True))")
        if not self.config.allowed_folder_ids:
            raise OutOfScope("no folders are allow-listed; nothing can be read")

    def _item(self, kind, item_id):
        """Fetch a file/folder and enforce the folder allow-list. Returns the RAW object (used for etags)."""
        check_type(kind)
        check_id(item_id)
        self._gate()
        raw = self.http.get_json("/2.0/%ss/%s" % (kind, item_id), {"fields": ITEM_FIELDS})
        if raw.get("type") != kind or not in_scope(self.config, raw):
            raise OutOfScope("item is outside the allow-listed folders")
        return raw

    def _folder_ok(self, folder_id):
        """Raw folder if in scope (skips the fetch when the id itself is allow-listed)."""
        self._gate()
        check_id(folder_id, "folder_id")
        allowed = self.config.allowed_folder_ids
        if folder_id in allowed or "0" in allowed and folder_id == "0":
            return {"id": folder_id, "type": "folder"}
        return self._item("folder", folder_id)

    def list_folder(self, folder_id="0", limit=100, marker=None):
        self._folder_ok(folder_id)
        limit = check_limit(limit, 100, 100)
        params = {"fields": ITEM_FIELDS.replace(",path_collection", ""), "limit": limit, "usemarker": "true"}
        if check_marker(marker):
            params["marker"] = marker
        data = self.http.get_json("/2.0/folders/%s/items" % folder_id, params)
        return wrap(folder_id=folder_id, items=[_norm(i) for i in data.get("entries", []) or []][:limit],
                    next_marker=data.get("next_marker") or None)

    def search(self, query, item_type=None, file_extensions=None, ancestor_folder_ids=None, limit=30, offset=0):
        self._gate()
        q = clean_text(query, 200)
        if not q:
            raise ValueError("query must be a non-empty string")
        params = {"query": q, "limit": check_limit(limit, 30, 100),
                  "fields": ITEM_FIELDS.replace(",shared_link", "")}
        if isinstance(offset, bool) or not isinstance(offset, int) or not 0 <= offset <= 9900:
            raise ValueError("offset must be 0..9900")
        params["offset"] = offset
        if item_type is not None:
            if item_type not in ("file", "folder", "web_link"):
                raise ValueError("invalid type")
            params["type"] = item_type
        if file_extensions:
            exts = list(file_extensions)
            if len(exts) > 10 or not all(isinstance(e, str) and e.isalnum() and e.isascii() and len(e) <= 10 for e in exts):
                raise ValueError("invalid file_extensions")
            params["file_extensions"] = ",".join(e.lower() for e in exts)
        allowed = self.config.allowed_folder_ids
        anc = [check_id(a, "ancestor_folder_id") for a in (ancestor_folder_ids or [])]
        if "0" not in allowed:
            if any(a not in allowed for a in anc):
                raise OutOfScope("ancestor folder is not allow-listed")
            anc = anc or list(allowed)
        if anc:
            params["ancestor_folder_ids"] = ",".join(anc)
        data = self.http.get_json("/2.0/search", params)
        raw = data.get("entries", []) or []
        kept = [_norm(i) for i in raw if isinstance(i, dict) and in_scope(self.config, i)]
        return wrap(query=q, results=kept, filtered_out=len(raw) - len(kept), total_count=data.get("total_count"),
                    offset=params["offset"])

    def file_info(self, file_id):
        return wrap(file=_norm(self._item("file", file_id)))

    def folder_info(self, folder_id):
        return wrap(folder=_norm(self._item("folder", folder_id)))

    def comments(self, file_id, limit=50, offset=0):
        self._item("file", file_id)
        if isinstance(offset, bool) or not isinstance(offset, int) or offset < 0:
            raise ValueError("offset must be >= 0")
        data = self.http.get_json("/2.0/files/%s/comments" % file_id,
                                  {"fields": "id,message,created_at,created_by", "limit": check_limit(limit, 50, 100),
                                   "offset": offset})
        out = []
        for c in data.get("entries", []) or []:
            by = c.get("created_by") or {}
            out.append({"id": str(c.get("id")), "created_at": c.get("created_at"),
                        "author": clean_text(by.get("name"), 100), "message": clean_text(c.get("message"), 2000)})
        return wrap(file_id=file_id, comments=out, total_count=data.get("total_count"))

    def events(self, stream_position="now", stream_type="changes", limit=100):
        """Events stream. 'now' returns only a fresh position (no history). Events that cannot be tied to an
        allow-listed folder are dropped (counted) unless the whole account (0) is allow-listed."""
        self._gate()
        if stream_type not in EVENT_TYPES_OK:
            raise ValueError("stream_type must be one of %s" % ", ".join(EVENT_TYPES_OK))
        data = self.http.get_json("/2.0/events", {"stream_position": check_stream_position(stream_position),
                                                  "stream_type": stream_type, "limit": check_limit(limit, 100, 500)})
        out, dropped = [], 0
        for e in data.get("entries", []) or []:
            src = e.get("source") if isinstance(e.get("source"), dict) else None
            if src is None or not in_scope(self.config, src):
                dropped += 1
                continue
            by = e.get("created_by") or {}
            out.append({"event_id": clean_text(e.get("event_id"), 80), "event_type": clean_text(e.get("event_type"), 60),
                        "created_at": e.get("created_at"), "actor": clean_text(by.get("name"), 100),
                        "source": {"type": src.get("type"), "id": str(src.get("id")),
                                   "name": clean_text(src.get("name"), 255)}})
        return wrap(events=out, dropped_out_of_scope=dropped, next_stream_position=str(data.get("next_stream_position")))

    def _fetch(self, file_id, cap):
        raw = self._item("file", file_id)
        size = raw.get("size")
        if isinstance(size, int) and size > cap:
            raise TooLarge("file is %d bytes; the cap is %d" % (size, cap))
        _, body = self.http.download(file_id, cap)
        if len(body) > cap:
            raise TooLarge("download exceeded the %d byte cap" % cap)
        return raw, body

    def download(self, file_id, max_bytes=None):
        """Text-like files (by extension) are returned as untrusted text; other types return metadata only."""
        cap = min(int(max_bytes or self.config.max_download_bytes), self.config.max_download_bytes)
        raw = self._item("file", file_id)
        ext = (raw.get("name") or "").rsplit(".", 1)[-1].lower() if "." in (raw.get("name") or "") else ""
        meta = _norm(raw)
        if ext not in TEXT_EXT:
            return wrap(file=meta, readable=False, content=None,
                        reason="only text-like extensions are returned inline; use download_to_file for others")
        if isinstance(raw.get("size"), int) and raw["size"] > cap:
            return wrap(file=meta, readable=False, content=None, truncated=False,
                        reason="file is %d bytes, over the %d byte cap" % (raw["size"], cap))
        _, body = self.http.download(file_id, cap)
        truncated = len(body) > cap
        text = body[:cap].decode("utf-8", "replace")
        return wrap(file=meta, readable=True, content=text.rstrip("\ufffd") if truncated else text,
                    truncated=truncated, bytes_returned=min(len(body), cap))

    def download_to_file(self, file_id, name=None):
        """Save one file into config.download_dir (never overwrites; mode 600; SHA-1 verified when Box gives one)."""
        d = self.config.download_dir
        if not d:
            raise NotEnabled("download_dir is not configured")
        cap = self.config.max_download_bytes
        raw, body = self._fetch(file_id, cap)
        sha1 = raw.get("sha1")
        if sha1 and hashlib.sha1(body).hexdigest() != sha1:
            raise BoxError("downloaded bytes do not match Box's SHA-1; nothing was saved")
        target = os.path.join(d, safe_local_name(name or raw.get("name")))
        if os.path.dirname(os.path.realpath(target)) != d:
            raise OutOfScope("target path escapes download_dir")
        tmp = os.path.join(d, ".tara_box_%s.part" % os.urandom(6).hex())
        fd = os.open(tmp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        try:
            with os.fdopen(fd, "wb") as fh:
                fh.write(body)
            os.link(tmp, target)   # fails if target exists: never overwrites
        except FileExistsError:
            raise BoxError("a local file with that name already exists; nothing was saved") from None
        finally:
            if os.path.exists(tmp):
                os.unlink(tmp)
        return wrap(saved_as=os.path.basename(target), bytes=len(body), sha1_verified=bool(sha1), file=_norm(raw))
