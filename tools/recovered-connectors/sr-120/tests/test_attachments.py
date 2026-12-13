import base64
import os
import stat
import tempfile
import unittest

from tests.helpers import ATT, MID, gerr, jr, make
from tara_outlook import AttachmentRefused, InvalidResponse
from tara_outlook.mail_tools import safe_filename

FILE = "#microsoft.graph.fileAttachment"


def att(size=5, name="report.pdf", kind=FILE, content=b"hello", **kw):
    a = {"@odata.type": kind, "id": ATT, "name": name, "contentType": "application/pdf", "size": size, "isInline": False}
    if content is not None:
        a["contentBytes"] = base64.b64encode(content).decode()
    a.update(kw)
    return a


class Meta(unittest.TestCase):
    def test_list_metadata_only(self):
        o, tr, _ = make([jr({"value": [att(name="invoice.exe"), att(name="a.txt", kind="#microsoft.graph.itemAttachment")]})])
        r = o.mail.mail_list_attachments(MID)
        self.assertTrue(r["untrusted"])
        self.assertTrue(r["attachments"][0]["risky_type"])
        self.assertEqual(r["attachments"][0]["kind"], "file")
        self.assertEqual(r["attachments"][1]["kind"], "item")
        self.assertNotIn("contentBytes", str(r))
        self.assertIn("id", tr.last["url"])


class Download(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.dir = self.tmp.name

    def test_refused_without_download_dir_no_request(self):
        o, tr, _ = make()
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(tr.calls, [])

    def test_refused_when_dir_missing_or_symlink(self):
        o, tr, _ = make(download_dir=os.path.join(self.dir, "nope"))
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)
        real = os.path.join(self.dir, "real")
        os.mkdir(real)
        link = os.path.join(self.dir, "link")
        os.symlink(real, link)
        o, tr, _ = make(download_dir=link)
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(tr.calls, [])

    def test_download_ok(self):
        o, tr, _ = make([jr(att(content=None)), jr(att())], download_dir=self.dir)
        r = o.mail.mail_download_attachment(MID, ATT)
        self.assertTrue(r["untrusted"])
        self.assertEqual(r["size"], 5)
        with open(r["path"], "rb") as fh:
            self.assertEqual(fh.read(), b"hello")
        self.assertEqual(stat.S_IMODE(os.stat(r["path"]).st_mode), 0o600)
        self.assertTrue(r["path"].startswith(self.dir))
        self.assertEqual(len(r["sha256"]), 64)
        self.assertFalse(r["risky_type"])
        self.assertNotIn("contentBytes", tr.calls[0]["url"])
        self.assertIn("size", tr.calls[0]["url"])             # metadata first: $select without contentBytes

    def test_size_checked_from_metadata_before_content(self):
        o, tr, _ = make([jr(att(size=10_000, content=None))], download_dir=self.dir, max_attachment_bytes=1000)
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(len(tr.calls), 1)                    # content was never requested
        self.assertEqual(os.listdir(self.dir), [])

    def test_response_cap_passed_to_transport(self):
        o, tr, _ = make([jr(att(content=None)), jr(att())], download_dir=self.dir, max_attachment_bytes=3000)
        o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(tr.calls[1]["max_bytes"], 3000 * 4 // 3 + 16384)

    def test_lying_metadata_refused(self):
        o, tr, _ = make([jr(att(size=5, content=None)), jr(att(content=b"x" * 50))], download_dir=self.dir)
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(os.listdir(self.dir), [])

    def test_unknown_size_refused(self):
        o, tr, _ = make([jr(att(size=None, content=None))], download_dir=self.dir)
        with self.assertRaises(AttachmentRefused):
            o.mail.mail_download_attachment(MID, ATT)

    def test_item_and_reference_attachments_refused(self):
        for kind in ("#microsoft.graph.itemAttachment", "#microsoft.graph.referenceAttachment", None):
            o, tr, _ = make([jr(att(content=None)), jr(att(kind=kind or "weird"))], download_dir=self.dir)
            with self.subTest(kind=kind), self.assertRaises(AttachmentRefused):
                o.mail.mail_download_attachment(MID, ATT)

    def test_bad_base64_and_missing_content(self):
        o, tr, _ = make([jr(att(content=None)), jr(att(contentBytes="!!!not base64"))], download_dir=self.dir)
        with self.assertRaises(InvalidResponse):
            o.mail.mail_download_attachment(MID, ATT)
        o, tr, _ = make([jr(att(content=None)), jr(att(content=None))], download_dir=self.dir)
        with self.assertRaises(InvalidResponse):
            o.mail.mail_download_attachment(MID, ATT)

    def test_never_overwrites(self):
        for i in range(2):
            o, tr, _s = make([jr(att(content=None)), jr(att())], download_dir=self.dir)
            if i == 0:
                o.mail.mail_download_attachment(MID, ATT)
            else:
                with self.assertRaises(AttachmentRefused):
                    o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(len(os.listdir(self.dir)), 1)

    def test_filename_sanitised(self):
        d = "0123456789abcdef"
        for name in ("../../etc/passwd", "..\\..\\win.ini", "/abs/path.txt", ".bashrc", "a b;c|d.txt", "", None, "x" * 500,
                     "\u202efdp.exe", "nul\x00.txt"):
            with self.subTest(name=name):
                f = safe_filename(name, d)
                self.assertEqual(os.path.basename(f), f)
                self.assertTrue(f.startswith("01234567_"))
                self.assertLessEqual(len(f), 120)
                self.assertRegex(f, r"^[A-Za-z0-9._-]+$")
                self.assertNotIn("..", f)

    def test_ids_validated(self):
        o, tr, _ = make(download_dir=self.dir)
        with self.assertRaises(ValueError):
            o.mail.mail_download_attachment(MID, "../x")
        self.assertEqual(tr.calls, [])

    def test_download_does_not_need_writes_enabled(self):
        # reading + saving locally is not an Outlook write; Outlook itself is never changed
        o, tr, _ = make([jr(att(content=None)), jr(att())], download_dir=self.dir, writes=False)
        o.mail.mail_download_attachment(MID, ATT)
        self.assertTrue(all(c["method"] == "GET" for c in tr.calls))

    def test_api_error_propagates(self):
        o, tr, _ = make([gerr(404, "gone", "ErrorItemNotFound")], download_dir=self.dir)
        with self.assertRaises(Exception) as cm:
            o.mail.mail_download_attachment(MID, ATT)
        self.assertEqual(cm.exception.code, "not_found")


if __name__ == "__main__":
    unittest.main()
