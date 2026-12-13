import os
import tempfile
import unittest

from tara_cloud import (LocalDirBackend, MemoryBackend, PUBLIC_CLOUD_STUBS, StubBackend, make_backend, CloudConfig)
from tara_cloud.backends import check_key
from tara_cloud.errors import (BackendDisabled, BackendError, NotFound, PreconditionFailed, ResponseTooLarge,
                               Unsupported)
from tests.helpers import Clock


class BackendContract:
    def make(self):
        raise NotImplementedError

    def setUp(self):
        self.b = self.make()

    def test_put_get_roundtrip(self):
        tok = self.b.put("ns/chunks/ab/abc", b"data")
        data, tok2 = self.b.get("ns/chunks/ab/abc", 100)
        self.assertEqual((data, tok2), (b"data", tok))

    def test_missing(self):
        with self.assertRaises(NotFound):
            self.b.get("ns/nothing", 10)
        self.assertFalse(self.b.exists("ns/nothing"))
        self.b.put("ns/x", b"1")
        self.assertTrue(self.b.exists("ns/x"))

    def test_size_cap(self):
        self.b.put("ns/big", b"x" * 50)
        with self.assertRaises(ResponseTooLarge):
            self.b.get("ns/big", 10)

    def test_if_none_match(self):
        self.b.put("ns/head", b"1", if_none_match=True)
        with self.assertRaises(PreconditionFailed):
            self.b.put("ns/head", b"2", if_none_match=True)
        self.assertEqual(self.b.get("ns/head", 10)[0], b"1")

    def test_if_match_cas(self):
        t1 = self.b.put("ns/head", b"1")
        t2 = self.b.put("ns/head", b"2", if_match=t1)
        with self.assertRaises(PreconditionFailed):
            self.b.put("ns/head", b"3", if_match=t1)
        self.assertEqual(self.b.get("ns/head", 10), (b"2", t2))
        with self.assertRaises(PreconditionFailed):
            self.b.put("ns/absent", b"3", if_match="whatever")

    def test_list_prefix_and_limit(self):
        for k in ("ns/chunks/aa/1", "ns/chunks/ab/2", "ns/chunks/ab/3", "ns/manifests/m1", "other/chunks/aa/9"):
            self.b.put(k, b"12345")
        items, trunc = self.b.list("ns/chunks/", 10)
        self.assertEqual([i.key for i in items], ["ns/chunks/aa/1", "ns/chunks/ab/2", "ns/chunks/ab/3"])
        self.assertFalse(trunc)
        self.assertEqual(items[0].size, 5)
        self.assertIsNotNone(items[0].mtime)
        items, trunc = self.b.list("ns/chunks/", 2)
        self.assertEqual((len(items), trunc), (2, True))
        self.assertEqual(self.b.list("nope/", 5), ([], False))

    def test_delete_is_idempotent(self):
        self.b.put("ns/x", b"1")
        self.b.delete("ns/x")
        self.b.delete("ns/x")
        self.assertFalse(self.b.exists("ns/x"))

    def test_bad_keys_refused(self):
        for k in ("", "/abs", "a/../b", "a//b", "A/b", "a/b/", "a b", "a\x00b", "x" * 400, None):
            with self.assertRaises(BackendError, msg=repr(k)):
                self.b.put(k, b"x")


class TestMemory(BackendContract, unittest.TestCase):
    def make(self):
        return MemoryBackend(Clock())


class TestLocalDir(BackendContract, unittest.TestCase):
    def make(self):
        self.d = tempfile.mkdtemp()
        self.addCleanup(lambda: __import__("shutil").rmtree(self.d, True))
        return LocalDirBackend(os.path.join(self.d, "store"))

    def test_files_are_private_and_no_temp_leftovers(self):
        self.b.put("ns/chunks/aa/1", b"data")
        p = os.path.join(self.b.root, "ns/chunks/aa/1")
        self.assertEqual(os.stat(p).st_mode & 0o777, 0o600)
        self.assertEqual(os.stat(self.b.root).st_mode & 0o777, 0o700)
        self.assertEqual([f for f in os.listdir(os.path.dirname(p)) if f.startswith(".tmp-")], [])
        self.assertEqual([i.key for i in self.b.list("", 10)[0]], ["ns/chunks/aa/1"])

    def test_symlinks_are_refused(self):
        self.b.put("ns/real", b"secret")
        outside = os.path.join(self.d, "outside.txt")
        with open(outside, "w") as f:
            f.write("outside")
        os.symlink(outside, os.path.join(self.b.root, "ns/link"))
        with self.assertRaises(BackendError):
            self.b.get("ns/link", 100)
        with self.assertRaises(BackendError):
            self.b.put("ns/link", b"overwrite")
        with open(outside) as f:
            self.assertEqual(f.read(), "outside")
        os.symlink(self.d, os.path.join(self.b.root, "dirlink"))
        with self.assertRaises(BackendError):
            self.b.put("dirlink/x", b"1")
        self.assertFalse(os.path.exists(os.path.join(self.d, "x")))
        self.assertEqual([i.key for i in self.b.list("", 10)[0]], ["ns/real"])

    def test_failed_write_leaves_old_value(self):
        self.b.put("ns/x", b"old")
        with self.assertRaises(TypeError):
            self.b.put("ns/x", "not bytes")
        self.assertEqual(self.b.get("ns/x", 10)[0], b"old")
        self.assertEqual([f for f in os.listdir(os.path.join(self.b.root, "ns")) if f.startswith(".tmp-")], [])


class TestStubsAndFactory(unittest.TestCase):
    def test_public_cloud_stubs_always_refuse(self):
        for name in PUBLIC_CLOUD_STUBS:
            b = make_backend(name)
            self.assertIsInstance(b, StubBackend)
            for call in (lambda: b.put("a/b", b"x"), lambda: b.get("a/b", 5), lambda: b.list("a/", 5),
                         lambda: b.delete("a/b"), lambda: b.exists("a/b")):
                with self.assertRaises(BackendDisabled):
                    call()
        self.assertEqual(set(PUBLIC_CLOUD_STUBS), {"gdrive", "dropbox", "onedrive", "aws-s3", "gcs", "azure-blob"})

    def test_factory(self):
        self.assertIsInstance(make_backend("memory"), MemoryBackend)
        with self.assertRaises(Unsupported):
            make_backend("ftp")
        with self.assertRaises(Unsupported):
            make_backend("webdav", None, url="http://pi.ts.net/dav")
        cfg = CloudConfig(allowed_hosts=["pi.ts.net"])
        self.assertEqual(make_backend("webdav", cfg, url="http://pi.ts.net/dav").name, "webdav")
        self.assertEqual(make_backend("s3", cfg, endpoint="http://pi.ts.net:9000", bucket="tara",
                                      credentials=lambda: ("a", "b")).name, "s3")
        from tara_cloud.errors import BackendNotAllowed
        with self.assertRaises(BackendNotAllowed):
            make_backend("webdav", cfg, url="http://other.ts.net/dav")
        with self.assertRaises(BackendNotAllowed):
            make_backend("s3", CloudConfig(allowed_hosts=["s3.amazonaws.com"]), endpoint="https://s3.amazonaws.com",
                         bucket="b", credentials=lambda: ("a", "b"))

    def test_check_key(self):
        self.assertEqual(check_key("ns/chunks/ab/" + "a" * 64), "ns/chunks/ab/" + "a" * 64)
