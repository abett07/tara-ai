import hashlib
import json
import os
import time
import unittest

from tests.helpers import B, DRIVE, DRIVE2, FOLDER, ITEM, ITEM2, TmpCase, Clock, ApprovalGate, gerr, item, jr, make, wr
from tara_onedrive import (ApprovalRequired, Conflict, DraftNotFound, DraftStateError, InvalidResponse, LocalPathError,
                           NotAllowed, RateLimited, ScopeMissing, ServerError, WritesDisabled)

CONFLICT = "@microsoft.graph.conflictBehavior"


def folder(i="9", **kw):
    return jr(item(i, name="Docs", folder=True, **kw))


def file_(i="1", name="a.txt", **kw):
    return jr(item(i, name=name, **kw))


class Base(TmpCase):
    def setUp(self):
        super().setUp()
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)

    def mk(self, responses=(), **kw):
        kw.setdefault("writes", True)
        kw.setdefault("approver", self.gate)
        kw.setdefault("allowed_write_drive_ids", ["me", DRIVE])
        kw.setdefault("upload_dir", self.up)
        return make(responses, clock=self.clock, **kw)

    def ok(self, od, draft, action="apply"):
        return self.gate.grant(draft["draft_id"], draft["payload_sha256"], action)


class DraftsAreLocal(Base):
    def test_every_draft_only_reads(self):
        self.put("a.txt", b"hello")
        od, tr, _s, _p = self.mk([folder(), folder(), file_(), file_(), folder("8"), file_(), file_()])
        t = od.tools
        drafts = [t.onedrive_draft_upload("me", "root", "a.txt"), t.onedrive_draft_create_folder("me", "root", "New"),
                  t.onedrive_draft_rename("me", ITEM, "b.txt"), t.onedrive_draft_move("me", ITEM, FOLDER),
                  t.onedrive_draft_share_link("me", ITEM), t.onedrive_draft_delete("me", ITEM)]
        self.assertEqual([c["method"] for c in tr.calls], ["GET"] * len(tr.calls))
        for d in drafts:
            self.assertFalse(d["applied"])
            self.assertIn("Nothing was changed", d["notice"])
            self.assertRegex(d["draft_id"], r"^drf_[0-9a-f]{12}$")
            self.assertEqual(len(d["payload_sha256"]), 64)

    def test_drafts_work_when_writes_disabled_but_apply_refuses(self):
        od, tr, _s, _p = self.mk([file_()], writes=False)
        d = od.tools.onedrive_draft_delete("me", ITEM)
        with self.assertRaises(WritesDisabled):
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertEqual(len(tr.calls), 1)

    def test_write_allow_list_required(self):
        od, tr, _s, _p = self.mk([], allowed_write_drive_ids=[])
        t = od.tools
        for fn, args in ((t.onedrive_draft_delete, ("me", ITEM)), (t.onedrive_draft_rename, ("me", ITEM, "x")),
                         (t.onedrive_draft_create_folder, ("me", "root", "x")), (t.onedrive_draft_share_link, ("me", ITEM)),
                         (t.onedrive_draft_move, ("me", ITEM, FOLDER))):
            with self.assertRaises(NotAllowed):
                fn(*args)
        self.put("a.txt")
        with self.assertRaises(NotAllowed):
            t.onedrive_draft_upload("me", "root", "a.txt")
        self.assertEqual(tr.calls, [])
        od, tr, _s, _p = self.mk([], allowed_write_drive_ids=["me"])
        with self.assertRaises(NotAllowed):
            od.tools.onedrive_draft_delete(DRIVE2, ITEM)

    def test_apply_rechecks_allow_list_and_switch(self):
        od, tr, _s, _p = self.mk([file_(), (204, {}, b"")])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        od.cfg.allowed_write_drive_ids = frozenset()
        tok = self.ok(od, d)
        with self.assertRaises(NotAllowed):
            od.tools.onedrive_apply_draft(d["draft_id"], tok)
        self.assertEqual(len(tr.calls), 1)
        self.assertIn(tok, self.gate._grants)       # the token was not consumed by the refused attempt
        od.cfg.allowed_write_drive_ids = frozenset(["me"])
        self.assertTrue(od.tools.onedrive_apply_draft(d["draft_id"], tok)["applied"])

    def test_scope_missing_does_not_consume_approval(self):
        od, tr, _s, _p = self.mk([file_()], scopes=["Files.Read.All"])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        tok = self.ok(od, d)
        with self.assertRaises(ScopeMissing):
            od.tools.onedrive_apply_draft(d["draft_id"], tok)
        self.assertIn(tok, self.gate._grants)
        self.assertEqual(len(tr.calls), 1)

    def test_root_and_deleted_items_cannot_be_targeted(self):
        od, tr, _s, _p = self.mk([jr(item("1", folder=True, root={})), jr(item("1", folder=True, root={})),
                                  jr(item("1", folder=True, root={})), jr(item("1", deleted={}))])
        t = od.tools
        for fn, args in ((t.onedrive_draft_delete, ("me", "root")), (t.onedrive_draft_rename, ("me", ITEM, "x")),
                         (t.onedrive_draft_share_link, ("me", ITEM)), (t.onedrive_draft_delete, ("me", ITEM))):
            with self.assertRaises((NotAllowed, ValueError)):
                fn(*args)

    def test_name_and_id_validation(self):
        self.put("a.txt")
        od, tr, _s, _p = self.mk([])
        t = od.tools
        for bad in ("", " x", "a/b", "a:b", "x.", "..", "a%b", "a\x00", "CON", 5):
            with self.assertRaises(ValueError):
                t.onedrive_draft_create_folder("me", "root", bad)
            with self.assertRaises(ValueError):
                t.onedrive_draft_rename("me", ITEM, bad)
            with self.assertRaises(ValueError):
                t.onedrive_draft_upload("me", "root", "a.txt", name=bad)
        for bad in ("", "a/b", "..", "me", None):
            with self.assertRaises(ValueError):
                t.onedrive_draft_delete("me", bad)
            with self.assertRaises(ValueError):
                t.onedrive_draft_create_folder("me", bad, "x")
        self.assertEqual(tr.calls, [])

    def test_target_must_be_folder(self):
        od, _t, _s, _p = self.mk([file_(), file_(), file_(), file_()])
        with self.assertRaises(ValueError):
            od.tools.onedrive_draft_create_folder("me", ITEM, "x")
        self.put("a.txt")
        with self.assertRaises(ValueError):
            od.tools.onedrive_draft_upload("me", ITEM, "a.txt")
        with self.assertRaises(ValueError):
            od.tools.onedrive_draft_move("me", ITEM, ITEM2)

    def test_draft_expires_and_discard(self):
        od, tr, _s, _p = self.mk([file_(), file_()])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.assertEqual(od.tools.onedrive_show_draft(d["draft_id"])["payload"]["name"], "a.txt")
        self.assertEqual(od.tools.onedrive_discard_draft(d["draft_id"]), {"discarded": True})
        self.assertEqual(od.tools.onedrive_discard_draft(d["draft_id"]), {"discarded": False})
        with self.assertRaises(DraftNotFound):
            od.tools.onedrive_show_draft(d["draft_id"])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.clock.advance(3601)
        with self.assertRaises(DraftStateError):
            od.tools.onedrive_apply_draft(d["draft_id"], "x")
        for bad in ("drf_zzzz", "../x", None, 5, "drf_000000000000"):
            with self.assertRaises(DraftNotFound):
                od.tools.onedrive_apply_draft(bad, "x")


