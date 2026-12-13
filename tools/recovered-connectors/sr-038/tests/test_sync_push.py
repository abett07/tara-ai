import json
import os
import unittest

from tara_cloud.errors import (ApprovalRequired, ChangedDuringSync, ConflictError, DraftStateError, IntegrityError,
                               NotFound, RollbackDetected, TransportError)
from tests.helpers import Env, make_sealer
from tara_cloud import SyncEngine, KeyMaterial


class TestPush(Env):
    def setUp(self):
        self.setup_env()

    def test_initial_push_uploads_only_encrypted_objects(self):
        self.write("data/notes.txt", b"my private diary entry")
        d = self.tools.draft_push()
        self.assertEqual(d["payload"]["mode"], "initial")
        self.assertEqual(d["payload"]["changes"]["added"], ["data/notes.txt"])
        self.assertEqual(self.backend.log, [])        # drafting uploads nothing
        res = self.approve_apply(d)
        self.assertEqual((res["seq"], res["uploaded_chunks"]), (1, 1))
        blobs = b"".join(v[0] for v in self.backend._o.values())
        self.assertNotIn(b"my private diary", blobs)
        self.assertNotIn(b"notes.txt", blobs)
        self.assertEqual(sorted(k.split("/")[1] for k in self.backend._o), ["chunks", "head", "manifests"])
        st = self.tools.status()
        self.assertTrue(st["in_sync"])
        self.assertTrue(st["untrusted"])

    def test_everything_in_manifest_and_head_is_sealed(self):
        self.write("data/a", b"a")
        self.push()
        for k, v in self.backend._o.items():
            self.assertTrue(v[0].startswith(b"TCL1"), k)
            with self.assertRaises(IntegrityError):
                make_sealer(KeyMaterial.generate_text()).open(v[0], b"any")

    def test_second_push_is_incremental_and_dedupes(self):
        self.write("data/a", b"A" * 10)
        self.write("data/b", b"B" * 10)
        self.push()
        self.backend.log.clear()
        self.write("data/c", b"C" * 10)
        self.write("data/dup", b"A" * 10)          # same content as a: chunk already stored
        res = self.push()
        self.assertEqual((res["seq"], res["uploaded_chunks"]), (2, 1))
        self.assertEqual(len(self.backend.puts("/chunks/")), 1)

    def test_nothing_to_push(self):
        self.write("data/a", b"a")
        self.push()
        self.assertEqual(self.tools.draft_push(), {"nothing_to_push": True})

    def test_deletion_propagates_to_manifest_not_to_chunks(self):
        self.write("data/a", b"a")
        self.write("data/b", b"b")
        self.push()
        os.unlink(os.path.join(self.root, "data", "b"))
        d = self.tools.draft_push()
        self.assertEqual(d["payload"]["changes"]["removed"], ["data/b"])
        n = len(self.backend.list("tara/chunks/", 100)[0])
        self.approve_apply(d)
        self.assertEqual(len(self.backend.list("tara/chunks/", 100)[0]), n)
        head, _ = self.engine.read_head()
        self.assertEqual(sorted(self.engine.load_manifest(head["snapshot_id"])["files"]), ["data/a"])

    def test_large_multichunk_file(self):
        data = os.urandom(200000)
        self.write("data/big", data)
        self.assertEqual(self.push()["uploaded_chunks"], 4)
        head, _ = self.engine.read_head()
        self.assertEqual(len(self.engine.load_manifest(head["snapshot_id"])["files"]["data/big"]["chunks"]), 4)

    def test_apply_needs_enabled_writes_and_approval(self):
        self.write("data/a", b"a")
        d = self.tools.draft_push()
        with self.assertRaises(ApprovalRequired):
            self.tools.apply_draft(d["draft_id"])
        with self.assertRaises(ApprovalRequired):
            self.tools.apply_draft(d["draft_id"], "appr_forged")
        self.assertEqual(self.backend.log, [])

    def test_local_change_between_draft_and_apply_is_refused(self):
        self.write("data/a", b"a")
        d = self.tools.draft_push()
        self.write("data/a", b"changed after the draft")
        with self.assertRaises(DraftStateError):
            self.approve_apply(d)
        self.assertEqual(self.backend._o, {})

    def test_file_changing_during_upload_aborts_before_publishing(self):
        p = self.write("data/a", b"a" * 100)
        d = self.tools.draft_push()
        orig = self.engine._upload_file

        def racing(rel, entry):
            with open(p, "wb") as f:
                f.write(b"b" * 100)
            return orig(rel, entry)
        self.engine._upload_file = racing
        with self.assertRaises(ChangedDuringSync):
            self.approve_apply(d)
        self.assertNotIn("tara/head", self.backend._o)

    def test_cas_race_loses_cleanly(self):
        self.write("data/a", b"a")
        self.push()
        self.write("data/a", b"a2")
        d = self.tools.draft_push()

        def other_device(key):
            if key.endswith("/head"):
                self.backend.before_put = None
                self.backend._o["tara/head"] = (b"x", "othertoken", 0)
        self.backend.before_put = other_device
        with self.assertRaises(ConflictError) as cm:
            self.approve_apply(d)
        self.assertIn("nothing was published", str(cm.exception))
        self.assertEqual(self.tools.drafts.get(d["draft_id"]).state["apply_push"], "failed")

    def test_uncertain_head_write_is_never_auto_retried(self):
        self.write("data/a", b"a")
        d = self.tools.draft_push()
        self.backend.fail["/head"] = TransportError("connection reset")
        with self.assertRaises(TransportError):
            self.approve_apply(d)
        self.assertEqual(self.tools.drafts.get(d["draft_id"]).state["apply_push"], "unknown")
        n = len(self.backend.puts("/head"))
        dd = self.tools.drafts.get(d["draft_id"])
        with self.assertRaises(DraftStateError):
            self.tools.apply_draft(dd.id, self.gate.grant(dd.id, dd.sha256, "apply_push"))
        self.assertEqual(len(self.backend.puts("/head")), n)

    def test_chunk_upload_failure_is_a_retryable_failure_not_unknown(self):
        from tara_cloud.errors import BackendError
        self.write("data/a", b"a")
        d = self.tools.draft_push()
        self.backend.fail["/chunks/"] = BackendError("boom")
        with self.assertRaises(BackendError):
            self.approve_apply(d)
        self.assertEqual(self.tools.drafts.get(d["draft_id"]).state["apply_push"], "failed")
        self.assertNotIn("tara/head", self.backend._o)
        self.backend.fail.clear()
        self.assertEqual(self.approve_apply(d)["seq"], 1)

    def test_rollback_is_detected(self):
        self.write("data/a", b"a")
        self.push()
        old = dict(self.backend._o)
        self.write("data/a", b"b")
        self.push()
        self.backend._o["tara/head"] = old["tara/head"]       # server replays an older head
        with self.assertRaises(RollbackDetected):
            self.engine.read_head()

    def test_tampered_or_foreign_head_is_rejected(self):
        self.write("data/a", b"a")
        self.push()
        v = self.backend._o["tara/head"]
        bad = bytearray(v[0])
        bad[-3] ^= 1
        self.backend._o["tara/head"] = (bytes(bad), v[1], v[2])
        with self.assertRaises(IntegrityError):
            self.engine.read_head()

    def test_manifest_swap_between_ids_is_rejected(self):
        self.write("data/a", b"a")
        self.push()
        self.write("data/a", b"bb")
        self.push()
        ids = sorted(k for k in self.backend._o if "/manifests/" in k)
        a, b = self.backend._o[ids[0]], self.backend._o[ids[1]]
        self.backend._o[ids[0]], self.backend._o[ids[1]] = b, a
        self.engine._mcache.clear()
        with self.assertRaises(IntegrityError):
            self.engine.load_manifest(ids[0].rsplit("/", 1)[1])

    def test_wrong_key_is_reported_as_integrity_error(self):
        self.write("data/a", b"a")
        self.push()
        other = SyncEngine(self.cfg, self.backend, make_sealer(KeyMaterial.generate_text()), None, self.clock)
        with self.assertRaises(IntegrityError):
            other.read_head()

    def test_namespaces_are_isolated(self):
        self.write("data/a", b"a")
        self.push()
        from tara_cloud import CloudConfig, StateStore
        cfg2 = CloudConfig(enabled=True, namespace="other", sync_root=self.root, sync_paths=["data"])
        e2 = SyncEngine(cfg2, self.backend, self.sealer, StateStore(), self.clock)
        self.assertEqual(e2.read_head(), (None, None))

    def test_drafting_without_paths_configured_is_an_error(self):
        from tara_cloud.errors import PathNotAllowed
        self.setup_env(sync_paths=[])
        with self.assertRaises(PathNotAllowed):
            self.tools.draft_push()


