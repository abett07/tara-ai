import os
import unittest

from tara_cloud import CloudConfig
from tara_cloud import index
from tara_cloud.errors import ChangedDuringSync, IntegrityError, LimitExceeded, PathNotAllowed
from tests.helpers import Env, make_sealer


class TestScan(Env):
    def setUp(self):
        self.setup_env()

    def scan(self, **cfg):
        c = CloudConfig(**dict(dict(enabled=True, sync_root=self.root, sync_paths=["data"], chunk_size=64 << 10), **cfg))
        return index.scan(c, self.sealer)

    def test_scans_allow_listed_paths_only(self):
        self.write("data/a.txt", b"aaa")
        self.write("data/sub/b.txt", b"bbb")
        self.write("other/c.txt", b"ccc")
        files, skipped = self.scan()
        self.assertEqual(sorted(files), ["data/a.txt", "data/sub/b.txt"])
        self.assertEqual(files["data/a.txt"]["size"], 3)
        self.assertEqual(len(files["data/a.txt"]["chunks"]), 1)

    def test_nothing_allowed_means_error(self):
        with self.assertRaises(PathNotAllowed):
            self.scan(sync_paths=[])
        with self.assertRaises(PathNotAllowed):
            self.scan(sync_root=os.path.join(self.tmp, "nope"))

    def test_single_file_path_and_missing_path(self):
        self.write("one.txt", b"1")
        files, skipped = self.scan(sync_paths=["one.txt", "ghost"])
        self.assertEqual(list(files), ["one.txt"])
        self.assertIn(("ghost", "missing"), skipped)

    def test_secret_looking_files_are_excluded(self):
        for n in (".env", "id_rsa", "my_secret.txt", "tokens.key", ".git/config", "x.pem"):
            self.write("data/" + n, b"s")
        self.write("data/ok.txt", b"ok")
        files, skipped = self.scan()
        self.assertEqual(list(files), ["data/ok.txt"])
        self.assertGreaterEqual(len(skipped), 6)

    def test_symlinks_are_never_followed(self):
        self.write("data/real.txt", b"r")
        outside = os.path.join(self.tmp, "outside.txt")
        with open(outside, "wb") as f:
            f.write(b"outside")
        os.symlink(outside, os.path.join(self.root, "data", "link.txt"))
        os.symlink(self.tmp, os.path.join(self.root, "data", "dirlink"))
        os.symlink(self.tmp, os.path.join(self.root, "linkroot"))
        files, skipped = self.scan(sync_paths=["data", "linkroot"])
        self.assertEqual(list(files), ["data/real.txt"])
        reasons = dict(skipped)
        self.assertEqual(reasons["data/link.txt"], "not a regular file")
        self.assertEqual(reasons["data/dirlink"], "symlink")
        self.assertEqual(reasons["linkroot"], "symlink")

    def test_non_regular_files_skipped(self):
        os.mkfifo(os.path.join(self.root, "data", "fifo"))
        files, skipped = self.scan()
        self.assertEqual((files, skipped), ({}, [("data/fifo", "not a regular file")]))

    def test_limits(self):
        for i in range(3):
            self.write("data/f%d" % i, b"x" * 10)
        with self.assertRaises(LimitExceeded):
            self.scan(max_files=2)
        with self.assertRaises(LimitExceeded):
            self.scan(max_total_bytes=25)
        self.write("data/huge", b"x" * 2000)
        files, skipped = self.scan(max_file_bytes=1000)
        self.assertIn(("data/huge", "too large"), skipped)
        self.assertNotIn("data/huge", files)

    def test_chunking_and_digest_are_stable_and_keyed(self):
        self.write("data/big.bin", os.urandom(100000))
        a, _ = self.scan()
        b, _ = self.scan()
        self.assertEqual(a, b)
        self.assertEqual(len(a["data/big.bin"]["chunks"]), 2)
        files, _ = index.scan(CloudConfig(enabled=True, sync_root=self.root, sync_paths=["data"], chunk_size=64 << 10),
                              make_sealer("A" * 43))
        self.assertNotEqual(files["data/big.bin"]["sha"], a["data/big.bin"]["sha"])

    def test_empty_file(self):
        self.write("data/empty", b"")
        files, _ = self.scan()
        self.assertEqual(files["data/empty"]["chunks"], [])

    def test_mode_is_recorded(self):
        self.write("data/x.sh", b"#!/bin/sh", mode=0o750)
        self.assertEqual(self.scan()[0]["data/x.sh"]["mode"], 0o750)

    def test_iter_chunks_detects_change(self):
        p = self.write("data/f", b"x" * 100)
        with self.assertRaises(ChangedDuringSync):
            list(index.iter_chunks(p, 64 << 10, 50))
        with self.assertRaises(ChangedDuringSync):
            list(index.iter_chunks(p, 64 << 10, 200))
        with self.assertRaises(ChangedDuringSync):
            list(index.iter_chunks(os.path.join(self.root, "data", "gone"), 10, 1))


