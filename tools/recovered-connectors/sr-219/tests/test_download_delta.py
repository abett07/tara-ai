import hashlib
import json
import os
import stat
import unittest

from tests.helpers import B, DL, DRIVE, ITEM, TOKEN, TmpCase, gerr, item, jr, make, rd, wr
from tara_onedrive import (DownloadRefused, FileDeltaStore, InvalidResponse, LocalPathError, MemoryDeltaStore, ResyncRequired,
                           call_tool)
from tara_onedrive.errors import DraftStateError

DATA = b"hello world"


def dl_item(**kw):
    kw.setdefault("size", len(DATA))
    return item("1", name="report.txt", **kw)


class Download(TmpCase):
    def mk(self, responses, **kw):
        kw.setdefault("download_dir", self.down)
        return make(responses, **kw)

    def test_redirect_download_end_to_end(self):
        od, tr, _s, _p = self.mk([jr(dl_item()), (302, {"Location": DL}, b""), (200, {}, DATA)])
        r = od.tools.onedrive_download("me", ITEM)
        p = r["saved_to"]
        self.assertEqual(os.path.dirname(p), os.path.realpath(self.down))
        self.assertEqual(rd(p), DATA)
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
        self.assertEqual(r["sha256"], hashlib.sha256(DATA).hexdigest())
        self.assertTrue(r["untrusted"])
        self.assertNotIn("tempauth", json.dumps(r))
        self.assertIn("Authorization", tr.calls[0]["headers"])
        self.assertIn("Authorization", tr.calls[1]["headers"])
        self.assertNotIn("Authorization", tr.calls[2]["headers"])          # pre-authenticated URL: never our token
        self.assertEqual(tr.calls[2]["url"], DL)

    def test_inline_and_name_collision_suffix(self):
        od, tr, _s, _p = self.mk([jr(dl_item()), (200, {}, DATA), jr(dl_item()), (200, {}, DATA)])
        a = od.tools.onedrive_download("me", ITEM)["saved_to"]
        b = od.tools.onedrive_download("me", ITEM)["saved_to"]
        self.assertNotEqual(a, b)
        self.assertTrue(b.endswith("report (1).txt"))
        self.assertEqual(sorted(os.listdir(self.down)), ["report (1).txt", "report.txt"])

    def test_not_enabled_without_download_dir(self):
        od, tr, _s, _p = make([])
        with self.assertRaises(DownloadRefused):
            od.tools.onedrive_download("me", ITEM)
        self.assertEqual(tr.calls, [])

    def test_missing_dir_is_refused_before_network(self):
        od, tr, _s, _p = make([], download_dir=os.path.join(self.root, "nope"))
        with self.assertRaises(LocalPathError):
            od.tools.onedrive_download("me", ITEM)
        self.assertEqual(tr.calls, [])

    def test_folder_package_deleted_refused(self):
        for kw in ({"folder": True}, {"package": {"type": "oneNote"}}, {"deleted": {}}):
            raw = dl_item(**{k: v for k, v in kw.items() if k != "folder"})
            if kw.get("folder"):
                raw = item("1", folder=True)
            od, tr, _s, _p = self.mk([jr(raw)])
            with self.assertRaises(DownloadRefused):
                od.tools.onedrive_download("me", ITEM)
            self.assertEqual(len(tr.calls), 1)
        self.assertEqual(os.listdir(self.down), [])

    def test_size_cap_checked_before_download(self):
        od, tr, _s, _p = self.mk([jr(dl_item(size=50))], max_download_bytes=10)
        with self.assertRaises(DownloadRefused):
            od.tools.onedrive_download("me", ITEM)
        self.assertEqual(len(tr.calls), 1)
        raw = dl_item()
        del raw["size"]
        od, tr, _s, _p = self.mk([jr(raw)])
        with self.assertRaises(DownloadRefused):
            od.tools.onedrive_download("me", ITEM)

    def test_size_and_hash_mismatch_leave_no_file(self):
        od, _t, _s, _p = self.mk([jr(dl_item()), (200, {}, DATA + b"x")])
        with self.assertRaises(InvalidResponse):
            od.tools.onedrive_download("me", ITEM)
        raw = dl_item()
        raw["file"]["hashes"] = {"sha1Hash": "A" * 40}
        od, _t, _s, _p = self.mk([jr(raw), (200, {}, DATA)])
        with self.assertRaises(InvalidResponse):
            od.tools.onedrive_download("me", ITEM)
        self.assertEqual(os.listdir(self.down), [])

    def test_good_sha1_is_accepted(self):
        raw = dl_item()
        raw["file"]["hashes"] = {"sha1Hash": hashlib.sha1(DATA).hexdigest().upper()}
        od, _t, _s, _p = self.mk([jr(raw), (200, {}, DATA)])
        self.assertTrue(os.path.exists(od.tools.onedrive_download("me", ITEM)["saved_to"]))

    def test_hostile_name_stays_inside_download_dir(self):
        raw = dl_item()
        raw["name"] = "../../../tmp/evil\u202e.sh"
        od, _t, _s, _p = self.mk([jr(raw), (200, {}, DATA)])
        p = od.tools.onedrive_download("me", ITEM)["saved_to"]
        self.assertEqual(os.path.dirname(p), os.path.realpath(self.down))
        self.assertEqual(len(os.listdir(self.down)), 1)

    def test_bad_download_host_refused_and_nothing_written(self):
        od, tr, _s, _p = self.mk([jr(dl_item()), (302, {"Location": "https://evil.invalid/x"}, b"")])
        with self.assertRaises(DownloadRefused):
            od.tools.onedrive_download("me", ITEM)
        self.assertEqual(len(tr.calls), 2)
        self.assertEqual(os.listdir(self.down), [])

    def test_preexisting_symlink_not_followed(self):
        target = os.path.join(self.root, "victim.txt")
        wr(target, "keep")
        os.symlink(target, os.path.join(self.down, "report.txt"))
        od, _t, _s, _p = self.mk([jr(dl_item()), (200, {}, DATA)])
        p = od.tools.onedrive_download("me", ITEM)["saved_to"]
        self.assertTrue(p.endswith("report (1).txt"))
        self.assertEqual(rd(target, "r"), "keep")

    def test_download_dir_symlink_to_dir_resolves_to_real_dir(self):
        link = os.path.join(self.root, "link")
        os.symlink(self.down, link)
        od, _t, _s, _p = self.mk([jr(dl_item()), (200, {}, DATA)], download_dir=link)
        self.assertEqual(os.path.dirname(od.tools.onedrive_download("me", ITEM)["saved_to"]), os.path.realpath(self.down))

    def test_download_dir_must_be_a_directory(self):
        f = os.path.join(self.root, "file")
        wr(f)
        od, tr, _s, _p = self.mk([], download_dir=f)
        with self.assertRaises(LocalPathError):
            od.tools.onedrive_download("me", ITEM)

    def test_never_executes_content(self):
        od, _t, _s, _p = self.mk([jr(dl_item(size=18)), (200, {}, b"#!/bin/sh\nrm -rf ~\n"[:18])])
        p = od.tools.onedrive_download("me", ITEM)["saved_to"]
        self.assertFalse(os.access(p, os.X_OK))


