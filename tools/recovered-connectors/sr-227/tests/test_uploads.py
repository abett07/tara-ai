import os
import tempfile
import unittest

from tests.helpers import ALL_SCOPES, make  # noqa: F401
from tara_vanta import UploadRefused, VantaConfig
from tara_vanta.uploads import read_upload

PDF = b"%PDF-1.4 fake evidence bytes"


class Uploads(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.dir = os.path.realpath(self.tmp.name)
        self.addCleanup(self.tmp.cleanup)
        self.cfg = VantaConfig(enabled=True, upload_dirs=[self.dir])

    def write(self, name, data=PDF, sub=None):
        d = self.dir if sub is None else os.path.join(self.dir, sub)
        os.makedirs(d, exist_ok=True)
        p = os.path.join(d, name)
        with open(p, "wb") as fh:
            fh.write(data)
        return p

    def refused(self, path, cfg=None):
        with self.assertRaises(UploadRefused):
            read_upload(cfg or self.cfg, path)

    def test_ok(self):
        info, data = read_upload(self.cfg, self.write("report.pdf"))
        self.assertEqual(data, PDF)
        self.assertEqual((info["file_name"], info["size"], info["content_type"]), ("report.pdf", len(PDF), "application/pdf"))
        self.assertEqual(len(info["sha256"]), 64)

    def test_subdirectory_ok(self):
        read_upload(self.cfg, self.write("a.txt", b"x", sub="q4"))

    def test_empty_allow_list_refuses_everything(self):
        self.refused(self.write("a.pdf"), VantaConfig(enabled=True))

    def test_outside_allow_list(self):
        with tempfile.TemporaryDirectory() as other:
            p = os.path.join(os.path.realpath(other), "a.pdf")
            with open(p, "wb") as fh:
                fh.write(PDF)
            self.refused(p)

    def test_sibling_prefix_directory_not_allowed(self):
        sib = self.dir + "-evil"
        os.makedirs(sib)
        self.addCleanup(lambda: __import__("shutil").rmtree(sib, ignore_errors=True))
        p = os.path.join(sib, "a.pdf")
        with open(p, "wb") as fh:
            fh.write(PDF)
        self.refused(p)

    def test_dotdot_path_refused(self):
        self.write("a.pdf")
        self.refused(self.dir + "/sub/../a.pdf")

    def test_relative_and_odd_paths(self):
        for p in ("a.pdf", "", None, 5, self.dir + "/a\x00.pdf"):
            self.refused(p)

    def test_the_directory_itself(self):
        self.refused(self.dir)

    def test_symlink_file_refused(self):
        target = self.write("real.pdf")
        link = os.path.join(self.dir, "link.pdf")
        os.symlink(target, link)
        self.refused(link)

    def test_symlink_to_outside_file_refused(self):
        with tempfile.TemporaryDirectory() as other:
            t = os.path.join(os.path.realpath(other), "secret.pdf")
            with open(t, "wb") as fh:
                fh.write(PDF)
            link = os.path.join(self.dir, "link.pdf")
            os.symlink(t, link)
            self.refused(link)

    def test_symlinked_directory_refused(self):
        with tempfile.TemporaryDirectory() as other:
            t = os.path.join(os.path.realpath(other), "a.pdf")
            with open(t, "wb") as fh:
                fh.write(PDF)
            os.symlink(os.path.realpath(other), os.path.join(self.dir, "d"))
            self.refused(os.path.join(self.dir, "d", "a.pdf"))

    def test_extensions(self):
        for name in ("a.exe", "a.sh", "a.py", "a.pem", "a.key", "a", "a.pdf.exe", "a.zip", "a.html", "a.svg"):
            self.refused(self.write(name))

    def test_hidden_and_odd_names(self):
        for name in (".env.txt", ".hidden.pdf", "a;b.pdf", "a$b.pdf", "-rf.pdf", " a.pdf"):
            self.refused(self.write(name))

    def test_extension_case_insensitive(self):
        read_upload(self.cfg, self.write("A.PDF"))

    def test_empty_file(self):
        self.refused(self.write("a.pdf", b""))

    def test_too_large(self):
        cfg = VantaConfig(enabled=True, upload_dirs=[self.dir], max_upload_bytes=10)
        self.refused(self.write("a.pdf", b"x" * 11), cfg)
        read_upload(cfg, self.write("b.pdf", b"x" * 10))

    def test_missing_file(self):
        self.refused(os.path.join(self.dir, "none.pdf"))

    def test_directory_named_like_file(self):
        os.makedirs(os.path.join(self.dir, "d.pdf"))
        self.refused(os.path.join(self.dir, "d.pdf"))

    def test_fifo_refused(self):
        if not hasattr(os, "mkfifo"):
            self.skipTest("no fifo")
        p = os.path.join(self.dir, "f.pdf")
        os.mkfifo(p)
        self.refused(p)

    def test_error_messages_do_not_leak_paths(self):
        try:
            read_upload(self.cfg, os.path.join(self.dir, "none.pdf"))
        except UploadRefused as e:
            self.assertNotIn(self.dir, str(e))


if __name__ == "__main__":
    unittest.main()