class TestRestoreWrites(Env):
    def setUp(self):
        self.setup_env()
        self.target = os.path.realpath(self.root)
        self.trash = os.path.join(self.target, index.TRASH, "t1")

    def entry(self, data):
        fh = self.sealer.new_hasher(b"file")
        fh.update(data)
        from tara_cloud.manifest import make_entry
        return make_entry(len(data), fh.hexdigest(), 0o640, 0, [])

    def test_resolve_target(self):
        c = CloudConfig(sync_root=self.root, restore_targets=[os.path.join(self.tmp, "extra")])
        self.assertEqual(index.resolve_target(c, self.root), os.path.realpath(self.root))
        self.assertTrue(index.resolve_target(c, self.root + "/data/sub").endswith("data/sub"))
        self.assertTrue(index.resolve_target(c, os.path.join(self.tmp, "extra", "x")))
        for bad in ("/etc", "/", self.tmp, "relative", self.root + "/../x", None):
            with self.assertRaises(PathNotAllowed, msg=str(bad)):
                index.resolve_target(c, bad)

    def test_resolve_target_through_symlink_escape(self):
        os.symlink("/etc", os.path.join(self.root, "evil"))
        with self.assertRaises(PathNotAllowed):
            index.resolve_target(CloudConfig(sync_root=self.root), os.path.join(self.root, "evil"))

    def test_atomic_write_creates_dirs_and_mode(self):
        e = self.entry(b"hello")
        self.assertFalse(index.write_restored(self.target, "data/new/dir/f.txt", e, iter([b"hel", b"lo"]), self.sealer, self.trash))
        p = os.path.join(self.target, "data/new/dir/f.txt")
        self.assertEqual(self.read("data/new/dir/f.txt"), b"hello")
        self.assertEqual(os.stat(p).st_mode & 0o777, 0o640)
        self.assertEqual([f for f in os.listdir(os.path.dirname(p)) if f.startswith(".tara-restore-")], [])

    def test_overwrite_moves_old_file_to_trash(self):
        self.write("data/f.txt", b"old")
        self.assertTrue(index.write_restored(self.target, "data/f.txt", self.entry(b"new"), iter([b"new"]), self.sealer, self.trash))
        self.assertEqual(self.read("data/f.txt"), b"new")
        self.assertEqual(self.read("data/f.txt", self.trash), b"old")

    def test_bad_digest_changes_nothing(self):
        self.write("data/f.txt", b"old")
        for chunks in ([b"tampered"], [b"ne"], [b"newer-than-expected"]):
            with self.assertRaises(IntegrityError):
                index.write_restored(self.target, "data/f.txt", self.entry(b"new"), iter(chunks), self.sealer, self.trash)
        self.assertEqual(self.read("data/f.txt"), b"old")
        self.assertEqual(os.listdir(os.path.join(self.root, "data")), ["f.txt"])
        self.assertFalse(os.path.exists(self.trash))

    def test_exception_midstream_cleans_temp(self):
        def gen():
            yield b"ne"
            raise RuntimeError("network died")
        with self.assertRaises(RuntimeError):
            index.write_restored(self.target, "data/g.txt", self.entry(b"new"), gen(), self.sealer, self.trash)
        self.assertEqual(os.listdir(os.path.join(self.root, "data")), [])

    def test_symlink_destinations_and_parents_refused(self):
        outside = os.path.join(self.tmp, "outside")
        os.makedirs(outside)
        os.symlink(outside, os.path.join(self.root, "data", "d"))
        os.symlink(os.path.join(outside, "target.txt"), os.path.join(self.root, "data", "l.txt"))
        e = self.entry(b"x")
        for rel in ("data/d/f.txt", "data/l.txt"):
            with self.assertRaises(PathNotAllowed):
                index.write_restored(self.target, rel, e, iter([b"x"]), self.sealer, self.trash)
        self.assertEqual(os.listdir(outside), [])
        os.makedirs(os.path.join(self.root, "data", "adir"))
        with self.assertRaises(PathNotAllowed):
            index.write_restored(self.target, "data/adir", e, iter([b"x"]), self.sealer, self.trash)

    def test_traversal_names_refused(self):
        from tara_cloud.errors import InvalidPath
        for rel in ("../x", "data/../../x", "/etc/passwd"):
            with self.assertRaises(InvalidPath):
                index.safe_dest(self.target, rel)

    def test_file_digest(self):
        p = self.write("data/f", b"abc")
        self.assertEqual(index.file_digest(p, self.sealer, 10), self.entry(b"abc")["sha"])
        self.assertIsNone(index.file_digest(os.path.join(self.root, "nope"), self.sealer, 10))
        self.assertIsNone(index.file_digest(os.path.join(self.root, "data"), self.sealer, 10))
