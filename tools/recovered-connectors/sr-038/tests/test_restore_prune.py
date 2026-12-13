import os
import unittest

from tara_cloud import manifest as mf
from tara_cloud.errors import (ApprovalRequired, DraftStateError, IntegrityError, InvalidPath, NotFound, PathNotAllowed)
from tests.helpers import Env


class Base(Env):
    def setUp(self):
        self.setup_env()

    def versions(self, n, name="data/f.txt"):
        out = []
        for i in range(n):
            self.write(name, ("v%d-" % i).encode() * 10)
            out.append(self.push()["snapshot_id"])
            self.clock.advance(10)
        return out


class TestRestore(Base):
    def test_restore_to_extra_target_and_selection(self):
        from tara_cloud import CloudConfig
        extra = os.path.join(self.tmp, "restore-here")
        self.setup_env(restore_targets=[extra])
        self.write("data/a.txt", b"A")
        self.write("data/sub/b.txt", b"B")
        self.write("data/sub/c.txt", b"C")
        self.push()
        d = self.tools.draft_restore(target=extra, paths=["data/sub"])
        self.assertEqual(d["payload"]["create"], ["data/sub/b.txt", "data/sub/c.txt"])
        res = self.approve_apply(d)
        self.assertEqual(res["files_written"], 2)
        self.assertEqual(self.read("data/sub/b.txt", extra), b"B")
        self.assertFalse(os.path.exists(os.path.join(extra, "data/a.txt")))
        self.assertFalse(d["payload"]["full"])

    def test_restore_over_existing_data_is_a_draft_with_overwrite_list_and_trash(self):
        self.write("data/f.txt", b"v1")
        s1 = self.push()["snapshot_id"]
        self.write("data/f.txt", b"v2-newer")
        self.push()
        d = self.tools.draft_restore(snapshot_id=s1)
        self.assertEqual(d["payload"]["overwrite"], ["data/f.txt"])
        self.assertEqual(self.read("data/f.txt"), b"v2-newer")        # drafting changed nothing
        with self.assertRaises(ApprovalRequired):
            self.tools.apply_draft(d["draft_id"])
        self.assertEqual(self.read("data/f.txt"), b"v2-newer")
        res = self.approve_apply(d)
        self.assertEqual(res["files_replaced_into_trash"], 1)
        self.assertEqual(self.read("data/f.txt"), b"v1")
        trash_root = os.path.join(self.root, ".tara_cloud_trash")
        found = [os.path.join(dp, f) for dp, _, fs in os.walk(trash_root) for f in fs]
        self.assertEqual(len(found), 1)
        with open(found[0], "rb") as f:
            self.assertEqual(f.read(), b"v2-newer")

    def test_unchanged_files_are_not_rewritten(self):
        self.write("data/f.txt", b"same")
        self.push()
        self.assertEqual(self.tools.draft_restore(), {"nothing_to_restore": True, "unchanged": 1})

    def test_trash_is_never_scanned_or_pushed(self):
        self.write("data/f.txt", b"v1")
        self.push()
        os.makedirs(os.path.join(self.root, "data", ".tara_cloud_trash"))
        self.write("data/.tara_cloud_trash/x", b"junk")
        self.assertEqual(self.tools.draft_push(), {"nothing_to_push": True})

    def test_full_restore_of_head_into_sync_root_marks_in_sync(self):
        self.write("data/f.txt", b"v1")
        self.push()
        os.unlink(os.path.join(self.root, "data/f.txt"))
        self.approve_apply(self.tools.draft_restore())
        self.assertTrue(self.tools.status()["in_sync"])
        self.assertEqual(self.read("data/f.txt"), b"v1")

    def test_restore_target_must_be_allowed(self):
        self.write("data/f.txt", b"v1")
        self.push()
        for t in ("/etc", self.tmp, "relative"):
            with self.assertRaises(PathNotAllowed):
                self.tools.draft_restore(target=t)

    def test_bad_arguments(self):
        self.write("data/f.txt", b"v1")
        self.push()
        with self.assertRaises(ValueError):
            self.tools.draft_restore(snapshot_id="nothex")
        with self.assertRaises(ValueError):
            self.tools.draft_restore(paths="data")
        with self.assertRaises(InvalidPath):
            self.tools.draft_restore(paths=["../etc"])
        with self.assertRaises(NotFound):
            self.tools.draft_restore(paths=["data/ghost"])
        with self.assertRaises(NotFound):
            self.tools.draft_restore(snapshot_id="a" * 32)

    def test_no_snapshot_yet(self):
        with self.assertRaises(NotFound):
            self.tools.draft_restore()

    def test_file_appearing_after_draft_is_not_silently_overwritten(self):
        self.write("data/f.txt", b"v1")
        self.push()
        os.unlink(os.path.join(self.root, "data/f.txt"))
        d = self.tools.draft_restore()
        self.write("data/f.txt", b"precious new local work")
        with self.assertRaises(DraftStateError):
            self.approve_apply(d)
        self.assertEqual(self.read("data/f.txt"), b"precious new local work")

    def test_corrupt_remote_chunk_replaces_nothing(self):
        self.write("data/f.txt", b"v1")
        self.push()
        os.unlink(os.path.join(self.root, "data/f.txt"))
        d = self.tools.draft_restore()
        ckey = [k for k in self.backend._o if "/chunks/" in k][0]
        v = self.backend._o[ckey]
        bad = bytearray(v[0])
        bad[12] ^= 1
        self.backend._o[ckey] = (bytes(bad), v[1], v[2])
        with self.assertRaises(IntegrityError):
            self.approve_apply(d)
        self.assertFalse(os.path.exists(os.path.join(self.root, "data/f.txt")))
        self.assertEqual(os.listdir(os.path.join(self.root, "data")), [])

    def test_missing_chunk_is_reported(self):
        self.write("data/f.txt", b"v1")
        self.push()
        os.unlink(os.path.join(self.root, "data/f.txt"))
        d = self.tools.draft_restore()
        for k in [k for k in self.backend._o if "/chunks/" in k]:
            del self.backend._o[k]
        with self.assertRaises(NotFound):
            self.approve_apply(d)

    def test_chunk_swapped_for_another_chunks_valid_object_is_rejected(self):
        self.write("data/a", b"A" * 10)
        self.write("data/b", b"B" * 10)
        self.push()
        os.unlink(os.path.join(self.root, "data/a"))
        keys = sorted(k for k in self.backend._o if "/chunks/" in k)
        self.backend._o[keys[0]], self.backend._o[keys[1]] = self.backend._o[keys[1]], self.backend._o[keys[0]]
        d = self.tools.draft_restore()
        with self.assertRaises(IntegrityError):
            self.approve_apply(d)