class Approval(Base):
    def draft(self, od=None):
        od = od or self.od
        return od.tools.onedrive_draft_delete("me", ITEM)

    def setUp(self):
        super().setUp()
        self.od, self.tr, _s, _p = self.mk([file_()])

    def test_missing_wrong_and_truthy_approvals_refused(self):
        d = self.draft()
        for bad in (None, "", "nope", "appr_unknown", 1, True):
            with self.assertRaises(ApprovalRequired):
                self.od.tools.onedrive_apply_draft(d["draft_id"], bad)
        self.assertEqual(len(self.tr.calls), 1)

    def test_only_literal_true_approves(self):
        for val in (1, "yes", "True", [1], {"a": 1}, object()):
            od, tr, _s, _p = self.mk([file_()], approver=lambda *a, v=val: v)
            d = od.tools.onedrive_draft_delete("me", ITEM)
            with self.assertRaises(ApprovalRequired):
                od.tools.onedrive_apply_draft(d["draft_id"], "x")
            self.assertEqual(len(tr.calls), 1)
        od, tr, _s, _p = self.mk([file_(), (204, {}, b"")], approver=lambda *a: True)
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.assertTrue(od.tools.onedrive_apply_draft(d["draft_id"], "x")["applied"])

    def test_no_approver_or_crashing_approver_refuses(self):
        od, tr, _s, _p = self.mk([file_()], approver=None)
        d = od.tools.onedrive_draft_delete("me", ITEM)
        with self.assertRaises(ApprovalRequired):
            od.tools.onedrive_apply_draft(d["draft_id"], "x")

        def boom(*a):
            raise RuntimeError("secret appr_xyz")
        od, tr, _s, _p = self.mk([file_()], approver=boom)
        d = od.tools.onedrive_draft_delete("me", ITEM)
        with self.assertRaises(ApprovalRequired) as cm:
            od.tools.onedrive_apply_draft(d["draft_id"], "x")
        self.assertNotIn("appr_xyz", str(cm.exception))

    def test_token_bound_to_draft_hash_and_action(self):
        d = self.draft()
        other = self.gate.grant(d["draft_id"], "0" * 64, "apply")
        with self.assertRaises(ApprovalRequired):
            self.od.tools.onedrive_apply_draft(d["draft_id"], other)
        wrong_action = self.gate.grant(d["draft_id"], d["payload_sha256"], "send")
        with self.assertRaises(ApprovalRequired):
            self.od.tools.onedrive_apply_draft(d["draft_id"], wrong_action)
        self.assertEqual(len(self.tr.calls), 1)

    def test_token_expires_after_600s(self):
        d = self.draft()
        tok = self.ok(self.od, d)
        self.clock.advance(601)
        with self.assertRaises(ApprovalRequired):
            self.od.tools.onedrive_apply_draft(d["draft_id"], tok)
        self.assertEqual(len(self.tr.calls), 1)

    def test_single_use_and_no_double_apply(self):
        self.tr.responses.append((204, {}, b""))
        d = self.draft()
        tok = self.ok(self.od, d)
        r = self.od.tools.onedrive_apply_draft(d["draft_id"], tok)
        self.assertEqual((r["applied"], r["recycled"]), (True, True))
        with self.assertRaises(DraftStateError):
            self.od.tools.onedrive_apply_draft(d["draft_id"], self.ok(self.od, d))
        self.assertEqual([c["method"] for c in self.tr.calls], ["GET", "DELETE"])

    def test_token_for_one_draft_cannot_apply_another(self):
        self.tr.responses.append(file_())
        d1, d2 = self.draft(), self.draft()
        tok = self.ok(self.od, d1)
        with self.assertRaises(ApprovalRequired):
            self.od.tools.onedrive_apply_draft(d2["draft_id"], tok)
        self.assertEqual(len(self.tr.calls), 2)


