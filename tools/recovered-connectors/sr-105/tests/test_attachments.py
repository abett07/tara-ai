import os
import stat
import unittest
from unittest import mock

from tests.helpers import Base, make, mk
from tara_agentmail import AttachmentRefused, NotFound, ParseError, MessageTooLarge

ATT = [("report.pdf", "application/pdf", b"%PDF-1.4 fake"), ("../../x.sh", "application/x-sh", b"#!/bin/sh\necho hi\n")]


class Save(Base, unittest.TestCase):
    def setUp(self):
        self.dir = os.path.join(self.tmp(), "dl")
        self.am, self.imap, *_ = self.mkam({1: mk(attachments=ATT, mid="<a@example.test>")}, download_dir=self.dir)

    def test_refused_when_not_configured(self):
        am, *_ = self.mkam({1: mk(attachments=ATT)})
        with self.assertRaises(AttachmentRefused):
            am.mail.mail_save_attachment(1, 7, 0)

    def test_saved_inert_0600_att_suffix(self):
        r = self.am.mail.mail_save_attachment(1, 7, 0)
        s = r["saved"]
        self.assertTrue(s["filename"].endswith("_report.pdf.att"))
        self.assertEqual(stat.S_IMODE(os.stat(s["path"]).st_mode), 0o600)
        self.assertEqual(s["size"], len(ATT[0][2]))
        self.assertFalse(os.access(s["path"], os.X_OK))
        self.assertTrue(r["untrusted"])
        self.assertIn("not opened", r["note"])

    def test_directory_created_0700(self):
        self.am.mail.mail_save_attachment(1, 7, 0)
        self.assertEqual(stat.S_IMODE(os.stat(self.dir).st_mode), 0o700)

    def test_content_matches_without_being_executed(self):
        s = self.am.mail.mail_save_attachment(1, 7, 1)["saved"]
        with open(s["path"], "rb") as fh:
            self.assertEqual(fh.read(), ATT[1][2])
        self.assertEqual(os.path.dirname(os.path.abspath(s["path"])), os.path.abspath(self.dir))
        self.assertNotIn("..", s["filename"])

    def test_same_attachment_twice_is_idempotent(self):
        a = self.am.mail.mail_save_attachment(1, 7, 0)["saved"]
        b = self.am.mail.mail_save_attachment(1, 7, 0)["saved"]
        self.assertEqual((a["already_saved"], b["already_saved"], a["filename"]), (False, True, b["filename"]))
        self.assertEqual(len(os.listdir(self.dir)), 1)

    def test_file_cap(self):
        am, *_ = self.mkam({1: mk(attachments=ATT)}, download_dir=self.dir, download_dir_max_files=1)
        am.mail.mail_save_attachment(1, 7, 0)
        with self.assertRaises(AttachmentRefused):
            am.mail.mail_save_attachment(1, 7, 1)

    def test_byte_cap(self):
        am, *_ = self.mkam({1: mk(attachments=ATT)}, download_dir=self.dir, download_dir_max_bytes=20)
        am.mail.mail_save_attachment(1, 7, 0)
        with self.assertRaises(AttachmentRefused):
            am.mail.mail_save_attachment(1, 7, 1)

    def test_per_attachment_size_cap(self):
        am, *_ = self.mkam({1: mk(attachments=[("b.bin", "application/octet-stream", b"x" * 500)])}, download_dir=self.dir,
                           max_attachment_bytes=100)
        with self.assertRaises(MessageTooLarge):
            am.mail.mail_save_attachment(1, 7, 0)
        self.assertFalse(os.path.exists(self.dir) and os.listdir(self.dir))

    def test_symlink_directory_refused(self):
        real = os.path.join(self.tmp(), "real")
        os.mkdir(real)
        link = os.path.join(self.tmp(), "link")
        os.symlink(real, link)
        am, *_ = self.mkam({1: mk(attachments=ATT)}, download_dir=link)
        with self.assertRaises(AttachmentRefused):
            am.mail.mail_save_attachment(1, 7, 0)

    def test_pre_existing_symlink_target_not_followed(self):
        s = self.am.mail.mail_save_attachment(1, 7, 0)["saved"]
        os.unlink(s["path"])
        victim = os.path.join(self.tmp(), "victim")
        open(victim, "w").close()
        os.symlink(victim, s["path"])
        with self.assertRaises(AttachmentRefused):
            self.am.mail.mail_save_attachment(1, 7, 0)
        self.assertEqual(os.path.getsize(victim), 0)

    def test_bad_index(self):
        with self.assertRaises(ParseError):
            self.am.mail.mail_save_attachment(1, 7, 5)
        for bad in (-1, "0", True, 5000):
            with self.subTest(bad=bad):
                with self.assertRaises(Exception):
                    self.am.mail.mail_save_attachment(1, 7, bad)

    def test_uidvalidity_checked(self):
        with self.assertRaises(NotFound):
            self.am.mail.mail_save_attachment(1, 9, 0)

    def test_saving_never_opens_file_for_reading_or_executes(self):
        with mock.patch("os.system", side_effect=AssertionError("exec")), \
                mock.patch("subprocess.Popen", side_effect=AssertionError("exec")):
            self.am.mail.mail_save_attachment(1, 7, 1)

    def test_poll_does_not_save_anything(self):
        self.am.poll()
        self.assertFalse(os.path.exists(self.dir))

    def test_purge_removes_old_attachments_only(self):
        s = self.am.mail.mail_save_attachment(1, 7, 0)["saved"]
        other = os.path.join(self.dir, "keep.txt")
        open(other, "w").close()
        old = self.am.core.clock() - 40 * 86400
        for p in (s["path"], other):
            os.utime(p, (old, old))
        r = self.am.mail.agentmail_purge()
        self.assertEqual(r["attachments_deleted"], 1)
        self.assertTrue(os.path.exists(other))
        self.assertFalse(os.path.exists(s["path"]))

    def test_purge_keeps_recent_attachments(self):
        s = self.am.mail.mail_save_attachment(1, 7, 0)["saved"]
        os.utime(s["path"], (self.am.core.clock(), self.am.core.clock()))
        self.assertEqual(self.am.mail.agentmail_purge()["attachments_deleted"], 0)


if __name__ == "__main__":
    unittest.main()
