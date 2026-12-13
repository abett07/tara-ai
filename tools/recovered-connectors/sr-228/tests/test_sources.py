import json
import os
import socket
import unittest
from unittest import mock

from tara_granola import CacheReader, ExportImporter, GranolaConfig, RemoteApiAdapter
from tara_granola.errors import AdapterError, FeatureDisabled, LimitExceeded, NotFound
from tara_granola.sources import build_source
from tests.helpers import CACHE, JS, MD, Base, slurp


class ExportTests(Base):
    def src(self, **kw):
        return ExportImporter(GranolaConfig(enabled=True, import_dirs=(self.exp,), **kw))

    def test_lists_md_and_json_newest_first(self):
        self.write("a.md", MD)
        self.write("sub/b.json", JS)
        rows = self.src().list_meetings()
        self.assertEqual([r["ref"] for r in rows], ["d0/sub/b.json", "d0/a.md"])
        self.assertTrue(rows[0]["has_transcript"] and rows[0]["has_notes"])

    def test_get_by_ref(self):
        self.write("a.md", MD)
        self.assertEqual(self.src().get_meeting("d0/a.md")["title"], "Weekly Sync")

    def test_unknown_ref(self):
        with self.assertRaises(NotFound):
            self.src().get_meeting("d0/none.md")

    def test_traversal_ref_is_never_a_path(self):
        self.write("a.md", MD)
        for ref in ("../a.md", "/etc/passwd", "d0/../../etc/passwd"):
            with self.assertRaises(NotFound):
                self.src().get_meeting(ref)

    def test_symlinked_file_skipped(self):
        outside = self.write("secret.md", "# S\nbody", d=os.path.join(self.tmp, "outside"))
        os.symlink(outside, os.path.join(self.exp, "link.md"))
        self.assertEqual(self.src().list_meetings(), [])

    def test_symlinked_dir_not_followed(self):
        self.write("x.md", MD, d=os.path.join(self.tmp, "outside"))
        os.symlink(os.path.join(self.tmp, "outside"), os.path.join(self.exp, "dirlink"))
        self.assertEqual(self.src().list_meetings(), [])

    def test_symlinked_import_dir_is_resolved(self):
        self.write("x.md", MD, d=os.path.join(self.tmp, "real"))
        os.symlink(os.path.join(self.tmp, "real"), os.path.join(self.tmp, "alias"))
        s = ExportImporter(GranolaConfig(enabled=True, import_dirs=(os.path.join(self.tmp, "alias"),)))
        self.assertEqual(len(s.list_meetings()), 1)

    def test_oversize_and_bad_files_skipped(self):
        self.write("big.md", "# Big\n" + "x" * 500)
        self.write("bad.json", "{")
        self.write("ok.md", MD)
        s = self.src(max_file_bytes=len(MD) + 10)
        self.assertEqual([r["ref"] for r in s.list_meetings()], ["d0/ok.md"])
        self.assertEqual(s.skipped, 2)

    def test_other_extensions_ignored(self):
        self.write("a.exe", "x")
        self.write("a.pdf", "x")
        self.assertEqual(self.src().list_meetings(), [])

    def test_multi_meeting_json_refs(self):
        self.write("m.json", json.dumps([{"title": "A"}, {"title": "B"}]))
        self.assertEqual(sorted(r["ref"] for r in self.src().list_meetings()), ["d0/m.json#0", "d0/m.json#1"])

    def test_cap_on_meetings(self):
        for i in range(4):
            self.write("f%d.md" % i, MD)
        with self.assertRaises(LimitExceeded):
            self.src(max_source_meetings=3).list_meetings()

    def test_pagination(self):
        for i in range(5):
            self.write("f%d.md" % i, MD)
        self.assertEqual(len(self.src().list_meetings(limit=2, offset=1)), 2)

    def test_missing_dir_is_empty(self):
        s = ExportImporter(GranolaConfig(enabled=True, import_dirs=(os.path.join(self.tmp, "nope"),)))
        self.assertEqual(s.list_meetings(), [])

    def test_export_files_not_modified(self):
        p = self.write("a.md", MD)
        before = (os.stat(p).st_mtime_ns, slurp(p))
        self.src().list_meetings()
        self.assertEqual((os.stat(p).st_mtime_ns, slurp(p)), before)
        self.assertEqual(sorted(os.listdir(self.exp)), ["a.md"])