class TestVerify(Base):
    def test_ok_missing_and_deep(self):
        self.write("data/f.txt", b"v1" * 100)
        self.push()
        self.assertTrue(self.tools.verify()["ok"])
        self.assertTrue(self.tools.verify(deep=True)["ok"])
        ckey = [k for k in self.backend._o if "/chunks/" in k][0]
        v = self.backend._o[ckey]
        bad = bytearray(v[0])
        bad[-2] ^= 1
        self.backend._o[ckey] = (bytes(bad), v[1], v[2])
        self.assertTrue(self.tools.verify()["ok"])                   # shallow: exists only
        r = self.tools.verify(deep=True)
        self.assertFalse(r["ok"])
        self.assertEqual(len(r["corrupt"]), 1)
        del self.backend._o[ckey]
        r = self.tools.verify()
        self.assertEqual((r["ok"], len(r["missing"])), (False, 1))

    def test_errors(self):
        with self.assertRaises(NotFound):
            self.tools.verify()
        with self.assertRaises(ValueError):
            self.tools.verify("zzz")

    def test_deep_verify_has_a_byte_budget(self):
        from tara_cloud.errors import LimitExceeded
        self.setup_env(max_verify_bytes=1)
        self.write("data/f.txt", b"v1")
        self.push()
        with self.assertRaises(LimitExceeded):
            self.tools.verify(deep=True)


