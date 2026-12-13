import json
import logging
import os
import threading
import unittest

from tests.helpers import B, DL, DRIVE, ITEM, SITE, TOKEN, ApprovalGate, TmpCase, gerr, item, jr, make
from tara_onedrive import (ApprovalRequired, DraftStateError, OneDriveConfig, create_onedrive, env_token_provider, scopes)
from tara_onedrive.drafts import Draft, DraftStore
from tara_onedrive.scopes import ENDPOINTS, READ_SCOPES, SITE_SCOPES, WRITE_SCOPES


class Scopes(unittest.TestCase):
    def test_write_endpoints_are_exactly_the_five_approved_ones(self):
        self.assertEqual({n for n, e in ENDPOINTS.items() if e.side_effect}, {"upload", "mkdir", "update", "delete", "create_link"})
        self.assertEqual({e.method for e in ENDPOINTS.values() if e.side_effect}, {"PUT", "POST", "PATCH", "DELETE"})
        self.assertEqual({e.method for e in ENDPOINTS.values() if not e.side_effect}, {"GET"})

    def test_write_endpoints_need_a_readwrite_scope(self):
        for n, e in ENDPOINTS.items():
            if e.side_effect:
                self.assertFalse({s for s in e.scopes if s.startswith("Files.Read") and "Write" not in s}, n)
                self.assertTrue(set(e.scopes) <= set(WRITE_SCOPES), n)

    def test_every_read_endpoint_accepts_documented_scopes_and_rejects_others(self):
        for n, e in ENDPOINTS.items():
            od, _t, _s, _p = make([], scopes=["User.Read", "Mail.Read"])
            with self.assertRaises(Exception) as cm:
                od.http.check_scope(n)
            self.assertEqual(type(cm.exception).__name__, "ScopeMissing", n)
            for s in e.scopes:
                od, _t, _s, _p = make([], scopes=[s])
                self.assertIs(od.http.check_scope(n), e)

    def test_site_search_is_not_satisfied_by_files_scopes(self):
        for s in ("Files.Read", "Files.Read.All", "Files.ReadWrite.All"):
            self.assertNotIn(s, ENDPOINTS["site_search"].scopes)
        self.assertEqual(set(ENDPOINTS["site_search"].scopes), set(SITE_SCOPES))

    def test_endpoints_have_no_dangerous_verbs(self):
        for n in ENDPOINTS:
            self.assertNotRegex(n, r"(?i)permanent|copy|restore|invite|permission|session|checkout")


class Flows(TmpCase):
    def test_sharepoint_site_flow(self):
        lib = {"id": DRIVE, "name": "Documents", "driveType": "documentLibrary"}
        od, tr, _s, _p = make([jr({"value": [{"id": SITE, "displayName": "Finance"}]}), jr(lib), jr({"value": [item("1", folder=True, name="Q3")]}),
                               jr({"value": [item("2", name="budget.xlsx")]})], allowed_drive_ids=[DRIVE])
        site = od.tools.onedrive_find_sites("finance")["sites"][0]["id"]
        drive = od.tools.onedrive_site_drive(site)["drive"]["id"]
        kids = od.tools.onedrive_list_children(drive)
        found = od.tools.onedrive_search(drive, "budget")
        self.assertEqual((site, drive, kids["count"], found["items"][0]["name"]), (SITE, DRIVE, 1, "budget.xlsx"))
        self.assertTrue(all(c["method"] == "GET" for c in tr.calls))

    def test_concurrent_apply_runs_the_write_once(self):
        gate = ApprovalGate()
        od, tr, _s, _p = make([jr(item("1"))], writes=True, approver=gate, allowed_write_drive_ids=["me"],
                              fallback=lambda m, u, h, b: (204, {}, b""))
        d = od.tools.onedrive_draft_delete("me", ITEM)
        tok = gate.grant(d["draft_id"], d["payload_sha256"], "apply")
        res = []

        def run():
            try:
                res.append(od.tools.onedrive_apply_draft(d["draft_id"], tok))
            except (ApprovalRequired, DraftStateError) as e:
                res.append(e)
        ts = [threading.Thread(target=run) for _ in range(6)]
        [t.start() for t in ts]
        [t.join() for t in ts]
        self.assertEqual(len([r for r in res if isinstance(r, dict)]), 1)
        self.assertEqual(len([c for c in tr.calls if c["method"] == "DELETE"]), 1)

    def test_debug_logging_leaks_nothing(self):
        lg = logging.getLogger("tara_onedrive")
        recs = []

        class H(logging.Handler):
            def emit(self, r):
                recs.append(r.getMessage())
        h, old = H(), lg.level
        lg.addHandler(h)
        lg.setLevel(logging.DEBUG)
        try:
            od, _t, _s, _p = make([jr({"value": [item("1")]}), jr(item("1", size=3)), (302, {"Location": DL}, b""), (200, {}, b"abc")],
                                  download_dir=self.down)
            od.tools.onedrive_list_children("me")
            od.tools.onedrive_download("me", ITEM)
        finally:
            lg.removeHandler(h)
            lg.setLevel(old)
        text = " ".join(recs)
        self.assertTrue(recs)
        for bad in (TOKEN, "tempauth", "report.txt", ITEM, "Bearer"):
            self.assertNotIn(bad, text)

    def test_from_env_and_env_token_provider_wiring(self):
        env = {"TARA_ONEDRIVE_ENABLED": "1", "TARA_ONEDRIVE_SCOPES": "Files.Read.All", "TARA_ONEDRIVE_ACCESS_TOKEN": TOKEN}
        cfg = OneDriveConfig.from_env(env, token_provider=env_token_provider(env))
        from tests.helpers import FakeTransport
        tr = FakeTransport([jr({"value": []})])
        od = create_onedrive(cfg, transport=tr)
        self.assertEqual(od.tools.onedrive_list_children("me")["count"], 0)
        self.assertEqual(tr.last["headers"]["Authorization"], "Bearer " + TOKEN)

    def test_draft_hash_tracks_content(self):
        a, b = Draft("drf_a", "delete", {"x": 1}, 0), Draft("drf_b", "delete", {"x": 2}, 0)
        self.assertNotEqual(a.sha256, b.sha256)
        self.assertEqual(Draft("drf_c", "delete", {"x": 1}, 0).sha256, a.sha256)

    def test_draft_store_limits(self):
        s = DraftStore(max_drafts=3)
        for i in range(3):
            s.create("k", {"i": i})
        with self.assertRaises(DraftStateError):
            s.create("k", {"i": 9})
        d = next(iter(s._d.values()))
        d.state["apply"] = "done"
        self.assertTrue(s.create("k", {"i": 10}))        # finished drafts are evicted first

    def test_default_config_does_nothing_at_all(self):
        tr_calls = []
        od = create_onedrive(transport=lambda *a, **k: tr_calls.append(a))
        from tara_onedrive import FeatureDisabled
        with self.assertRaises(FeatureDisabled):
            od.tools.onedrive_list_children("me")
        with self.assertRaises(FeatureDisabled):
            od.tools.onedrive_draft_delete("me", ITEM)
        self.assertEqual(tr_calls, [])
        self.assertFalse(od.tools.onedrive_status()["enabled"])

    def test_personal_vs_business_notes_are_in_scopes_doc(self):
        self.assertIn("delegated", scopes.__doc__.lower())
        self.assertIn("NOT verified", scopes.__doc__)


if __name__ == "__main__":
    unittest.main()