class CacheTests(Base):
    def src(self, text=CACHE, name="cache.json", **kw):
        p = self.write(name, text, d=self.tmp)
        return CacheReader(GranolaConfig(enabled=True, source="cache", cache_path=p, **kw)), p

    def test_reads_documents_and_transcripts(self):
        s, _ = self.src()
        rows = s.list_meetings()
        self.assertEqual([r["ref"] for r in rows], ["cache/doc1"])
        m = s.get_meeting("cache/doc1")
        self.assertEqual((m["title"], m["participants"]), ("Cache Meeting", ["Eve"]))
        self.assertEqual([t["speaker"] for t in m["turns"]], ["Them", "Me"])
        self.assertEqual([t["start"] for t in m["turns"]], [0, 8])

    def test_marked_unverified(self):
        s, _ = self.src()
        self.assertFalse(s.verified)
        self.assertIn("cache-format-unverified", s.get_meeting("cache/doc1")["warnings"])

    def test_no_other_cache_fields_leak(self):
        s, _ = self.src()
        blob = json.dumps(s.get_meeting("cache/doc1")) + json.dumps(s.list_meetings())
        self.assertNotIn("FAKE-secret-token", blob)
        self.assertNotIn("access_token", blob)

    def test_read_only(self):
        s, p = self.src()
        before = (os.stat(p).st_mtime_ns, slurp(p), sorted(os.listdir(self.tmp)))
        s.list_meetings()
        self.assertEqual((os.stat(p).st_mtime_ns, slurp(p), sorted(os.listdir(self.tmp))), before)

    def test_alt_layouts(self):
        for obj in ({"state": {"documents": [{"id": "z", "title": "Z"}]}}, {"documents": {"z": {"title": "Z"}}},
                    {"cache": json.dumps({"state": {"documents": {"z": {"title": "Z"}}}})}):
            s, _ = self.src(json.dumps(obj), name="c%d.json" % len(json.dumps(obj)))
            self.assertEqual(s.list_meetings()[0]["title"], "Z")

    def test_unrecognised_layout(self):
        s, _ = self.src(json.dumps({"hello": "world"}))
        with self.assertRaises(AdapterError):
            s.list_meetings()

    def test_not_json_and_sqlite(self):
        for text in ("not json", "SQLite format 3\x00abc"):
            s, _ = self.src(text, name="c%d.db" % len(text))
            with self.assertRaises(AdapterError):
                s.list_meetings()

    def test_missing_unset_directory(self):
        with self.assertRaises(AdapterError):
            CacheReader(GranolaConfig(enabled=True, source="cache")).list_meetings()
        with self.assertRaises(AdapterError):
            CacheReader(GranolaConfig(enabled=True, source="cache", cache_path=os.path.join(self.tmp, "nope"))).list_meetings()
        with self.assertRaises(AdapterError):
            CacheReader(GranolaConfig(enabled=True, source="cache", cache_path=self.tmp)).list_meetings()

    def test_size_cap(self):
        s, _ = self.src(max_cache_bytes=50)
        with self.assertRaises(LimitExceeded):
            s.list_meetings()


class ApiStubTests(unittest.TestCase):
    def test_everything_raises_feature_disabled(self):
        a = RemoteApiAdapter(GranolaConfig(enabled=True, source="api"))
        for call in (a.meetings, a.list_meetings, lambda: a.get_meeting("x")):
            with self.assertRaises(FeatureDisabled):
                call()

    def test_no_network_even_if_tried(self):
        with mock.patch.object(socket.socket, "connect", side_effect=AssertionError("network used")):
            with self.assertRaises(FeatureDisabled):
                RemoteApiAdapter(GranolaConfig(source="api")).list_meetings()

    def test_factory(self):
        for name, cls in (("export", ExportImporter), ("cache", CacheReader), ("api", RemoteApiAdapter)):
            self.assertIsInstance(build_source(GranolaConfig(source=name)), cls)

    def test_adapters_do_not_claim_verified(self):
        self.assertFalse(any(c.verified for c in (ExportImporter, CacheReader, RemoteApiAdapter)))


if __name__ == "__main__":
    unittest.main()
