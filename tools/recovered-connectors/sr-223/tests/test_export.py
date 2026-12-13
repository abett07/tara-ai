import os
import stat
import unittest

from tara_canva import ExportError, FeatureDisabled, JobFailed, JobTimeout, ServerError, TargetNotAllowed
from tests.helpers import D1, EXP_URL, FAKE_TOKEN, PDF, PNG, err, make, ok, readb, tmpdir, writeb

POST = ok({"job": {"id": "EXJOB1", "status": "in_progress"}})


def done(*urls):
    return ok({"job": {"id": "EXJOB1", "status": "success", "urls": list(urls)}})


def pending():
    return ok({"job": {"id": "EXJOB1", "status": "in_progress"}})


class TestExport(unittest.TestCase):
    def setUp(self):
        self.d = os.path.join(tmpdir(self), "exports")

    def mk(self, script, **cfg):
        cfg.setdefault("export_dir", self.d)
        return make(script, **cfg)

    def files(self):
        return sorted(os.listdir(self.d)) if os.path.isdir(self.d) else []

    def test_pdf_happy_path_polls_and_downloads(self):
        t, tr, sleeps, *_ = self.mk([POST, pending(), pending(), done(EXP_URL), (200, {}, PDF)])
        out = t.export_design(D1, "pdf")
        self.assertEqual([c["method"] for c in tr.calls], ["POST", "GET", "GET", "GET", "GET"])
        self.assertEqual(tr.calls[0]["body"], {"design_id": D1, "format": {"type": "pdf"}})
        self.assertEqual(len(sleeps), 2)
        f = out["files"][0]
        self.assertEqual(readb(f["path"]), PDF)
        self.assertEqual(f["bytes"], len(PDF))
        self.assertEqual(stat.S_IMODE(os.stat(f["path"]).st_mode), 0o600)
        self.assertEqual(self.files(), ["canva-%s-EXJOB1-1.pdf" % D1])
        self.assertTrue(out["untrusted"])

    def test_export_dir_is_private(self):
        t, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF)])
        t.export_design(D1)
        self.assertEqual(stat.S_IMODE(os.stat(self.d).st_mode), 0o700)

    def test_download_carries_no_token(self):
        t, tr, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF)])
        t.export_design(D1)
        self.assertEqual(tr.calls[-1]["headers"].get("Authorization"), None)
        self.assertEqual(tr.calls[0]["headers"]["Authorization"], "Bearer " + FAKE_TOKEN)

    def test_png_pages_multi_file_and_page_body(self):
        u2 = EXP_URL.replace("file-1.pdf", "file-2.png")
        t, tr, *_ = self.mk([POST, done(EXP_URL, u2), (200, {}, PNG), (200, {}, PNG)])
        out = t.export_design(D1, "png", pages=[3, 1, 3])
        self.assertEqual(tr.calls[0]["body"]["format"], {"type": "png", "pages": [1, 3]})
        self.assertEqual(len(out["files"]), 2)
        self.assertEqual(out["total_bytes"], 2 * len(PNG))
        self.assertEqual(self.files(), ["canva-%s-EXJOB1-%d.png" % (D1, i) for i in (1, 2)])

    def test_exports_never_use_approval_or_write_endpoints(self):
        t, tr, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF)], writes_enabled=False, approver=None)
        t.export_design(D1)
        self.assertEqual([c["url"].split("/rest")[1].split("?")[0] for c in tr.calls[:2]], ["/v1/exports", "/v1/exports/EXJOB1"])

    def test_disabled_without_export_dir(self):
        t, tr, *_ = make([])
        with self.assertRaises(FeatureDisabled):
            t.export_design(D1)
        self.assertEqual(tr.calls, [])

    def test_format_allow_list(self):
        t, tr, *_ = self.mk([])
        for fmt in ("jpg", "gif", "pptx", "mp4", "../x", None):
            with self.assertRaises(TargetNotAllowed):
                t.export_design(D1, fmt)
        self.assertEqual(tr.calls, [])
        t, tr, *_ = self.mk([POST, done(EXP_URL), (200, {}, b"\xff\xd8\xff\xe0abc")], allowed_export_formats=("jpg",))
        self.assertEqual(len(t.export_design(D1, "jpg")["files"]), 1)

    def test_page_validation(self):
        t, tr, *_ = self.mk([])
        for pages in ([], [0], [-1], ["1"], [True], "1", [1001], list(range(1, 60))):
            with self.assertRaises(ValueError, msg=str(pages)):
                t.export_design(D1, "pdf", pages=pages)
        with self.assertRaises(ValueError):
            t.export_design("../x")
        self.assertEqual(tr.calls, [])

    def test_job_failed(self):
        t, *_ = self.mk([POST, ok({"job": {"id": "EXJOB1", "status": "failed", "error": {"code": "license_required", "message": "x"}}})])
        with self.assertRaises(JobFailed) as cm:
            t.export_design(D1)
        self.assertIn("license_required", str(cm.exception))
        self.assertEqual(self.files(), [])

    def test_timeout(self):
        t, tr, *_ = self.mk([POST] + [pending()] * 200, poll_timeout=5)
        with self.assertRaises(JobTimeout) as cm:
            t.export_design(D1)
        self.assertEqual(cm.exception.job_id, "EXJOB1")
        self.assertLess(len(tr.calls), 100)

    def test_bad_job_id_from_server(self):
        t, *_ = self.mk([ok({"job": {"id": "../../etc", "status": "in_progress"}})])
        with self.assertRaises(ServerError):
            t.export_design(D1)
        t, *_ = self.mk([ok({"nojob": 1})])
        with self.assertRaises(ServerError):
            t.export_design(D1)

    def test_success_without_urls_or_bad_urls(self):
        for urls in ([], None, [5], "x"):
            t, *_ = self.mk([POST, ok({"job": {"id": "EXJOB1", "status": "success", "urls": urls}})])
            with self.assertRaises(ExportError):
                t.export_design(D1)

    def test_too_many_files(self):
        t, *_ = self.mk([POST, done(*[EXP_URL] * 3)], max_export_files=2)
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(self.files(), [])

    def test_wrong_magic_rejected_and_nothing_left(self):
        t, *_ = self.mk([POST, done(EXP_URL), (200, {}, b"<html>not a pdf</html>")])
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(self.files(), [])

    def test_file_size_cap(self):
        t, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF + b"x" * 2000)], max_export_file_bytes=1024)
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(self.files(), [])

    def test_download_gets_remaining_budget_as_cap(self):
        t, tr, *_ = self.mk([POST, done(EXP_URL, EXP_URL), (200, {}, PDF), (200, {}, PDF)],
                            max_export_file_bytes=10 ** 6, max_export_total_bytes=1024)
        t.export_design(D1)
        self.assertEqual(tr.calls[2]["max_bytes"], 1024)
        self.assertEqual(tr.calls[3]["max_bytes"], 1024 - len(PDF))

    def test_total_cap_and_cleanup_of_earlier_files(self):
        big = PDF + b"x" * 1100
        t, *_ = self.mk([POST, done(EXP_URL, EXP_URL), (200, {}, big), (200, {}, big)],
                        max_export_file_bytes=2000, max_export_total_bytes=2048, )
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(self.files(), [])       # file 1 was created by this call and is removed again

    def test_disallowed_download_host_cleans_up(self):
        t, tr, *_ = self.mk([POST, done(EXP_URL, "https://evil.example/x.pdf"), (200, {}, PDF)])
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(self.files(), [])
        self.assertEqual(len(tr.calls), 4 - 1)    # POST, poll, first download; evil host never requested

    def test_never_overwrites_existing_file_and_keeps_it(self):
        os.makedirs(self.d)
        existing = os.path.join(self.d, "canva-%s-EXJOB1-1.pdf" % D1)
        writeb(existing, b"MINE")
        t, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF)])
        with self.assertRaises(ExportError):
            t.export_design(D1)
        self.assertEqual(readb(existing), b"MINE")

    def test_session_budget(self):
        t, *_ = self.mk([POST, done(EXP_URL), (200, {}, PDF)], max_exports_per_session=1)
        t.export_design(D1)
        with self.assertRaises(FeatureDisabled):
            t.export_design("OTHER1")
        self.assertEqual(t.info()["exports_used_this_session"], 1)

    def test_export_post_error_not_retried(self):
        t, tr, *_ = self.mk([err(500)])
        with self.assertRaises(ServerError):
            t.export_design(D1)
        self.assertEqual(len(tr.calls), 1)
        self.assertEqual(self.files(), [])


if __name__ == "__main__":
    unittest.main()
