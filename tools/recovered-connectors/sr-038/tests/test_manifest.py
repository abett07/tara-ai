import json
import unittest

from tara_cloud import manifest as mf
from tara_cloud.errors import InvalidPath, ManifestError

H = lambda c: c * 64


def ent(sha="a", size=3, mode=0o644, chunks=None):
    return mf.make_entry(size, H(sha), mode, 100, chunks if chunks is not None else [H("1")])


def man(files=None, **kw):
    args = dict(namespace="tara", device="laptop", seq=1, parents=[], files=files if files is not None else {"a.txt": ent()},
                created=1000, key_check="abcd", chunk_size=65536)
    args.update(kw)
    return mf.new_manifest(**args)


class TestPaths(unittest.TestCase):
    def test_valid(self):
        for p in ("a", "a/b.txt", "dir/sub dir/f.md", "caf\u00e9/x".encode("ascii", "ignore").decode()):
            self.assertEqual(mf.validate_relpath(p), p)

    def test_invalid(self):
        for p in ("", "/abs", "a/../b", "..", ".", "a//b", "a/./b", "a\\b", "a\x00b", "a\nb", "x" * 600, None, 5, "a/"):
            with self.assertRaises(InvalidPath, msg=repr(p)):
                mf.validate_relpath(p)

    def test_snapshot_id(self):
        self.assertTrue(mf.valid_snapshot_id("a" * 32))
        for s in ("a" * 31, "A" * 32, "g" * 32, None, 5, "../" + "a" * 29):
            self.assertFalse(mf.valid_snapshot_id(s))


class TestEncodeDecode(unittest.TestCase):
    def test_roundtrip_is_canonical(self):
        m = man()
        data = mf.encode_manifest(m, 10000)
        self.assertEqual(mf.decode_manifest(data, 10000), m)
        self.assertEqual(data, mf.encode_manifest(json.loads(data), 10000))
        self.assertTrue(data.isascii())

    def test_size_caps(self):
        with self.assertRaises(ManifestError):
            mf.encode_manifest(man(), 50)
        with self.assertRaises(ManifestError):
            mf.decode_manifest(mf.encode_manifest(man(), 10000), 50)
        files = {"f%d" % i: ent() for i in range(5)}
        with self.assertRaises(ManifestError):
            mf.decode_manifest(mf.encode_manifest(man(files), 100000), 100000, max_files=3)

    def mutate(self, fn):
        m = json.loads(mf.encode_manifest(man(), 10000))
        fn(m)
        return mf.decode_manifest(json.dumps(m).encode(), 10000)

    def test_rejects_malformed(self):
        cases = [lambda m: m.update(format=2), lambda m: m.update(seq=0), lambda m: m.update(seq=True),
                 lambda m: m.update(parents=["x"]), lambda m: m.update(parents=["a" * 32] * 5),
                 lambda m: m.update(files=[]), lambda m: m.update(chunk_size=1),
                 lambda m: m["files"].update({"../x": ent()}), lambda m: m["files"]["a.txt"].update(sha="zz"),
                 lambda m: m["files"]["a.txt"].update(size=-1), lambda m: m["files"]["a.txt"].update(mode=0o7777),
                 lambda m: m["files"]["a.txt"].update(chunks=[]), lambda m: m["files"]["a.txt"].update(chunks=["x"]),
                 lambda m: m["files"]["a.txt"].update(extra=1), lambda m: m.pop("device"),
                 lambda m: m["files"]["a.txt"].update(size=65537)]
        for i, fn in enumerate(cases):
            with self.assertRaises(ManifestError, msg="case %d" % i):
                self.mutate(fn)

    def test_not_json(self):
        for raw in (b"", b"\xff\xfe", b"[]", b"null", b"{"):
            with self.assertRaises(ManifestError):
                mf.decode_manifest(raw, 1000)

    def test_empty_file_has_no_chunks(self):
        m = man({"e": ent(size=0, chunks=[])})
        self.assertEqual(mf.decode_manifest(mf.encode_manifest(m, 10000), 10000)["files"]["e"]["chunks"], [])