class Apply(Base):
    def test_upload_new_file(self):
        self.put("a.txt", b"payload-123")
        od, tr, _s, _p = self.mk([folder(), jr(item("5", name="b.txt", size=11), 201)])
        d = od.tools.onedrive_draft_upload("me", "root", "a.txt", name="b.txt")
        self.assertEqual(d["payload"]["sha256"], hashlib.sha256(b"payload-123").hexdigest())
        self.assertNotIn("payload-123", json.dumps(d))
        r = od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        c = tr.last
        self.assertEqual((c["method"], c["body"]), ("PUT", b"payload-123"))
        self.assertTrue(c["url"].startswith(B + "/me/drive/items/root:/b.txt:/content?"))
        self.assertIn("%s=fail" % CONFLICT, c["url"])
        self.assertEqual(c["headers"]["Content-Type"], "application/octet-stream")
        self.assertEqual(r["item"]["name"], "b.txt")
        self.assertTrue(r["untrusted"])

    def test_upload_into_other_drive_folder(self):
        self.put("a.txt")
        od, tr, _s, _p = self.mk([folder(), jr(item("5"), 201)])
        d = od.tools.onedrive_draft_upload(DRIVE, FOLDER, "a.txt")
        od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertTrue(tr.last["url"].startswith(B + "/drives/%s/items/%s:/a.txt:/content" % (DRIVE, FOLDER)))

    def test_upload_name_with_spaces_and_unicode(self):
        self.put("r.txt", b"x")
        od, tr, _s, _p = self.mk([folder(), jr(item("5"), 201)])
        d = od.tools.onedrive_draft_upload("me", "root", "r.txt", name="caf\u00e9 plan #1.txt")
        od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertNotIn("#1", tr.last["url"])

    def test_upload_file_changed_after_draft_is_refused_without_consuming_token(self):
        p = self.put("a.txt", b"v1")
        od, tr, _s, _p = self.mk([folder()])
        d = od.tools.onedrive_draft_upload("me", "root", "a.txt")
        wr(p, b"v2-changed", "wb")
        tok = self.ok(od, d)
        with self.assertRaises(DraftStateError):
            od.tools.onedrive_apply_draft(d["draft_id"], tok)
        self.assertIn(tok, self.gate._grants)
        self.assertEqual(len(tr.calls), 1)

    def test_upload_source_restrictions(self):
        od, tr, _s, _p = self.mk([])
        t = od.tools
        self.put("ok.txt")
        outside = os.path.join(self.root, "outside.txt")
        wr(outside, "x")
        os.symlink(outside, os.path.join(self.up, "link.txt"))
        os.symlink(self.root, os.path.join(self.up, "dirlink"))
        self.put(".env", b"SECRET=1")
        self.put("id_rsa", b"k")
        self.put("big.bin", b"x" * 100)
        for bad in ("../outside.txt", "/etc/passwd", "link.txt", "dirlink/outside.txt", ".env", "id_rsa", "missing.txt", "", ".",
                    "a//b", "a\\b", "ok.txt/..", "up/../../x", None):
            with self.subTest(p=bad):
                with self.assertRaises((LocalPathError, ValueError)):
                    t.onedrive_draft_upload("me", "root", bad)
        od, tr, _s, _p = self.mk([], max_upload_bytes=50)
        with self.assertRaises(LocalPathError):
            od.tools.onedrive_draft_upload("me", "root", "big.bin")
        od, tr, _s, _p = self.mk([], upload_dir=None)
        with self.assertRaises(LocalPathError):
            od.tools.onedrive_draft_upload("me", "root", "ok.txt")
        os.mkdir(os.path.join(self.up, "d"))
        with self.assertRaises(LocalPathError):
            self.mk([])[0].tools.onedrive_draft_upload("me", "root", "d")
        self.assertEqual(tr.calls, [])

    def test_upload_conflict_is_failed_not_unknown_and_never_overwrites(self):
        self.put("a.txt")
        od, tr, _s, _p = self.mk([folder(), gerr(409, "nameAlreadyExists", code="nameAlreadyExists"), jr(item("5"), 201)])
        d = od.tools.onedrive_draft_upload("me", "root", "a.txt")
        with self.assertRaises(Conflict):
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertIn("%s=fail" % CONFLICT, tr.last["url"])
        self.assertNotIn("replace", tr.last["url"])
        self.assertEqual(od.core.drafts.get(d["draft_id"]).state["apply"], "failed")
        r = od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))          # retry needs a NEW approval
        self.assertTrue(r["applied"])

    def test_create_folder(self):
        od, tr, _s, _p = self.mk([folder(), jr(item("6", name="New", folder=True), 201)])
        d = od.tools.onedrive_draft_create_folder("me", "root", "New")
        r = od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertEqual(tr.last["url"], B + "/me/drive/root/children")
        self.assertEqual(tr.last["json"], {"name": "New", "folder": {}, CONFLICT: "fail"})
        self.assertTrue(r["item"]["is_folder"])

    def test_rename_sends_if_match(self):
        od, tr, _s, _p = self.mk([file_(), jr(item("1", name="b.txt"))])
        d = od.tools.onedrive_draft_rename("me", ITEM, "b.txt")
        od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        c = tr.last
        self.assertEqual((c["method"], c["json"]), ("PATCH", {"name": "b.txt"}))
        self.assertEqual(c["url"], B + "/me/drive/items/" + ITEM)
        self.assertEqual(c["headers"]["If-Match"], item("1")["eTag"])

    def test_rename_etag_conflict_means_not_executed(self):
        od, tr, _s, _p = self.mk([file_(), gerr(412, "etag mismatch")])
        d = od.tools.onedrive_draft_rename("me", ITEM, "b.txt")
        with self.assertRaises(Conflict):
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertEqual(od.core.drafts.get(d["draft_id"]).state["apply"], "failed")

    def test_move_resolves_root_and_blocks_self(self):
        od, tr, _s, _p = self.mk([file_(), jr(item("7", name="Root", folder=True, root={})), jr(item("1"))])
        d = od.tools.onedrive_draft_move("me", ITEM, "root", new_name="c.txt")
        self.assertEqual(d["payload"]["new_parent_id"], item("7")["id"])
        od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertEqual(tr.last["json"], {"parentReference": {"id": item("7")["id"]}, "name": "c.txt"})
        od, tr, _s, _p = self.mk([jr(item("1", folder=True)), jr(item("1", folder=True))])
        with self.assertRaises(ValueError):
            od.tools.onedrive_draft_move("me", ITEM, ITEM)

    def test_delete_goes_to_recycle_bin_only(self):
        od, tr, _s, _p = self.mk([file_(), (204, {}, b"")])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.assertIn("recycle bin", " ".join(d["warnings"]))
        r = od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        c = tr.last
        self.assertEqual((c["method"], c["url"]), ("DELETE", B + "/me/drive/items/" + ITEM))
        self.assertNotIn("permanent", c["url"].lower())
        self.assertEqual(c["headers"]["If-Match"], item("1")["eTag"])
        self.assertEqual((r["applied"], r["recycled"]), (True, True))

    def test_delete_folder_warns(self):
        od, tr, _s, _p = self.mk([jr(item("1", folder=True))])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.assertTrue(any("everything inside" in w for w in d["warnings"]))

    def test_server_error_on_write_is_unknown_and_never_auto_retried(self):
        od, tr, _s, _p = self.mk([file_(), gerr(503)])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        with self.assertRaises(ServerError) as cm:
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertTrue(cm.exception.uncertain)
        n = len(tr.calls)
        with self.assertRaises(DraftStateError) as cm:
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertIn("unknown", str(cm.exception))
        self.assertEqual(len(tr.calls), n)

    def test_throttled_write_retries_with_retry_after(self):
        od, tr, sleeps, _ = self.mk([file_(), gerr(429, headers={"Retry-After": "4"}), (204, {}, b"")])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        self.assertTrue(od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))["applied"])
        self.assertGreaterEqual(sleeps[0], 4)
        self.assertEqual([c["method"] for c in tr.calls], ["GET", "DELETE", "DELETE"])

    def test_throttle_longer_than_cap_is_reported_with_retry_after_and_not_unknown(self):
        od, tr, sleeps, _ = self.mk([file_(), gerr(429, headers={"Retry-After": "3600"})])
        d = od.tools.onedrive_draft_delete("me", ITEM)
        with self.assertRaises(RateLimited) as cm:
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        self.assertEqual(cm.exception.retry_after, 3600.0)
        self.assertEqual(sleeps, [])
        self.assertEqual(od.core.drafts.get(d["draft_id"]).state["apply"], "failed")


