"""Snapshot manifests: a full, versioned file list (path -> size, keyed digest, mode, chunk ids), canonical JSON,
strict validation (manifests from the backend are untrusted until authenticated AND validated), diff and 3-way merge."""
import json
import re

from .errors import InvalidPath, ManifestError

FORMAT = 1
_HEX64 = re.compile(r"^[0-9a-f]{64}$")
_SNAP = re.compile(r"^[0-9a-f]{32}$")
_CTRL = re.compile(r"[\x00-\x1f\x7f]")
MAX_PATH = 512


def validate_relpath(p):
    """Relative, '/'-separated, no '.', '..', empty parts, backslashes or control characters."""
    if not isinstance(p, str) or not p or len(p) > MAX_PATH or p.startswith("/") or "\\" in p or _CTRL.search(p):
        raise InvalidPath("invalid relative path")
    for part in p.split("/"):
        if part in ("", ".", ".."):
            raise InvalidPath("invalid relative path")
    return p


def valid_snapshot_id(s):
    return isinstance(s, str) and bool(_SNAP.match(s))


def make_entry(size, sha, mode, mtime, chunks):
    return {"size": int(size), "sha": sha, "mode": int(mode) & 0o777, "mtime": int(mtime), "chunks": list(chunks)}


def new_manifest(namespace, device, seq, parents, files, created, key_check, chunk_size):
    return {"format": FORMAT, "namespace": namespace, "device": device, "seq": int(seq), "parents": list(parents),
            "created": int(created), "key_check": key_check, "chunk_size": int(chunk_size), "files": dict(files)}


def encode_manifest(m, max_bytes):
    data = json.dumps(m, sort_keys=True, separators=(",", ":"), ensure_ascii=True).encode("ascii")
    if len(data) > max_bytes:
        raise ManifestError("manifest exceeds %d bytes" % max_bytes)
    return data


def _int(v, lo=0, hi=1 << 62):
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ManifestError("bad integer field")
    return v


def decode_manifest(data, max_bytes, max_files=100000):
    """Parse + validate. Raises ManifestError for anything unexpected."""
    if len(data) > max_bytes:
        raise ManifestError("manifest too large")
    try:
        m = json.loads(data.decode("utf-8"))
    except (UnicodeDecodeError, ValueError):
        raise ManifestError("manifest is not valid JSON") from None
    if not isinstance(m, dict) or m.get("format") != FORMAT:
        raise ManifestError("unsupported manifest format")
    for k, t in (("namespace", str), ("device", str), ("key_check", str), ("parents", list), ("files", dict)):
        if not isinstance(m.get(k), t):
            raise ManifestError("manifest field %s has the wrong type" % k)
    _int(m.get("seq"), 1)
    _int(m.get("created"))
    cs = _int(m.get("chunk_size"), 1 << 10, 1 << 26)
    if len(m["parents"]) > 4 or not all(valid_snapshot_id(p) for p in m["parents"]):
        raise ManifestError("bad parents")
    if len(m["files"]) > max_files:
        raise ManifestError("too many files")
    for path, e in m["files"].items():
        try:
            validate_relpath(path)
        except InvalidPath:
            raise ManifestError("manifest contains an invalid path") from None
        if not isinstance(e, dict) or set(e) != {"size", "sha", "mode", "mtime", "chunks"}:
            raise ManifestError("bad file entry")
        size = _int(e["size"])
        _int(e["mode"], 0, 0o777)
        _int(e["mtime"])
        if not isinstance(e["sha"], str) or not _HEX64.match(e["sha"]):
            raise ManifestError("bad digest")
        ch = e["chunks"]
        if not isinstance(ch, list) or not all(isinstance(c, str) and _HEX64.match(c) for c in ch) or \
                len(ch) != -(-size // cs):
            raise ManifestError("chunk list does not match file size")
    return m


def same(a, b):
    """Same content and mode (mtime is informational only)."""
    if a is None or b is None:
        return a is None and b is None
    return a["sha"] == b["sha"] and a["size"] == b["size"] and a["mode"] == b["mode"]


def diff(old, new):
    """old/new: files dicts (path -> entry). Returns sorted lists added, modified, removed."""
    old, new = old or {}, new or {}
    return {"added": sorted(p for p in new if p not in old),
            "modified": sorted(p for p in new if p in old and not same(old[p], new[p])),
            "removed": sorted(p for p in old if p not in new)}


def three_way(base, local, remote):
    """Merge file dicts. Returns (merged, conflicts). A path changed on one side only takes that side's state
    (including deletion); changed identically on both sides is fine; changed differently on both is a conflict."""
    base, local, remote = base or {}, local or {}, remote or {}
    merged, conflicts = {}, []
    for path in sorted(set(base) | set(local) | set(remote)):
        b, l, r = base.get(path), local.get(path), remote.get(path)
        if same(l, r) or same(b, r):
            pick = l
        elif same(b, l):
            pick = r
        else:
            kind = "delete-vs-edit" if (l is None or r is None) else "edit-vs-edit"
            conflicts.append({"path": path, "kind": kind, "local": l, "remote": r})
            continue
        if pick is not None:
            merged[path] = pick
    return merged, conflicts


STRATEGIES = ("keep_local", "keep_remote", "keep_both")


def resolve(merged, conflicts, strategy, device):
    """Apply a strategy to every conflict. keep_both keeps the remote version at the path and stores the local
    version beside it as '<path>.conflict-<device>' (numbered if taken). Returns a new files dict."""
    if strategy not in STRATEGIES:
        raise ManifestError("unknown strategy")
    out = dict(merged)
    for c in conflicts:
        p, l, r = c["path"], c["local"], c["remote"]
        if strategy == "keep_local":
            pick = l
        elif strategy == "keep_remote":
            pick = r
        else:
            pick = r if r is not None else l
            if l is not None and r is not None:
                alt, n = "%s.conflict-%s" % (p, device), 1
                while alt in out or alt in merged:
                    n += 1
                    alt = "%s.conflict-%s-%d" % (p, device, n)
                validate_relpath(alt)
                out[alt] = l
        if pick is not None:
            out[p] = pick
    return out