def page(values, nxt=None, delta=None):
    d = {"value": values}
    if nxt:
        d["@odata.nextLink"] = nxt
    if delta:
        d["@odata.deltaLink"] = delta
    return jr(d)


class Delta(TmpCase):
    def test_initial_multi_page_then_incremental(self):
        n1 = B + "/me/drive/root/delta?token=PAGE2"
        d1 = B + "/me/drive/root/delta?token=DELTA1"
        od, tr, _s, _p = make([page([item("1")], n1), page([item("2"), item("3", deleted={})], delta=d1),
                               page([item("4")], delta=B + "/me/drive/root/delta?token=DELTA2")])
        r = od.tools.onedrive_delta("me")
        self.assertEqual((r["mode"], r["count"], r["pages"], r["complete"], r["committed"]), ("initial", 3, 2, True, True))
        self.assertTrue(r["changes"][2]["deleted"])
        self.assertNotIn("token=", tr.calls[0]["url"])
        self.assertIn("token=PAGE2", tr.calls[1]["url"])
        r = od.tools.onedrive_delta("me")
        self.assertEqual(r["mode"], "incremental")
        self.assertIn("token=DELTA1", tr.last["url"])
        self.assertEqual(od.cfg.delta_store.load("delta:me")["token"], "DELTA2")

    def test_token_never_in_results(self):
        od, _t, _s, _p = make([page([item("1")], delta=B + "/me/drive/root/delta?token=SECRETCURSOR")])
        self.assertNotIn("SECRETCURSOR", json.dumps(od.tools.onedrive_delta("me")))

    def test_partial_then_continue(self):
        od, tr, _s, _p = make([page([item("1")], B + "/me/drive/root/delta?token=P2"),
                               page([item("2")], delta=B + "/me/drive/root/delta?token=D1")])
        r = od.tools.onedrive_delta("me", max_pages=1)
        self.assertFalse(r["complete"])
        self.assertIn("call onedrive_delta again", r["note"])
        st = od.cfg.delta_store.load("delta:me")
        self.assertEqual((st.get("token"), st["pending"]), (None, "P2"))
        r = od.tools.onedrive_delta("me")
        self.assertEqual((r["mode"], r["complete"]), ("continue", True))
        self.assertIn("token=P2", tr.last["url"])
        self.assertEqual(od.cfg.delta_store.load("delta:me"), {"token": "D1", "pending": None, "staged": None})

    def test_limit_stops_after_page(self):
        od, tr, _s, _p = make([page([item("1"), item("2")], B + "/me/drive/root/delta?token=P2")])
        r = od.tools.onedrive_delta("me", limit=1)
        self.assertFalse(r["complete"])
        self.assertEqual(len(tr.calls), 1)

    def test_commit_false_stages_until_commit(self):
        od, tr, _s, _p = make([page([item("1")], delta=B + "/me/drive/root/delta?token=D1"),
                               page([], delta=B + "/me/drive/root/delta?token=D2")])
        r = od.tools.onedrive_delta("me", commit=False)
        self.assertFalse(r["committed"])
        st = od.cfg.delta_store.load("delta:me")
        self.assertEqual((st["token"], st["staged"]), (None, "D1"))
        self.assertEqual(od.tools.onedrive_delta_commit("me"), {"committed": True, "drive_id": "me"})
        self.assertEqual(od.cfg.delta_store.load("delta:me")["token"], "D1")
        with self.assertRaises(DraftStateError):
            od.tools.onedrive_delta_commit("me")
        od.tools.onedrive_delta("me")
        self.assertIn("token=D1", tr.last["url"])

    def test_uncommitted_keeps_old_token(self):
        store = MemoryDeltaStore()
        store.save("delta:me", {"token": "OLD"})
        od, tr, _s, _p = make([page([], delta=B + "/me/drive/root/delta?token=NEW")], delta_store=store)
        od.tools.onedrive_delta("me", commit=False)
        self.assertEqual(store.load("delta:me")["token"], "OLD")
        self.assertIn("token=OLD", tr.last["url"])

    def test_from_now_baseline(self):
        od, tr, _s, _p = make([page([], delta=B + "/me/drive/root/delta?token=LATEST1")])
        r = od.tools.onedrive_delta("me", from_now=True)
        self.assertEqual((r["mode"], r["count"]), ("baseline", 0))
        self.assertIn("token=latest", tr.last["url"])
        self.assertEqual(od.cfg.delta_store.load("delta:me")["token"], "LATEST1")

    def test_410_clears_state_and_next_call_restarts(self):
        store = MemoryDeltaStore()
        store.save("delta:me", {"token": "OLD", "pending": "PEND"})
        od, tr, _s, _p = make([gerr(410, "resyncRequired", code="resyncRequired"),
                               page([item("1")], delta=B + "/me/drive/root/delta?token=D9")], delta_store=store)
        with self.assertRaises(ResyncRequired):
            od.tools.onedrive_delta("me")
        self.assertEqual(store.load("delta:me"), {})
        r = od.tools.onedrive_delta("me")
        self.assertEqual(r["mode"], "initial")
        r = call_tool(make([gerr(410)])[0].registry, "onedrive_delta", {"drive_id": "me"})
        self.assertEqual(r["error"]["type"], "resync_required")

    def test_reset(self):
        store = MemoryDeltaStore()
        store.save("delta:me", {"token": "OLD"})
        od, tr, _s, _p = make([page([], delta=B + "/me/drive/root/delta?token=N")], delta_store=store)
        self.assertEqual(od.tools.onedrive_delta("me", reset=True)["mode"], "initial")
        self.assertNotIn("token=OLD", tr.last["url"])

    def test_link_forms_and_hostile_links(self):
        for link, tok in ((B + "/me/drive/delta(token='ABC123')", "ABC123"), (B + "/me/drive/delta(token=ABC123)", "ABC123"),
                          (B + "/drives/b!x/root/delta?$skiptoken=SKIP1", "SKIP1"), (B + "/me/drive/root/delta?token=A%3DB", "A=B")):
            od, tr, _s, _p = make([page([], delta=link)])
            od.tools.onedrive_delta("me")
            self.assertEqual(od.cfg.delta_store.load("delta:me")["token"], tok, link)
        for link in ("https://evil.invalid/v1.0/me/drive/root/delta?token=x", "http://graph.microsoft.com/v1.0/x?token=x",
                     B + "/me/drive/root/delta", B + "/me/drive/root/delta?token=", 5, "", B + "/x?token=" + "a" * 5000,
                     "https://u:p@graph.microsoft.com/v1.0/x?token=x"):
            od, tr, _s, _p = make([page([], delta=link)])
            with self.assertRaises(InvalidResponse, msg=str(link)):
                od.tools.onedrive_delta("me")
            self.assertEqual(od.cfg.delta_store.load("delta:me"), {})
            self.assertEqual(len(tr.calls), 1)

    def test_response_without_links_is_invalid(self):
        od, _t, _s, _p = make([page([item("1")])])
        with self.assertRaises(InvalidResponse):
            od.tools.onedrive_delta("me")

    def test_per_drive_state_and_allow_list(self):
        od, tr, _s, _p = make([page([], delta=B + "/drives/%s/root/delta?token=DD" % DRIVE)])
        od.tools.onedrive_delta(DRIVE)
        self.assertIn("/drives/%s/root/delta" % DRIVE, tr.last["url"])
        self.assertEqual(od.cfg.delta_store.load("delta:" + DRIVE)["token"], "DD")
        self.assertEqual(od.cfg.delta_store.load("delta:me"), {})
        from tara_onedrive import NotAllowed
        od, tr, _s, _p = make([], allowed_drive_ids=["me"])
        with self.assertRaises(NotAllowed):
            od.tools.onedrive_delta(DRIVE)

    def test_arg_validation(self):
        od, tr, _s, _p = make([])
        for kw in ({"limit": 0}, {"limit": 5001}, {"max_pages": 21}, {"max_pages": True}):
            with self.assertRaises(ValueError):
                od.tools.onedrive_delta("me", **kw)
        self.assertEqual(tr.calls, [])

    def test_file_store_persists_across_instances(self):
        p = os.path.join(self.root, "d.json")
        od, _t, _s, _p = make([page([item("1")], delta=B + "/me/drive/root/delta?token=D1")], delta_store=FileDeltaStore(p))
        od.tools.onedrive_delta("me")
        od2, tr2, _s, _p = make([page([], delta=B + "/me/drive/root/delta?token=D2")], delta_store=FileDeltaStore(p))
        self.assertEqual(od2.tools.onedrive_delta("me")["mode"], "incremental")
        self.assertIn("token=D1", tr2.last["url"])
        self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)

    def test_throttled_delta_waits_and_resumes(self):
        od, tr, sleeps, _ = make([gerr(429, headers={"Retry-After": "5"}), page([item("1")], delta=B + "/me/drive/root/delta?token=D1")])
        self.assertTrue(od.tools.onedrive_delta("me")["complete"])
        self.assertGreaterEqual(sleeps[0], 5)


if __name__ == "__main__":
    unittest.main()
