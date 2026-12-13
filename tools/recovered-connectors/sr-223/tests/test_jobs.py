import os
import stat
import unittest

from tara_canva import ExportError, JobFailed, JobTimeout, UploadError, poll_job
from tara_canva.jobs import check_magic, read_upload, safe_export_dir, write_export_file
from tests.helpers import Clock, readb, tmpdir, writeb


class TestPoll(unittest.TestCase):
    def run_poll(self, statuses, timeout=60, interval=1.0, max_interval=5.0):
        clock, seen, sleeps = Clock(0.0), [], []
        seq = list(statuses)

        def fetch(job_id):
            seen.append(job_id)
            return seq.pop(0) if len(seq) > 1 else seq[0]

        def sleep(s):
            sleeps.append(s)
            clock.sleep(s)
        return lambda: poll_job(fetch, "J1", timeout, interval, max_interval, sleep, clock), seen, sleeps

    def test_success_after_polls(self):
        run, seen, sleeps = self.run_poll([{"status": "in_progress"}, {"status": "in_progress"}, {"status": "success", "urls": []}])
        self.assertEqual(run()["status"], "success")
        self.assertEqual((len(seen), len(sleeps)), (3, 2))
        self.assertEqual(set(seen), {"J1"})

    def test_immediate_success_no_sleep(self):
        run, _, sleeps = self.run_poll([{"status": "success"}])
        run()
        self.assertEqual(sleeps, [])

    def test_failed_raises_with_code_only(self):
        run, _, _ = self.run_poll([{"status": "failed", "error": {"code": "export_failed", "message": "secret details"}}])
        with self.assertRaises(JobFailed) as cm:
            run()
        self.assertIn("export_failed", str(cm.exception))
        self.assertNotIn("secret details", str(cm.exception))

    def test_failed_without_error(self):
        run, _, _ = self.run_poll([{"status": "failed"}])
        with self.assertRaises(JobFailed):
            run()

    def test_timeout_carries_job_id(self):
        run, _, sleeps = self.run_poll([{"status": "in_progress"}], timeout=10)
        with self.assertRaises(JobTimeout) as cm:
            run()
        self.assertEqual(cm.exception.job_id, "J1")
        self.assertLessEqual(sum(sleeps), 10)

    def test_backoff_grows_and_is_capped(self):
        run, _, sleeps = self.run_poll([{"status": "in_progress"}], timeout=100, interval=1.0, max_interval=3.0)
        with self.assertRaises(JobTimeout):
            run()
        self.assertEqual(sleeps[:3], [1.0, 1.5, 2.25])
        self.assertEqual(max(sleeps), 3.0)

    def test_unknown_status_and_non_dict_keep_polling_until_timeout(self):
        for odd in ({"status": "weird"}, None, "x", {}):
            run, _, _ = self.run_poll([odd], timeout=5)
            with self.assertRaises(JobTimeout):
                run()

    def test_zero_interval_does_not_spin_forever(self):
        run, _, _ = self.run_poll([{"status": "in_progress"}], timeout=5, interval=0.0, max_interval=0.0)
        with self.assertRaises(JobTimeout):
            run()