class TestMerge(Env):
    """Two devices, one backend, same key."""

    def setUp(self):
        self.setup_env()
        self.write("data/shared.txt", b"v1")
        self.write("data/keep.txt", b"keep")
        self.push()
        # second device: own root and state, same backend and key
        import tempfile, shutil
        from tara_cloud import ApprovalGate, CloudConfig, CloudTools, StateStore
        self.root2 = tempfile.mkdtemp(prefix="tara-cloud-dev2-")
        self.addCleanup(shutil.rmtree, self.root2, True)
        os.makedirs(os.path.join(self.root2, "data"))
        self.gate2 = ApprovalGate(clock=self.clock)
        self.cfg2 = CloudConfig(enabled=True, writes_enabled=True, sync_root=self.root2, sync_paths=["data"],
                                approver=self.gate2, chunk_size=64 << 10, device_id="pi")
        self.eng2 = SyncEngine(self.cfg2, self.backend, self.sealer, StateStore(), self.clock)
        self.tools2 = CloudTools(self.cfg2, self.eng2, clock=self.clock)

    def apply2(self, d):
        dr = self.tools2.drafts.get(d["draft_id"])
        return self.tools2.apply_draft(dr.id, self.gate2.grant(dr.id, dr.sha256, "apply_" + dr.kind))

    def pull2(self):
        d = self.tools2.draft_restore()
        return self.apply2(d)

    def test_second_device_restores_and_is_in_sync(self):
        res = self.pull2()
        self.assertEqual(res["files_written"], 2)
        self.assertEqual(self.read("data/shared.txt", self.root2), b"v1")
        self.assertTrue(self.tools2.status()["in_sync"])
        self.assertEqual(self.tools2.draft_push(), {"nothing_to_push": True})

    def test_non_conflicting_changes_merge(self):
        self.pull2()
        self.write("data/laptop-only.txt", b"L")
        self.push()
        with open(os.path.join(self.root2, "data/pi-only.txt"), "wb") as f:
            f.write(b"P")
        d = self.tools2.draft_push()
        self.assertEqual(d["payload"]["mode"], "merge")
        res = self.apply2(d)
        self.assertTrue(res["remote_changes_not_applied_locally"])
        head, _ = self.engine.read_head()
        self.assertEqual(sorted(self.engine.load_manifest(head["snapshot_id"])["files"]),
                         ["data/keep.txt", "data/laptop-only.txt", "data/pi-only.txt", "data/shared.txt"])
        # pi did not pull laptop-only.txt yet: its next plan must NOT delete it from the remote
        self.assertEqual(self.tools2.draft_push(), {"nothing_to_push": True})
        self.pull2()
        self.assertEqual(self.read("data/laptop-only.txt", self.root2), b"L")
        self.assertTrue(self.tools2.status()["in_sync"])

    def test_conflict_blocks_push_until_a_strategy_is_chosen(self):
        self.pull2()
        self.write("data/shared.txt", b"laptop edit")
        self.push()
        with open(os.path.join(self.root2, "data/shared.txt"), "wb") as f:
            f.write(b"pi edit")
        with self.assertRaises(ConflictError) as cm:
            self.tools2.draft_push()
        self.assertEqual([c["path"] for c in cm.exception.conflicts], ["data/shared.txt"])
        self.assertEqual(cm.exception.conflicts[0]["kind"], "edit-vs-edit")
        d = self.tools2.draft_push("keep_both")
        self.apply2(d)
        head, _ = self.engine.read_head()
        files = self.engine.load_manifest(head["snapshot_id"])["files"]
        self.assertIn("data/shared.txt.conflict-pi", files)
        self.assertEqual(self.engine.fetch_chunk(files["data/shared.txt"]["chunks"][0]), b"laptop edit")
        self.assertEqual(self.engine.fetch_chunk(files["data/shared.txt.conflict-pi"]["chunks"][0]), b"pi edit")

    def test_keep_local_strategy(self):
        self.pull2()
        self.write("data/shared.txt", b"laptop edit")
        self.push()
        with open(os.path.join(self.root2, "data/shared.txt"), "wb") as f:
            f.write(b"pi edit")
        self.apply2(self.tools2.draft_push("keep_local"))
        head, _ = self.engine.read_head()
        e = self.engine.load_manifest(head["snapshot_id"])["files"]["data/shared.txt"]
        self.assertEqual(self.engine.fetch_chunk(e["chunks"][0]), b"pi edit")

    def test_remote_moved_after_draft_is_refused(self):
        self.pull2()
        with open(os.path.join(self.root2, "data/pi.txt"), "wb") as f:
            f.write(b"P")
        d = self.tools2.draft_push()
        self.write("data/l.txt", b"L")
        self.push()
        with self.assertRaises(ConflictError):
            self.apply2(d)

    def test_first_sync_of_a_new_device_with_existing_files_conflicts_instead_of_overwriting(self):
        with open(os.path.join(self.root2, "data/shared.txt"), "wb") as f:
            f.write(b"unrelated local file")
        with self.assertRaises(ConflictError):
            self.tools2.draft_push()

    def test_bad_strategy(self):
        with self.assertRaises(ValueError):
            self.tools2.draft_push("overwrite")
