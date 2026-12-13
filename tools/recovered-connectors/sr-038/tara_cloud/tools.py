"""Cloud tools: read-first (info/status/list/verify) and draft-first, approval-gated mutations (push, restore, prune,
delete snapshot). Policy (switches, approval, untrusted wrapping, size caps, no auto-retry) lives here."""
import time

from . import packaging
from .drafts import DraftStore
from .errors import (ApprovalRequired, CloudError, ConflictError, DraftStateError, FeatureDisabled, WritesDisabled)
from .health import health_config
from .manifest import STRATEGIES, valid_snapshot_id
from .sanitize import clean_text, wrap

_KINDS = ("push", "restore", "prune", "delete_snapshot")


class CloudTools:
    def __init__(self, config, engine, drafts=None, health=None, clock=time.time):
        self.cfg, self.engine, self.health = config, engine, health
        self.drafts = drafts or DraftStore(clock=clock, ttl=config.draft_ttl_seconds)
        self._src = "cloud:" + str(getattr(engine.backend, "name", "unknown"))

    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("cloud sync is disabled (opt-in: enabled=True)")

    def _ok(self):
        if self.health:
            self.health.record_ok()

    # ---- read-only ----
    def info(self):
        c = self.cfg
        return {"enabled": c.enabled, "writes_enabled": c.writes_enabled, "namespace": c.namespace,
                "device": c.device_id, "backend": getattr(self.engine.backend, "name", "unknown"),
                "cipher": self.engine.sealer.cipher.name, "key_check": self.engine.sealer.check_value,
                "sync_paths": list(c.sync_paths), "allowed_hosts": sorted(c.allowed_hosts),
                "retention": {"keep_last": c.retention_keep_last, "keep_days": c.retention_keep_days,
                              "gc_grace_seconds": c.gc_grace_seconds},
                "end_to_end_encrypted": True, "telemetry": False}

    def status(self):
        self._enabled()
        head, _ = self.engine.read_head()
        self._ok()
        st = self.engine.state.get(self.cfg.namespace)
        out = {"head": None, "last_synced": st["last_synced"], "highest_seq_seen": st["last_seq"]}
        if head:
            out["head"] = {"snapshot_id": head["snapshot_id"], "seq": head["seq"],
                           "device": clean_text(head.get("device"), 40), "created": head.get("created")}
            out["in_sync"] = st["last_synced"] == head["snapshot_id"]
        return wrap(self._src, **out)

    def list_snapshots(self, limit=20):
        self._enabled()
        limit = max(1, min(int(limit), 100))
        snaps, bad = self.engine.snapshots()
        self._ok()
        rows = [{"snapshot_id": s, "seq": m["seq"], "device": clean_text(m["device"], 40), "created": m["created"],
                 "files": len(m["files"]), "parents": m["parents"]} for s, m in reversed(snaps)][:limit]
        return wrap(self._src, snapshots=rows, total=len(snaps), unreadable=len(bad))

    def verify(self, snapshot_id=None, deep=False):
        self._enabled()
        if snapshot_id is not None and not valid_snapshot_id(snapshot_id):
            raise ValueError("invalid snapshot id")
        res = self.engine.verify(snapshot_id, deep=deep is True)
        self._ok()
        return wrap(self._src, **res)

    # ---- drafts ----
    def _view(self, d, action=None):
        n = self.cfg.max_preview_items

        def trim(v, depth=0):
            if isinstance(v, list):
                return [trim(x, depth + 1) for x in v[:n]] + (["...(%d more)" % (len(v) - n)] if len(v) > n else [])
            if isinstance(v, dict) and depth < 3:
                return {k: trim(x, depth + 1) for k, x in v.items() if k != "chunk_keys"}
            return v
        pv = d.preview(action)
        pv["payload"] = trim(pv["payload"])
        pv["nothing_happened_yet"] = True
        pv["how_to_apply"] = "show this to the user; after explicit approval call apply_draft(draft_id, approval)"
        return wrap("local plan of %s and files" % self._src, **pv)

    def draft_push(self, strategy=None):
        self._enabled()
        plan = self.engine.plan_push(strategy)
        if plan["conflicts"]:
            raise ConflictError("conflicting changes on %d path(s); choose a strategy: %s" % (
                len(plan["conflicts"]), ", ".join(STRATEGIES)), plan["conflicts"])
        if plan["mode"] != "initial" and not any(plan["changes"].values()):
            return {"nothing_to_push": True}
        return self._view(self.drafts.create("push", plan))

    def draft_restore(self, snapshot_id=None, target=None, paths=None):
        self._enabled()
        if snapshot_id is not None and not valid_snapshot_id(snapshot_id):
            raise ValueError("invalid snapshot id")
        if paths is not None and (not isinstance(paths, list) or len(paths) > 100):
            raise ValueError("paths must be a list of at most 100 relative paths")
        plan = self.engine.plan_restore(snapshot_id, target, paths)
        if not plan["create"] and not plan["overwrite"]:
            return {"nothing_to_restore": True, "unchanged": plan["unchanged_count"]}
        return self._view(self.drafts.create("restore", plan))

    def draft_prune(self):
        self._enabled()
        plan = self.engine.plan_prune()
        if not plan["delete_snapshots"] and not plan["chunk_keys"]:
            return {"nothing_to_prune": True}
        return self._view(self.drafts.create("prune", plan))

    def draft_delete_snapshot(self, snapshot_id):
        self._enabled()
        if not valid_snapshot_id(snapshot_id):
            raise ValueError("invalid snapshot id")
        return self._view(self.drafts.create("delete_snapshot", self.engine.plan_delete_snapshot(snapshot_id)))

    def show_draft(self, draft_id):
        return self._view(self.drafts.get(draft_id))

    def discard_draft(self, draft_id):
        return {"discarded": self.drafts.discard(draft_id)}

    # ---- apply ----
    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("writes are disabled (opt-in: writes_enabled=True)")
        d = self.drafts.get(draft_id)
        if d.kind not in _KINDS:
            raise DraftStateError("unknown draft kind")
        action = "apply_" + d.kind
        fn = {"push": self.engine.apply_push, "restore": self.engine.apply_restore,
              "prune": self.engine.apply_prune, "delete_snapshot": self.engine.apply_delete_snapshot}[d.kind]
        res = self._perform(d, action, approval, lambda: fn(d.payload))
        if self.health and d.kind in ("push", "restore"):
            self.health.record_sync()
        return wrap(self._src, action=action, **res)

    def _approve(self, draft, action, approval):
        approver = self.cfg.approver
        if not callable(approver):
            raise ApprovalRequired("no approver configured; writes are refused")
        try:
            ok = approver(draft.id, approval, draft.preview(action))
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
                raise DraftStateError("outcome of a previous attempt is unknown; run status/verify before drafting again")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except CloudError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result

    # ---- deployment helpers (text only) ----
    def packaging(self, kind, **opts):
        fn = {"systemd": packaging.systemd_service, "dockerfile": packaging.dockerfile,
              "compose": packaging.compose}.get(kind)
        if fn is None:
            raise ValueError("kind must be systemd, dockerfile or compose")
        return {"kind": kind, "text": fn(**opts), "note": "text only: nothing was written, started or deployed"}

    def health_config(self, **opts):
        return health_config(**opts)
