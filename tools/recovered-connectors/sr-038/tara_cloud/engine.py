"""Sync engine: plans (read-only) and applies (mutating) for push, restore, prune and snapshot deletion.
Apply methods are called only through CloudTools after approval. The backend only ever sees sealed objects."""
import json
import os
import threading
import time

from . import index, manifest as mf
from .errors import (ChangedDuringSync, ConflictError, DraftStateError, IntegrityError, LimitExceeded, ManifestError,
                     NotFound, PathNotAllowed, PreconditionFailed, RollbackDetected)
from .state import StateStore

_P = b"tara-cloud:"


class SyncEngine:
    def __init__(self, config, backend, sealer, state=None, clock=time.time):
        self.cfg, self.backend, self.sealer, self.clock = config, backend, sealer, clock
        self.state = state or StateStore(config.state_path)
        self.lock = threading.RLock()
        self._mcache = {}

    # ---- keys and aad ----
    def k_chunk(self, cid):
        return "%s/chunks/%s/%s" % (self.cfg.namespace, cid[:2], cid)

    def k_manifest(self, sid):
        return "%s/manifests/%s" % (self.cfg.namespace, sid)

    @property
    def k_head(self):
        return "%s/head" % self.cfg.namespace

    def _aad(self, kind, ident=""):
        return _P + kind.encode() + b":" + self.cfg.namespace.encode() + b":" + ident.encode()

    # ---- remote reads ----
    def read_head(self):
        """-> (head dict or None, token). Authenticated; a head older than the highest seq seen is a rollback."""
        try:
            data, tok = self.backend.get(self.k_head, 65536)
        except NotFound:
            return None, None
        try:
            h = json.loads(self.sealer.open(data, self._aad("head")).decode("utf-8"))
        except ValueError:
            raise IntegrityError("head object is malformed") from None
        if not (isinstance(h, dict) and mf.valid_snapshot_id(h.get("snapshot_id")) and isinstance(h.get("seq"), int)
                and h["seq"] >= 1):
            raise IntegrityError("head object is malformed")
        if h["seq"] < self.state.get(self.cfg.namespace)["last_seq"]:
            raise RollbackDetected("remote head is older than one seen before: possible rollback/replay attack")
        return h, tok

    def load_manifest(self, sid):
        if not mf.valid_snapshot_id(sid):
            raise ValueError("invalid snapshot id")
        if sid in self._mcache:
            return self._mcache[sid]
        data, _ = self.backend.get(self.k_manifest(sid), self.cfg.max_manifest_bytes + 4096)
        body = self.sealer.open(data, self._aad("manifest", sid))
        m = mf.decode_manifest(body, self.cfg.max_manifest_bytes)
        if self.sealer.keyed_id(b"snapshot", body)[:32] != sid:
            raise IntegrityError("manifest does not match its id")
        if m["namespace"] != self.cfg.namespace:
            raise ManifestError("manifest belongs to another namespace")
        if m["key_check"] != self.sealer.check_value:
            raise IntegrityError("manifest was written with a different key")
        if len(self._mcache) > 16:
            self._mcache.clear()
        self._mcache[sid] = m
        return m

    def snapshot_ids(self):
        infos, truncated = self.backend.list("%s/manifests/" % self.cfg.namespace, self.cfg.max_list_results)
        if truncated:
            raise LimitExceeded("more than %d snapshots; prune first" % self.cfg.max_list_results)
        return [i.key.rsplit("/", 1)[-1] for i in infos if mf.valid_snapshot_id(i.key.rsplit("/", 1)[-1])]

    def snapshots(self):
        """-> (list of (id, manifest) oldest first, list of unreadable ids)"""
        good, bad = [], []
        for sid in self.snapshot_ids():
            try:
                good.append((sid, self.load_manifest(sid)))
            except (IntegrityError, ManifestError, NotFound):
                bad.append(sid)
        good.sort(key=lambda t: (t[1]["seq"], t[1]["created"], t[0]))
        return good, bad

    def _digest(self, files):
        rows = sorted((p, e["sha"], e["mode"]) for p, e in files.items())
        return self.sealer.keyed_id(b"local-digest", json.dumps(rows).encode("utf-8"))

    # ---- push ----
    def _combine(self, local, head, strategy):
        """-> (final files, conflicts, mode, base_id, remote_files, head_manifest)."""
        st = self.state.get(self.cfg.namespace)
        if head is None:
            return dict(local), [], "initial", st["last_synced"], {}, None
        hm = self.load_manifest(head["snapshot_id"])
        base_id = st["last_synced"]
        if base_id == head["snapshot_id"]:
            return dict(local), [], "fast-forward", base_id, hm["files"], hm
        try:
            base = self.load_manifest(base_id)["files"] if base_id else {}
        except (NotFound, IntegrityError, ManifestError):
            base = {}
        merged, conflicts = mf.three_way(base, local, hm["files"])
        if conflicts and strategy:
            merged = mf.resolve(merged, conflicts, strategy, self.cfg.device_id)
            conflicts = []
        return merged, conflicts, "merge", base_id, hm["files"], hm

    def plan_push(self, strategy=None):
        if strategy is not None and strategy not in mf.STRATEGIES:
            raise ValueError("strategy must be one of: " + ", ".join(mf.STRATEGIES))
        local, skipped = index.scan(self.cfg, self.sealer)
        head, _ = self.read_head()
        final, conflicts, mode, base_id, remote_files, _hm = self._combine(local, head, strategy)
        changes = mf.diff(remote_files, final)
        est = sum(local[p]["size"] for p in changes["added"] + changes["modified"] if p in local)
        return {"mode": mode, "namespace": self.cfg.namespace, "device": self.cfg.device_id, "base": base_id,
                "head": head["snapshot_id"] if head else None, "strategy": strategy,
                "local_digest": self._digest(local), "file_count": len(final), "changes": changes,
                "conflicts": [{"path": c["path"], "kind": c["kind"]} for c in conflicts],
                "upload_bytes_estimate": est, "skipped": [list(s) for s in skipped[:50]], "skipped_count": len(skipped),
                "note": "estimate: an upper bound; chunks that already exist remotely are not uploaded"}

    def apply_push(self, payload):
        with self.lock:
            local, _ = index.scan(self.cfg, self.sealer)
            if self._digest(local) != payload["local_digest"]:
                raise DraftStateError("local files changed since the draft; draft again")
            head, tok = self.read_head()
            if (head["snapshot_id"] if head else None) != payload["head"]:
                raise ConflictError("remote head moved since the draft; draft again")
            final, conflicts, mode, base_id, remote_files, _hm = self._combine(local, head, payload.get("strategy"))
            if conflicts:
                raise ConflictError("conflicting changes need a strategy", conflicts)
            if not any(mf.diff(remote_files, final).values()):
                return {"ok": True, "snapshot_id": head["snapshot_id"] if head else None, "uploaded_chunks": 0,
                        "uploaded_bytes": 0, "note": "remote already up to date"}
            up_chunks = up_bytes = 0
            by_sha = {e["sha"]: (rel, e) for rel, e in local.items()}
            done = set()
            for path, entry in sorted(final.items()):      # entries may sit at a new path (keep_both)
                if entry["sha"] in done or entry["sha"] not in by_sha or mf.same(remote_files.get(path), entry):
                    continue
                done.add(entry["sha"])
                n = self._upload_file(*by_sha[entry["sha"]])
                up_chunks, up_bytes = up_chunks + n[0], up_bytes + n[1]
            seq = (head["seq"] if head else 0) + 1
            parents = [p for p in dict.fromkeys([head["snapshot_id"] if head else None, base_id]) if p][:2]
            m = mf.new_manifest(self.cfg.namespace, self.cfg.device_id, seq, parents, final, int(self.clock()),
                                self.sealer.check_value, self.cfg.chunk_size)
            body = mf.encode_manifest(m, self.cfg.max_manifest_bytes)
            sid = self.sealer.keyed_id(b"snapshot", body)[:32]
            self.backend.put(self.k_manifest(sid), self.sealer.seal(body, self._aad("manifest", sid)))
            hb = json.dumps({"snapshot_id": sid, "seq": seq, "device": self.cfg.device_id,
                             "created": int(self.clock())}).encode("utf-8")
            sealed = self.sealer.seal(hb, self._aad("head"))
            try:
                if head:
                    self.backend.put(self.k_head, sealed, if_match=tok)
                else:
                    self.backend.put(self.k_head, sealed, if_none_match=True)
            except PreconditionFailed:
                raise ConflictError("remote head moved during the push; nothing was published, draft again") from None
            pulled = any(not mf.same(final.get(p), local.get(p)) for p in set(final) | set(local))
            self.state.update(self.cfg.namespace, last_synced=None if pulled else sid, last_seq=seq)
            return {"ok": True, "snapshot_id": sid, "seq": seq, "uploaded_chunks": up_chunks,
                    "uploaded_bytes": up_bytes, "remote_changes_not_applied_locally": pulled,
                    "note": "restore the head snapshot to apply remote-only changes locally" if pulled else None}

    def _upload_file(self, rel, entry):
        n = b = 0
        path = os.path.join(os.path.realpath(self.cfg.sync_root), rel)
        for cid, data in zip(entry["chunks"], index.iter_chunks(path, self.cfg.chunk_size, entry["size"])):
            if self.sealer.keyed_id(b"chunk", data) != cid:
                raise ChangedDuringSync("file changed during upload; draft again")
            key = self.k_chunk(cid)
            if not self.backend.exists(key):
                self.backend.put(key, self.sealer.seal(data, self._aad("chunk", cid)))
                n, b = n + 1, b + len(data)
        return n, b

    # ---- fetch / verify ----
    def fetch_chunk(self, cid):
        data, _ = self.backend.get(self.k_chunk(cid), self.cfg.max_object_bytes)
        plain = self.sealer.open(data, self._aad("chunk", cid))
        if self.sealer.keyed_id(b"chunk", plain) != cid:
            raise IntegrityError("chunk content does not match its id")
        return plain

    def verify(self, snapshot_id=None, deep=False):
        head, _ = self.read_head()
        sid = snapshot_id or (head["snapshot_id"] if head else None)
        if not sid:
            raise NotFound("no snapshot yet")
        m = self.load_manifest(sid)
        chunks = sorted({c for e in m["files"].values() for c in e["chunks"]})
        missing, corrupt, checked, nbytes = [], [], 0, 0
        for c in chunks:
            checked += 1
            if deep:
                nbytes += self.cfg.chunk_size
                if nbytes > self.cfg.max_verify_bytes:
                    raise LimitExceeded("deep verify exceeds max_verify_bytes")
                try:
                    self.fetch_chunk(c)
                except NotFound:
                    missing.append(c[:12])
                except IntegrityError:
                    corrupt.append(c[:12])
            elif not self.backend.exists(self.k_chunk(c)):
                missing.append(c[:12])
        return {"snapshot_id": sid, "ok": not missing and not corrupt, "deep": bool(deep), "chunks_checked": checked,
                "missing": missing[:20], "corrupt": corrupt[:20], "files": len(m["files"])}

    # ---- restore ----
    def _select(self, m, paths):
        if not paths:
            return dict(m["files"])
        sel = {}
        for p in paths:
            mf.validate_relpath(p)
            for rel, e in m["files"].items():
                if rel == p or rel.startswith(p + "/"):
                    sel[rel] = e
        if not sel:
            raise NotFound("none of the requested paths exist in that snapshot")
        return sel

    def plan_restore(self, snapshot_id=None, target=None, paths=None):
        if snapshot_id is None:
            head, _ = self.read_head()
            if not head:
                raise NotFound("no snapshot yet")
            snapshot_id = head["snapshot_id"]
        m = self.load_manifest(snapshot_id)
        tgt = index.resolve_target(self.cfg, target or self.cfg.sync_root)
        sel = self._select(m, paths)
        create, overwrite, same_n, size = [], [], 0, 0
        for rel, e in sorted(sel.items()):
            dest = index.safe_dest(tgt, rel)
            if not os.path.lexists(dest):
                create.append(rel)
            elif index.file_digest(dest, self.sealer, self.cfg.chunk_size) == e["sha"]:
                same_n += 1
                continue
            else:
                overwrite.append(rel)
            size += e["size"]
        return {"snapshot_id": snapshot_id, "target": tgt, "paths": list(paths) if paths else None,
                "create": create, "overwrite": overwrite, "unchanged_count": same_n, "bytes": size,
                "selection_digest": self._digest(sel), "full": not paths,
                "note": "overwritten files are moved to %s/<timestamp>/ inside the target, never deleted" % index.TRASH}

    def apply_restore(self, payload):
        with self.lock:
            sid, tgt = payload["snapshot_id"], index.resolve_target(self.cfg, payload["target"])
            m = self.load_manifest(sid)
            sel = self._select(m, payload["paths"])
            if self._digest(sel) != payload["selection_digest"]:
                raise DraftStateError("snapshot selection changed since the draft; draft again")
            trash = os.path.join(tgt, index.TRASH, time.strftime("%Y%m%dT%H%M%S", time.gmtime(self.clock())))
            todo = set(payload["create"]) | set(payload["overwrite"])
            if os.path.islink(os.path.join(tgt, index.TRASH)):
                raise PathNotAllowed("trash directory is a symlink")
            written = replaced = 0
            for rel in sorted(todo):
                e = sel.get(rel)
                if e is None:
                    continue
                if rel in payload["create"] and os.path.lexists(index.safe_dest(tgt, rel)):
                    raise DraftStateError("a file appeared at %s after the draft; draft again" % rel[:80])
                gen = (self.fetch_chunk(c) for c in e["chunks"])
                if index.write_restored(tgt, rel, e, gen, self.sealer, trash):
                    replaced += 1
                written += 1
            if payload["full"] and tgt == os.path.realpath(self.cfg.sync_root or "/nonexistent"):
                head, _ = self.read_head()
                if head and head["snapshot_id"] == sid:
                    self.state.update(self.cfg.namespace, last_synced=sid, last_seq=head["seq"])
            return {"ok": True, "files_written": written, "files_replaced_into_trash": replaced}

    # ---- retention ----
    def plan_prune(self):
        snaps, bad = self.snapshots()
        head, _ = self.read_head()
        now = self.clock()
        keep = {s for s, _m in snaps[-self.cfg.retention_keep_last:]}
        if self.cfg.retention_keep_days:
            keep |= {s for s, m in snaps if now - m["created"] <= self.cfg.retention_keep_days * 86400}
        if head:
            keep.add(head["snapshot_id"])
        ls = self.state.get(self.cfg.namespace)["last_synced"]
        if ls:
            keep.add(ls)
        drop = [s for s, _m in snaps if s not in keep]
        refs = {c for s, m in snaps if s in keep for e in m["files"].values() for c in e["chunks"]}
        chunks, freed, gc = [], 0, not bad
        if gc:
            infos, truncated = self.backend.list("%s/chunks/" % self.cfg.namespace, self.cfg.max_list_results * 50)
            for i in infos:
                cid = i.key.rsplit("/", 1)[-1]
                if cid in refs or i.mtime is None or now - i.mtime < self.cfg.gc_grace_seconds:
                    continue
                chunks.append(i.key)
                freed += i.size
        chunks = sorted(chunks)[:5000]
        return {"delete_snapshots": drop, "keep_snapshots": sorted(keep), "chunk_keys": chunks,
                "chunk_count": len(chunks), "bytes_freed_estimate": freed, "unreadable_manifests": len(bad),
                "chunk_gc": gc, "grace_seconds": self.cfg.gc_grace_seconds,
                "note": "estimate; chunks younger than the grace period or with unknown age are never deleted"
                        + ("" if gc else "; chunk GC skipped because some manifests are unreadable")}

    def apply_prune(self, payload):
        with self.lock:
            cur = self.plan_prune()
            snaps = [s for s in payload["delete_snapshots"] if s in cur["delete_snapshots"]]
            now_ok = set(cur["chunk_keys"])
            chunks = [c for c in payload["chunk_keys"] if c in now_ok] if cur["chunk_gc"] else []
            for s in snaps:                      # manifests first: an interrupted run leaves only orphan chunks
                self.backend.delete(self.k_manifest(s))
                self._mcache.pop(s, None)
            for c in chunks:
                self.backend.delete(c)
            return {"ok": True, "snapshots_deleted": len(snaps), "chunks_deleted": len(chunks),
                    "skipped_because_state_changed": (len(payload["delete_snapshots"]) - len(snaps)) +
                    (len(payload["chunk_keys"]) - len(chunks))}

    def plan_delete_snapshot(self, snapshot_id):
        m = self.load_manifest(snapshot_id)
        head, _ = self.read_head()
        if head and head["snapshot_id"] == snapshot_id:
            raise PathNotAllowed("the head snapshot cannot be deleted")
        if self.state.get(self.cfg.namespace)["last_synced"] == snapshot_id:
            raise PathNotAllowed("the last synced snapshot cannot be deleted")
        return {"snapshot_id": snapshot_id, "seq": m["seq"], "created": m["created"], "files": len(m["files"]),
                "note": "only the manifest is deleted; unreferenced chunks are removed by a later prune"}

    def apply_delete_snapshot(self, payload):
        with self.lock:
            sid = payload["snapshot_id"]
            self.plan_delete_snapshot(sid)     # re-check head / last synced right before deleting
            self.backend.delete(self.k_manifest(sid))
            self._mcache.pop(sid, None)
            return {"ok": True, "snapshot_id": sid}