class TestPrune(Base):
    def test_keeps_head_and_newest_and_collects_orphan_chunks_after_grace(self):
        ids = self.versions(4)
        self.assertEqual(self.tools.draft_prune()["payload"]["chunk_count"], 0)   # all chunks younger than grace? (grace 100)
        self.clock.advance(1000)
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["delete_snapshots"], ids[:2])
        self.assertEqual(sorted(d["payload"]["keep_snapshots"]), sorted(ids[2:]))
        self.assertEqual(d["payload"]["chunk_count"], 2)
        self.assertNotIn("chunk_keys", d["payload"])                    # not shown to the model, but covered by the hash
        self.assertEqual(len(self.backend.list("tara/manifests/", 10)[0]), 4)
        res = self.approve_apply(d)
        self.assertEqual((res["snapshots_deleted"], res["chunks_deleted"]), (2, 2))
        self.assertEqual(sorted(self.engine.snapshot_ids()), sorted(ids[2:]))
        self.assertTrue(self.tools.verify()["ok"])
        self.assertTrue(self.tools.verify(ids[2], deep=True)["ok"])
        order = [k for op, k in self.backend.log if op == "delete"]
        self.assertTrue("/manifests/" in order[0] and "/chunks/" in order[-1])

    def test_grace_period_protects_fresh_chunks(self):
        self.versions(4)
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["chunk_count"], 0)
        self.assertEqual(len(d["payload"]["delete_snapshots"]), 2)

    def test_shared_chunks_are_kept(self):
        self.write("data/f.txt", b"same")
        self.push()
        self.write("data/g.txt", b"g1")
        self.push()
        self.write("data/g.txt", b"g2")
        self.push()
        self.write("data/g.txt", b"g3")
        self.push()
        self.clock.advance(1000)
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["chunk_count"], 1)                # only g1's chunk is orphaned
        self.approve_apply(d)
        self.assertTrue(self.tools.verify()["ok"])

    def test_nothing_to_prune(self):
        self.versions(2)
        self.clock.advance(1000)
        self.assertEqual(self.tools.draft_prune(), {"nothing_to_prune": True})

    def test_keep_days_policy(self):
        self.setup_env(retention_keep_last=1, retention_keep_days=1)
        ids = self.versions(3)
        self.assertEqual(self.tools.draft_prune(), {"nothing_to_prune": True})
        self.clock.advance(3 * 86400)
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["delete_snapshots"], ids[:2])
        self.assertIn(ids[2], d["payload"]["keep_snapshots"])

    def test_last_synced_snapshot_is_always_kept(self):
        ids = self.versions(3)
        self.engine.state.update("tara", last_synced=ids[0])
        self.assertEqual(self.tools.draft_prune(), {"nothing_to_prune": True})
        self.engine.state.update("tara", last_synced=ids[1])
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["delete_snapshots"], [ids[0]])
        self.assertIn(ids[1], d["payload"]["keep_snapshots"])

    def test_unreadable_manifest_is_never_deleted_and_disables_chunk_gc(self):
        ids = self.versions(4)
        self.clock.advance(1000)
        key = "tara/manifests/" + ids[0]
        v = self.backend._o[key]
        self.backend._o[key] = (v[0][:-5] + b"xxxxx", v[1], v[2])
        self.engine._mcache.clear()
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["unreadable_manifests"], 1)
        self.assertFalse(d["payload"]["chunk_gc"])
        self.assertEqual(d["payload"]["chunk_count"], 0)
        self.assertNotIn(ids[0], d["payload"]["delete_snapshots"])

    def test_apply_never_deletes_more_than_was_approved(self):
        ids = self.versions(3)
        self.clock.advance(1000)
        d = self.tools.draft_prune()
        self.assertEqual(d["payload"]["delete_snapshots"], ids[:1])
        # state changes before apply: the snapshot becomes the last-synced one, so it must now be kept
        self.engine.state.update("tara", last_synced=ids[0])
        res = self.approve_apply(d)
        self.assertEqual(res["snapshots_deleted"], 0)
        self.assertGreaterEqual(res["skipped_because_state_changed"], 1)
        self.assertIn(ids[0], self.engine.snapshot_ids())

    def test_prune_needs_approval(self):
        self.versions(4)
        d = self.tools.draft_prune()
        with self.assertRaises(ApprovalRequired):
            self.tools.apply_draft(d["draft_id"], None)
        self.assertEqual([x for x in self.backend.log if x[0] == "delete"], [])


class TestDeleteSnapshot(Base):
    def test_delete_old_snapshot_but_not_head_or_last_synced(self):
        ids = self.versions(3)
        with self.assertRaises(PathNotAllowed):
            self.tools.draft_delete_snapshot(ids[2])
        self.engine.state.update("tara", last_synced=ids[1])
        with self.assertRaises(PathNotAllowed):
            self.tools.draft_delete_snapshot(ids[1])
        d = self.tools.draft_delete_snapshot(ids[0])
        self.assertIn(ids[0], self.engine.snapshot_ids())
        self.approve_apply(d)
        self.assertNotIn(ids[0], self.engine.snapshot_ids())

    def test_recheck_at_apply_time(self):
        ids = self.versions(3)
        d = self.tools.draft_delete_snapshot(ids[0])
        self.engine.state.update("tara", last_synced=ids[0])
        with self.assertRaises(PathNotAllowed):
            self.approve_apply(d)
        self.assertIn(ids[0], self.engine.snapshot_ids())

    def test_invalid_ids(self):
        with self.assertRaises(ValueError):
            self.tools.draft_delete_snapshot("../../x")
        self.versions(1)
        with self.assertRaises(NotFound):
            self.tools.draft_delete_snapshot("b" * 32)