class TestExportFiles(unittest.TestCase):
    def test_magic(self):
        self.assertTrue(check_magic("pdf", b"%PDF-1.4"))
        self.assertTrue(check_magic("png", b"\x89PNG\r\n\x1a\nxx"))
        self.assertTrue(check_magic("jpg", b"\xff\xd8\xff\xe0"))
        self.assertFalse(check_magic("pdf", b"<html>"))
        self.assertFalse(check_magic("gif", b"GIF89a"))

    def test_safe_export_dir_creates_700(self):
        p = os.path.join(tmpdir(self), "a", "exports")
        os.makedirs(os.path.dirname(p))
        real = safe_export_dir(p)
        self.assertTrue(os.path.isdir(real))
        self.assertEqual(stat.S_IMODE(os.stat(real).st_mode), 0o700)

    def test_safe_export_dir_errors(self):
        with self.assertRaises(ExportError):
            safe_export_dir(None)
        f = os.path.join(tmpdir(self), "file")
        writeb(f)
        with self.assertRaises((ExportError, OSError)):
            safe_export_dir(f)

    def test_write_new_file_600_and_hash(self):
        d = tmpdir(self)
        path, sha = write_export_file(d, "a-1.pdf", b"%PDF-xx")
        self.assertEqual(readb(path), b"%PDF-xx")
        self.assertEqual(stat.S_IMODE(os.stat(path).st_mode), 0o600)
        self.assertEqual(len(sha), 64)

    def test_never_overwrites(self):
        d = tmpdir(self)
        write_export_file(d, "a.pdf", b"one")
        with self.assertRaises(ExportError):
            write_export_file(d, "a.pdf", b"two")
        self.assertEqual(readb(os.path.join(d, "a.pdf")), b"one")

    def test_does_not_follow_symlink(self):
        d = tmpdir(self)
        victim = os.path.join(d, "victim")
        writeb(victim, b"keep")
        os.symlink(victim, os.path.join(d, "a.pdf"))
        with self.assertRaises(ExportError):
            write_export_file(d, "a.pdf", b"x")
        self.assertEqual(readb(victim), b"keep")

    def test_unsafe_names(self):
        d = tmpdir(self)
        for bad in ("../x.pdf", "a/b.pdf", "", ".hidden", "a..b", "x" * 200, "a\x00.pdf", "a b.pdf"):
            with self.assertRaises(ExportError, msg=repr(bad)):
                write_export_file(d, bad, b"x")


class TestReadUpload(unittest.TestCase):
    def setUp(self):
        self.d = tmpdir(self)
        os.makedirs(os.path.join(self.d, "sub"))
        self.write("logo.png", b"\x89PNGdata")
        self.write("sub/pic.jpg", b"jpgdata")

    def write(self, rel, data):
        with open(os.path.join(self.d, rel), "wb") as fh:
            fh.write(data)

    def test_ok(self):
        name, data, sha = read_upload(self.d, "logo.png", 1000)
        self.assertEqual((name, data), ("logo.png", b"\x89PNGdata"))
        self.assertEqual(len(sha), 64)
        self.assertEqual(read_upload(self.d, "sub/pic.jpg", 1000)[0], "pic.jpg")

    def test_disabled_without_dir(self):
        with self.assertRaises(UploadError):
            read_upload(None, "logo.png", 10)

    def test_path_escapes_refused(self):
        for bad in ("/etc/passwd", "../logo.png", "sub/../logo.png", "./logo.png", "sub//pic.jpg", "", None, "a\x00.png", "sub/", 5):
            with self.assertRaises(UploadError, msg=repr(bad)):
                read_upload(self.d, bad, 1000)

    def test_symlink_file_and_parent_refused(self):
        outside = tmpdir(self)
        writeb(os.path.join(outside, "x.png"), b"zz")
        os.symlink(os.path.join(outside, "x.png"), os.path.join(self.d, "link.png"))
        os.symlink(outside, os.path.join(self.d, "linkdir"))
        for rel in ("link.png", "linkdir/x.png"):
            with self.assertRaises(UploadError, msg=rel):
                read_upload(self.d, rel, 1000)

    def test_secret_looking_and_bad_names_refused(self):
        for n in (".env.png", "my-secret.png", "id_rsa.png", "token.png", "key.pem.png", "a;b.png", "-x.png"):
            self.write(n, b"x")
            with self.assertRaises(UploadError, msg=n):
                read_upload(self.d, n, 1000)

    def test_extension_allowlist(self):
        for n in ("a.exe", "a.pdf", "a", "a.PNG.sh"):
            self.write(n, b"x")
            with self.assertRaises(UploadError, msg=n):
                read_upload(self.d, n, 1000)
        self.write("UP.PNG", b"x")
        self.assertEqual(read_upload(self.d, "UP.PNG", 1000)[0], "UP.PNG")

    def test_size_and_empty(self):
        self.write("big.png", b"x" * 50)
        self.write("empty.png", b"")
        for n in ("big.png", "empty.png"):
            with self.assertRaises(UploadError):
                read_upload(self.d, n, 10)

    def test_directory_and_missing(self):
        os.makedirs(os.path.join(self.d, "dir.png"))
        for n in ("dir.png", "nope.png"):
            with self.assertRaises(UploadError):
                read_upload(self.d, n, 10)


if __name__ == "__main__":
    unittest.main()
