"""Meeting sources behind one interface. All three are READ-ONLY.
  ExportImporter     - the user's own Markdown/JSON exports inside configured import_dirs.
  CacheReader        - the Granola desktop cache file at an explicit path. Its format is UNVERIFIED (a best-effort guess):
                       only whitelisted fields are copied out, nothing else (tokens, account data) is ever read on.
  RemoteApiAdapter   - STUB. Raises FeatureDisabled until a real, documented Granola API is confirmed. No network code.
Every adapter returns normalised meeting dicts (see model.normalize_meeting)."""
import json
import os
import stat

from .errors import AdapterError, FeatureDisabled, LimitExceeded, NotFound, ParseError
from .model import normalize_meeting
from .parse import parse_export_bytes

EXPORT_EXT = (".md", ".markdown", ".txt", ".json")


def _read_regular(path, max_bytes):
    """Read a regular file without following a final symlink; refuse oversize files."""
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0)
    fd = os.open(path, flags)
    with os.fdopen(fd, "rb") as f:
        st = os.fstat(f.fileno())
        if not stat.S_ISREG(st.st_mode):
            raise AdapterError("not a regular file")
        if st.st_size > max_bytes:
            raise LimitExceeded("file is larger than the configured cap")
        return f.read(max_bytes + 1)


class MeetingSource:
    name = "base"
    verified = False       # True only once the format/API has been checked against the real thing

    def __init__(self, cfg):
        self.cfg = cfg

    def meetings(self):
        raise NotImplementedError

    def list_meetings(self, limit=50, offset=0):
        ms = sorted(self.meetings(), key=lambda m: (m["created"] is None, -(m["created"] or 0), m["ref"]))
        return [{"ref": m["ref"], "title": m["title"], "created": m["created"], "participants": len(m["participants"]),
                 "has_notes": bool(m["notes"]), "has_transcript": bool(m["turns"]), "warnings": m["warnings"]}
                for m in ms[offset:offset + limit]]

    def get_meeting(self, ref):
        for m in self.meetings():
            if m["ref"] == ref:
                return m
        raise NotFound("no such meeting in the source")


class ExportImporter(MeetingSource):
    name = "export"
    verified = False       # the export layouts are assumptions

    def __init__(self, cfg):
        super().__init__(cfg)
        self.dirs = [os.path.realpath(d) for d in cfg.import_dirs]
        self.skipped = 0

    def meetings(self):
        out, files, self.skipped = [], 0, 0
        for di, d in enumerate(self.dirs):
            if not os.path.isdir(d):
                continue
            for root, dnames, fnames in os.walk(d, followlinks=False):
                dnames[:] = sorted(x for x in dnames if not os.path.islink(os.path.join(root, x)))
                for fn in sorted(fnames):
                    p = os.path.join(root, fn)
                    if not fn.lower().endswith(EXPORT_EXT) or os.path.islink(p):
                        continue
                    files += 1
                    if files > self.cfg.max_source_meetings:
                        raise LimitExceeded("too many export files (max_source_meetings)")
                    try:
                        raws = parse_export_bytes(fn, _read_regular(p, self.cfg.max_file_bytes))
                    except (ParseError, LimitExceeded, AdapterError, OSError):
                        self.skipped += 1
                        continue
                    rel = os.path.relpath(p, d).replace(os.sep, "/")
                    for k, raw in enumerate(raws):
                        ref = "d%d/%s%s" % (di, rel, "#%d" % k if len(raws) > 1 else "")
                        out.append(normalize_meeting(raw, "export", ref, self.cfg))
                        if len(out) > self.cfg.max_source_meetings:
                            raise LimitExceeded("too many meetings (max_source_meetings)")
        return out


class CacheReader(MeetingSource):
    name = "cache"
    verified = False       # the cache layout is an UNVERIFIED guess; check it against a COPY of your own file first

    def _locate(self, obj):
        node = obj
        if isinstance(node, dict) and isinstance(node.get("cache"), str):
            try:
                node = dict(node, cache=json.loads(node["cache"]))
            except ValueError:
                raise AdapterError("cache field is not JSON")
        for path in (("cache", "state"), ("state",), ()):
            cur = node
            for k in path:
                cur = cur.get(k) if isinstance(cur, dict) else None
            if isinstance(cur, dict) and isinstance(cur.get("documents"), (dict, list)):
                tr = cur.get("transcripts")
                return cur["documents"], tr if isinstance(tr, dict) else {}
        raise AdapterError("unrecognised cache layout (format is unverified); use the export importer instead")

    def meetings(self):
        if not self.cfg.cache_path:
            raise AdapterError("cache_path is not configured")
        try:
            data = _read_regular(os.path.realpath(self.cfg.cache_path), self.cfg.max_cache_bytes)
        except FileNotFoundError:
            raise AdapterError("cache file not found")
        except OSError:
            raise AdapterError("cache file cannot be read")
        if data.startswith(b"SQLite format 3"):
            raise AdapterError("SQLite caches are not supported (format unverified)")
        try:
            obj = json.loads(data.decode("utf-8"))
        except (ValueError, RecursionError):
            raise AdapterError("cache file is not JSON (format unverified)")
        docs, transcripts = self._locate(obj)
        items = docs.items() if isinstance(docs, dict) else [(d.get("id") if isinstance(d, dict) else None, d) for d in docs]
        out = []
        for key, doc in items:
            if not isinstance(doc, dict) or doc.get("deleted_at") or key is None:
                continue
            ppl = doc.get("people") if doc.get("people") is not None else doc.get("attendees")
            if isinstance(ppl, dict):
                ppl = ppl.get("attendees")
            raw = {"title": doc.get("title"), "created_at": doc.get("created_at"),
                   "notes": doc.get("notes_markdown") or doc.get("notes_plain") or doc.get("notes"),
                   "attendees": ppl, "transcript": transcripts.get(key) if isinstance(transcripts.get(key), (list, str)) else None}
            m = normalize_meeting(raw, "cache", "cache/%s" % key, self.cfg)
            m["warnings"].append("cache-format-unverified")
            out.append(m)
            if len(out) > self.cfg.max_source_meetings:
                raise LimitExceeded("too many meetings (max_source_meetings)")
        return out


class RemoteApiAdapter(MeetingSource):
    """STUB. A documented public Granola API has NOT been confirmed, so nothing is implemented: no URL, no token
    handling, no network code. Every call raises FeatureDisabled."""
    name = "api"
    verified = False

    def _off(self):
        raise FeatureDisabled("the remote Granola API adapter is disabled: no documented public API has been confirmed")

    def meetings(self):
        self._off()

    def list_meetings(self, limit=50, offset=0):
        self._off()

    def get_meeting(self, ref):
        self._off()


def build_source(cfg):
    return {"export": ExportImporter, "cache": CacheReader, "api": RemoteApiAdapter}[cfg.source](cfg)