class TestDiffMerge(unittest.TestCase):
    def test_diff(self):
        old = {"a": ent("a"), "b": ent("b"), "c": ent("c")}
        new = {"a": ent("a"), "b": ent("x"), "d": ent("d")}
        self.assertEqual(mf.diff(old, new), {"added": ["d"], "modified": ["b"], "removed": ["c"]})
        self.assertEqual(mf.diff(None, None), {"added": [], "modified": [], "removed": []})

    def test_mtime_is_ignored_but_mode_is_not(self):
        a, b = ent(), ent()
        b["mtime"] = 999
        self.assertTrue(mf.same(a, b))
        self.assertFalse(mf.same(a, ent(mode=0o600)))
        self.assertTrue(mf.same(None, None))
        self.assertFalse(mf.same(a, None))

    def test_three_way_clean_cases(self):
        base = {"keep": ent("1"), "edit-l": ent("2"), "edit-r": ent("3"), "del-l": ent("4"), "del-r": ent("5")}
        local = {"keep": ent("1"), "edit-l": ent("L"), "edit-r": ent("3"), "del-r": ent("5"), "new-l": ent("n")}
        remote = {"keep": ent("1"), "edit-l": ent("2"), "edit-r": ent("R"), "del-l": ent("4"), "new-r": ent("m")}
        merged, conflicts = mf.three_way(base, local, remote)
        self.assertEqual(conflicts, [])
        self.assertEqual(sorted(merged), ["edit-l", "edit-r", "keep", "new-l", "new-r"])
        self.assertEqual(merged["edit-l"]["sha"], H("L"))
        self.assertEqual(merged["edit-r"]["sha"], H("R"))

    def test_same_change_both_sides_is_not_a_conflict(self):
        merged, conflicts = mf.three_way({"a": ent("1")}, {"a": ent("2")}, {"a": ent("2")})
        self.assertEqual((conflicts, merged["a"]["sha"]), ([], H("2")))
        merged, conflicts = mf.three_way({"a": ent("1")}, {}, {})
        self.assertEqual((merged, conflicts), ({}, []))

    def test_conflicts(self):
        base = {"a": ent("1"), "b": ent("1")}
        merged, conflicts = mf.three_way(base, {"a": ent("L"), "b": ent("1")}, {"a": ent("R")})
        self.assertEqual(conflicts[0]["kind"], "edit-vs-edit")
        merged, conflicts = mf.three_way(base, {"a": ent("L"), "b": ent("1")}, {"b": ent("1")})
        self.assertEqual([(c["path"], c["kind"]) for c in conflicts], [("a", "delete-vs-edit")])
        self.assertNotIn("a", merged)

    def test_no_base_means_differing_files_conflict(self):
        merged, conflicts = mf.three_way({}, {"a": ent("L"), "only-l": ent("x")}, {"a": ent("R")})
        self.assertEqual([c["path"] for c in conflicts], ["a"])
        self.assertIn("only-l", merged)

    def test_resolve_strategies(self):
        base = {"a": ent("1")}
        merged, conflicts = mf.three_way(base, {"a": ent("L")}, {"a": ent("R")})
        self.assertEqual(mf.resolve(merged, conflicts, "keep_local", "laptop")["a"]["sha"], H("L"))
        self.assertEqual(mf.resolve(merged, conflicts, "keep_remote", "laptop")["a"]["sha"], H("R"))
        both = mf.resolve(merged, conflicts, "keep_both", "laptop")
        self.assertEqual((both["a"]["sha"], both["a.conflict-laptop"]["sha"]), (H("R"), H("L")))
        with self.assertRaises(ManifestError):
            mf.resolve(merged, conflicts, "overwrite_everything", "laptop")

    def test_resolve_delete_cases_and_name_collisions(self):
        base = {"a": ent("1")}
        merged, conflicts = mf.three_way(base, {"a": ent("L")}, {})
        self.assertEqual(mf.resolve(merged, conflicts, "keep_remote", "d"), {})
        self.assertIn("a", mf.resolve(merged, conflicts, "keep_both", "d"))
        merged, conflicts = mf.three_way({"a": ent("1"), "a.conflict-d": ent("z")}, {"a": ent("L"), "a.conflict-d": ent("z")},
                                         {"a": ent("R"), "a.conflict-d": ent("z")})
        out = mf.resolve(merged, conflicts, "keep_both", "d")
        self.assertIn("a.conflict-d-2", out)
        self.assertEqual(out["a.conflict-d"]["sha"], H("z"))