class ShareLinks(Base):
    def apply_link(self, **kw):
        od, tr, _s, _p = self.mk([file_(), jr({"link": {"type": "view", "scope": "organization",
                                                          "webUrl": "https://contoso.sharepoint.com/:t:/s/x/FAKELINK"}}, 201)],
                                 **kw.pop("cfg", {}))
        d = od.tools.onedrive_draft_share_link("me", ITEM, **kw)
        return od, tr, d, od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))

    def test_defaults_are_view_organization_and_keep_inherited_permissions(self):
        od, tr, d, r = self.apply_link()
        self.assertEqual(tr.last["json"], {"type": "view", "scope": "organization", "retainInheritedPermissions": True})
        self.assertEqual(tr.last["url"], B + "/me/drive/items/%s/createLink" % ITEM)
        self.assertTrue(r["sensitive"])
        self.assertTrue(r["link_url"].startswith("https://"))
        self.assertEqual(d["payload"]["scope"], "organization")

    def test_link_url_is_redacted_from_logs_and_errors(self):
        from tara_onedrive import redact
        self.assertNotIn("FAKELINK", redact("created https://contoso.sharepoint.com/:t:/s/x/FAKELINK ok"))

    def test_anonymous_refused_by_default(self):
        od, tr, _s, _p = self.mk([])
        for kw in ({"scope": "anonymous"}, {"scope": "anonymous", "acknowledge_anonymous": True, "expires_days": 3}):
            with self.assertRaises(NotAllowed):
                od.tools.onedrive_draft_share_link("me", ITEM, **kw)
        self.assertEqual(tr.calls, [])

    def test_anonymous_needs_config_ack_and_short_expiry(self):
        od, tr, _s, _p = self.mk([file_()], allow_anonymous_links=True, max_anonymous_days=7)
        with self.assertRaises(NotAllowed):
            od.tools.onedrive_draft_share_link("me", ITEM, scope="anonymous", expires_days=3)
        for days in (None, 8, 365):
            with self.assertRaises(ValueError):
                od.tools.onedrive_draft_share_link("me", ITEM, scope="anonymous", acknowledge_anonymous=True, expires_days=days)
        d = od.tools.onedrive_draft_share_link("me", ITEM, scope="anonymous", acknowledge_anonymous=True, expires_days=3)
        self.assertTrue(any("ANONYMOUS" in w for w in d["warnings"]))

    def test_expiry_is_computed_from_the_clock_at_apply(self):
        od, tr, _s, _p = self.mk([file_(), jr({"link": {"webUrl": "https://x.sharepoint.com/l"}}, 201)],
                                 allow_anonymous_links=True)
        d = od.tools.onedrive_draft_share_link("me", ITEM, scope="anonymous", acknowledge_anonymous=True, expires_days=2,
                                               link_type="edit")
        r = od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))
        want = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(self.clock.t + 2 * 86400))
        self.assertEqual(tr.last["json"]["expirationDateTime"], want)
        self.assertEqual((tr.last["json"]["type"], tr.last["json"]["scope"]), ("edit", "anonymous"))
        self.assertEqual(r["expires"], want)

    def test_arg_validation(self):
        od, tr, _s, _p = self.mk([])
        for kw in ({"link_type": "embed"}, {"link_type": "owner"}, {"scope": "users"}, {"scope": "public"}, {"expires_days": 0},
                   {"expires_days": 366}, {"expires_days": True}, {"expires_days": "3"}):
            with self.assertRaises(ValueError):
                od.tools.onedrive_draft_share_link("me", ITEM, **kw)
        self.assertEqual(tr.calls, [])

    def test_edit_link_warns(self):
        od, tr, _s, _p = self.mk([file_()])
        d = od.tools.onedrive_draft_share_link("me", ITEM, link_type="edit")
        self.assertTrue(any("EDIT" in w for w in d["warnings"]))

    def test_response_without_link_is_invalid(self):
        od, tr, _s, _p = self.mk([file_(), jr({"link": {"webUrl": "javascript:alert(1)"}}, 201)])
        d = od.tools.onedrive_draft_share_link("me", ITEM)
        with self.assertRaises(InvalidResponse):
            od.tools.onedrive_apply_draft(d["draft_id"], self.ok(od, d))


if __name__ == "__main__":
    unittest.main()
