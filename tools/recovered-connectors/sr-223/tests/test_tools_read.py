import unittest

from tara_canva import CanvaConfig, CanvaHTTP, CanvaTools, FeatureDisabled
from tests.helpers import BT, D1, F1, FakeTransport, design, err, make, ok


class TestDisabledByDefault(unittest.TestCase):
    def test_every_tool_refuses_and_no_request_is_made(self):
        tr = FakeTransport([])
        cfg = CanvaConfig(token_provider=lambda: "FAKE")
        t = CanvaTools(cfg, http=CanvaHTTP(cfg, transport=tr))
        calls = [lambda: t.list_designs(), lambda: t.get_design(D1), lambda: t.get_folder(F1), lambda: t.list_folders(),
                 lambda: t.list_folder_items(), lambda: t.list_brand_templates(),
                 lambda: t.get_brand_template_dataset(BT), lambda: t.get_job("export", "J1"),
                 lambda: t.export_design(D1), lambda: t.draft_create_design("doc"),
                 lambda: t.draft_create_folder("x", "root"), lambda: t.draft_move_item("a", "root"),
                 lambda: t.draft_autofill(BT, {"a": "b"}), lambda: t.draft_upload_asset("a.png")]
        for c in calls:
            with self.assertRaises(FeatureDisabled):
                c()
        self.assertEqual(tr.calls, [])

    def test_enabled_must_be_literal_true(self):
        for v in (1, "yes", "1", [1], object()):
            self.assertIs(CanvaConfig(enabled=v).enabled, False)
            self.assertIs(CanvaConfig(writes_enabled=v).writes_enabled, False)
        self.assertIs(CanvaConfig(enabled=True).enabled, True)

    def test_from_env(self):
        c = CanvaConfig.from_env({"TARA_CANVA_ENABLED": "1"})
        self.assertEqual((c.enabled, c.writes_enabled), (True, False))
        c = CanvaConfig.from_env({"TARA_CANVA_ENABLED": "1", "TARA_CANVA_WRITES": "1"})
        self.assertTrue(c.writes_enabled)
        self.assertFalse(CanvaConfig.from_env({}).enabled)

    def test_repr_hides_provider(self):
        c = CanvaConfig(enabled=True, token_provider=lambda: "FAKE-SECRET-VALUE")
        self.assertNotIn("FAKE-SECRET", repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_limits_are_clamped(self):
        c = CanvaConfig(max_retries=999, max_response_bytes=1, max_export_files=10 ** 9, poll_timeout=10 ** 9,
                        allowed_export_formats=("pdf", "exe", "gif"), download_host_suffixes=("canva.com", ".ok.example"))
        self.assertEqual((c.max_retries, c.max_response_bytes, c.max_export_files, c.poll_timeout), (6, 1024, 200, 600.0))
        self.assertEqual(c.allowed_export_formats, frozenset({"pdf"}))
        self.assertEqual(c.download_host_suffixes, (".ok.example",))


class TestReads(unittest.TestCase):
    def test_list_designs_params_and_summary(self):
        t, tr, *_ = make([ok({"items": [design(), design("D2", "Two")], "continuation": "NEXT1"})])
        out = t.list_designs(query="poster", ownership="owned", sort_by="title_ascending", limit=500, continuation="C0")
        c = tr.calls[0]
        self.assertEqual(c["method"], "GET")
        self.assertIn("query=poster", c["url"])
        self.assertIn("ownership=owned", c["url"])
        self.assertIn("limit=100", c["url"])
        self.assertIn("continuation=C0", c["url"])
        self.assertTrue(out["untrusted"])
        self.assertEqual([d["id"] for d in out["designs"]], [D1, "D2"])
        self.assertEqual(out["continuation"], "NEXT1")

    def test_list_designs_defaults_and_validation(self):
        t, tr, *_ = make([ok({"items": []})])
        out = t.list_designs()
        self.assertEqual(out["designs"], [])
        self.assertIsNone(out["continuation"])
        self.assertIn("limit=25", tr.calls[0]["url"])
        for kw in ({"ownership": "all"}, {"sort_by": "random"}, {"continuation": "x" * 501}):
            with self.assertRaises(ValueError):
                t.list_designs(**kw)

    def test_limit_garbage_falls_back(self):
        t, tr, *_ = make([ok({"items": []})])
        t.list_designs(limit="abc")
        self.assertIn("limit=25", tr.calls[0]["url"])

    def test_titles_are_sanitised_and_wrapped(self):
        t, *_ = make([ok({"items": [design(title="Hi\u202e evil \x00")]})])
        out = t.list_designs()
        self.assertEqual(out["designs"][0]["title"], "Hi evil ")
        self.assertIn("untrusted", out["notice"])

    def test_get_design(self):
        t, tr, *_ = make([ok({"design": design()})])
        out = t.get_design(D1)
        self.assertTrue(tr.calls[0]["url"].endswith("/v1/designs/" + D1))
        self.assertEqual(out["design"]["title"], "Poster")
        with self.assertRaises(ValueError):
            t.get_design("../x")
        with self.assertRaises(ValueError):
            t.get_design("a/b")

    def test_get_folder(self):
        t, tr, *_ = make([ok({"folder": {"id": F1, "name": "Brand"}})])
        self.assertEqual(t.get_folder(F1)["folder"]["name"], "Brand")

    def test_list_folders_filters_to_folders(self):
        items = [{"type": "folder", "folder": {"id": F1, "name": "A"}}, {"type": "design", "design": design()}]
        t, tr, *_ = make([ok({"items": items})])
        out = t.list_folders()
        self.assertIn("/v1/folders/root/items", tr.calls[0]["url"])
        self.assertIn("item_types=folder", tr.calls[0]["url"])
        self.assertEqual([f["id"] for f in out["folders"]], [F1])
        self.assertNotIn("items", out)
        self.assertEqual(out["source"], "canva:folders")

    def test_list_folder_items_types(self):
        t, tr, *_ = make([ok({"items": [{"type": "image", "image": {"id": "I1", "name": "p"}}]})])
        out = t.list_folder_items(F1, ["design", "image", "design"])
        self.assertIn("item_types=design%2Cimage", tr.calls[0]["url"])
        self.assertEqual(out["items"][0]["type"], "image")
        for bad in (["video"], [], 5):
            with self.assertRaises((ValueError, TypeError)):
                t.list_folder_items(F1, bad)

    def test_brand_templates_and_dataset(self):
        t, tr, *_ = make([ok({"items": [{"id": BT, "title": "Flyer"}]}),
                          ok({"dataset": {"headline": {"type": "text"}, "photo": {"type": "image"}}})])
        self.assertEqual(t.list_brand_templates(query="fly")["templates"][0]["id"], BT)
        ds = t.get_brand_template_dataset(BT)
        self.assertEqual(ds["fields"], {"headline": "text", "photo": "image"})
        self.assertTrue(tr.calls[1]["url"].endswith("/dataset"))

    def test_brand_template_403_explains_plan(self):
        t, *_ = make([err(403, "forbidden")])
        with self.assertRaises(Exception) as cm:
            t.list_brand_templates()
        self.assertIn("paid Canva plan", str(cm.exception))

    def test_get_job_kinds(self):
        t, tr, *_ = make([ok({"job": {"id": "J1", "status": "in_progress"}})] * 3)
        for kind, path in (("export", "/v1/exports/J1"), ("autofill", "/v1/autofills/J1"), ("asset_upload", "/v1/asset-uploads/J1")):
            out = t.get_job(kind, "J1")
            self.assertTrue(tr.calls[-1]["url"].endswith(path))
            self.assertEqual(out["job"]["status"], "in_progress")
        with self.assertRaises(ValueError):
            t.get_job("delete", "J1")

    def test_reads_only_use_get(self):
        t, tr, *_ = make([ok({"items": []}), ok({"design": {}}), ok({"folder": {}}), ok({"items": []}), ok({"items": []}), ok({"dataset": {}})])
        t.list_designs(); t.get_design(D1); t.get_folder(F1); t.list_folders(); t.list_brand_templates()
        t.get_brand_template_dataset(BT)
        self.assertEqual({c["method"] for c in tr.calls}, {"GET"})

    def test_info_has_no_secrets(self):
        t, *_ = make([], export_dir="/tmp/x", write_allowed_folder_ids=[F1])
        i = t.info()
        self.assertTrue(i["exports_available"])
        self.assertFalse(i["uploads_available"])
        self.assertEqual(i["write_folders"], 1)
        self.assertNotIn("FAKE", str(i))
        self.assertIn("ASSUMPTION", i["plan_note"])


if __name__ == "__main__":
    unittest.main()
