"""Write drafts + approval-gated apply. Mocked Box only: no live calls."""
import hashlib
import json
import os
import threading
import unittest

from tests.helpers import CONTENT, LINK, World, approve, err, make, ok, tmpdir
from tara_box import (ApprovalDenied, ApprovalGate, BoxConfig, BoxError, Conflict, DraftNotFound, DraftStateError,
                      NotEnabled, OutOfScope, PreconditionFailed, TooLarge, UncertainWrite, WritesDisabled)

BODY = b"new upload body\n"


def setup(**kw):
    d = tmpdir()
    with open(os.path.join(d, "up.txt"), "wb") as fh:
        fh.write(BODY)
    w, t, wr, cfg, gate, sl = make(writes=True, upload_dir=d, **kw)
    return w, t, wr, gate, d


def run(wr, gate, draft):
    return wr.apply(draft["draft_id"], approve(gate, draft))


class Gate(unittest.TestCase):
    def test_drafting_makes_no_write_call(self):
        w, t, wr, gate, d = setup()
        wr.draft_rename("100", "file", "renamed.txt")
        wr.draft_trash("100", "file")
        wr.draft_create_folder("New", "10")
        wr.draft_shared_link("100", "file")
        wr.draft_upload("up.txt", "10")
        self.assertEqual(w.writes(), [])

    def test_apply_needs_writes_enabled(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        wr.config.writes_enabled = False
        with self.assertRaises(WritesDisabled):
            run(wr, gate, dr)
        self.assertEqual(w.writes(), [])

    def test_connector_disabled(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        wr.config.enabled = False
        with self.assertRaises(NotEnabled):
            run(wr, gate, dr)
        with self.assertRaises(NotEnabled):
            wr.draft_rename("100", "file", "n.txt")

    def test_no_approval_or_garbage_token(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        for tok in (None, "", "appr_nope", 5, True):
            with self.assertRaises(ApprovalDenied):
                wr.apply(dr["draft_id"], tok)
        self.assertEqual(w.writes(), [])

    def test_approver_must_return_literal_true(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        for val in ("yes", 1, [1], {"ok": 1}, "True", None):
            wr.approver = lambda *a, v=val: v
            with self.assertRaises(ApprovalDenied, msg=repr(val)):
                wr.apply(dr["draft_id"], "x")
        self.assertEqual(w.writes(), [])
        wr.approver = lambda *a: True
        wr.apply(dr["draft_id"], "x")
        self.assertEqual(len(w.writes()), 1)

    def test_token_is_single_use(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        tok = approve(gate, dr)
        wr.apply(dr["draft_id"], tok)
        with self.assertRaises(DraftStateError):
            wr.apply(dr["draft_id"], tok)
        self.assertEqual(len(w.writes()), 1)
        self.assertFalse(gate(dr["draft_id"], tok, {"payload_sha256": dr["payload_sha256"], "action": "apply"}))

    def test_token_expires_after_600s(self):
        now = [1000.0]
        g = ApprovalGate(clock=lambda: now[0])
        w, t, wr, gate, d = setup()
        wr.approver = g
        dr = wr.draft_rename("100", "file", "n.txt")
        tok = g.grant(dr["draft_id"], dr["payload_sha256"])
        now[0] += 601
        with self.assertRaises(ApprovalDenied):
            wr.apply(dr["draft_id"], tok)
        tok2 = g.grant(dr["draft_id"], dr["payload_sha256"])
        now[0] += 599
        wr.apply(dr["draft_id"], tok2)

    def test_gate_ttl_is_capped_at_600(self):
        self.assertEqual(ApprovalGate(ttl=99999).ttl, 600)

    def test_token_bound_to_draft_and_hash(self):
        w, t, wr, gate, d = setup()
        d1 = wr.draft_rename("100", "file", "a.txt")
        d2 = wr.draft_rename("100", "file", "b.txt")
        tok = approve(gate, d1)
        with self.assertRaises(ApprovalDenied):
            wr.apply(d2["draft_id"], tok)           # wrong draft: not consumed
        wr.apply(d1["draft_id"], tok)               # still valid for the right draft
        tok2 = gate.grant(d2["draft_id"], "0" * 64)
        with self.assertRaises(ApprovalDenied):
            wr.apply(d2["draft_id"], tok2)          # wrong content hash
        with self.assertRaises(ValueError):
            gate.grant(d2["draft_id"], None)

    def test_mutated_payload_invalidates_token(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "a.txt")
        tok = approve(gate, dr)
        wr.store.get(dr["draft_id"]).payload["new_name"] = "evil.txt"
        with self.assertRaises(ApprovalDenied):
            wr.apply(dr["draft_id"], tok)
        self.assertEqual(w.writes(), [])

    def test_token_bound_to_action(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "a.txt")
        with self.assertRaises(ApprovalDenied):
            wr.apply(dr["draft_id"], approve(gate, dr, action="show"))

    def test_unknown_draft_and_expiry(self):
        w, t, wr, gate, d = setup()
        for bad in ("drf_000000000000", "x", None, "drf_000000000000\n"):
            with self.assertRaises(DraftNotFound):
                wr.show_draft(bad)
        now = [0.0]
        wr.store._clock = lambda: now[0]
        dr = wr.draft_rename("100", "file", "a.txt")
        now[0] = 4000
        with self.assertRaises(DraftStateError):
            wr.show_draft(dr["draft_id"])

    def test_discard(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "a.txt")
        self.assertTrue(wr.discard_draft(dr["draft_id"])["discarded"])
        with self.assertRaises(DraftNotFound):
            wr.show_draft(dr["draft_id"])

    def test_concurrent_apply_writes_once(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "a.txt")
        toks = [approve(gate, dr) for _ in range(6)]
        out = []

        def go(tok):
            try:
                wr.apply(dr["draft_id"], tok)
                out.append("ok")
            except BoxError as e:
                out.append(e.code)
        th = [threading.Thread(target=go, args=(x,)) for x in toks]
        [x.start() for x in th]
        [x.join() for x in th]
        self.assertEqual(out.count("ok"), 1)
        self.assertEqual(len(w.writes()), 1)


class Actions(unittest.TestCase):
    def test_rename_request_shape(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "renamed.txt")
        self.assertTrue(dr["untrusted"])
        res = run(wr, gate, dr)
        self.assertTrue(res["applied"])
        c = w.writes()[0]
        self.assertEqual((c["method"], c["path"], c["host"]), ("PUT", "/2.0/files/100", "api.box.com"))
        self.assertEqual(c["headers"]["If-Match"], "e1")
        self.assertEqual(json.loads(c["body"]), {"name": "renamed.txt"})
        self.assertEqual(wr.store.get(dr["draft_id"]).state["apply"], "done")

    def test_move_and_folder_move(self):
        w, t, wr, gate, d = setup()
        run(wr, gate, wr.draft_move("100", "file", "12"))
        c = w.writes()[0]
        self.assertEqual(json.loads(c["body"]), {"parent": {"id": "12"}})
        self.assertEqual(c["headers"]["If-Match"], "e1")
        run(wr, gate, wr.draft_move("11", "folder", "12"))
        self.assertEqual(w.writes()[1]["path"], "/2.0/folders/11")

    def test_move_outside_scope_refused_at_draft_time(self):
        w, t, wr, gate, d = setup()
        with self.assertRaises(OutOfScope):
            wr.draft_move("100", "file", "20")
        with self.assertRaises(OutOfScope):
            wr.draft_move("200", "file", "12")
        with self.assertRaises(OutOfScope):
            wr.draft_copy("100", "file", "0")
        self.assertEqual(w.writes(), [])

    def test_copy_has_no_if_match_and_optional_name(self):
        w, t, wr, gate, d = setup()
        run(wr, gate, wr.draft_copy("100", "file", "12", "copy.txt"))
        c = w.writes()[0]
        self.assertEqual((c["method"], c["path"]), ("POST", "/2.0/files/100/copy"))
        self.assertEqual(json.loads(c["body"]), {"parent": {"id": "12"}, "name": "copy.txt"})
        run(wr, gate, wr.draft_copy("11", "folder", "12"))
        self.assertEqual(w.writes()[1]["path"], "/2.0/folders/11/copy")
        self.assertEqual(json.loads(w.writes()[1]["body"]), {"parent": {"id": "12"}})

    def test_create_folder(self):
        w, t, wr, gate, d = setup()
        run(wr, gate, wr.draft_create_folder("New Folder", "10"))
        c = w.writes()[0]
        self.assertEqual((c["method"], c["path"]), ("POST", "/2.0/folders"))
        self.assertEqual(json.loads(c["body"]), {"name": "New Folder", "parent": {"id": "10"}})
        with self.assertRaises(OutOfScope):
            wr.draft_create_folder("X", "20")

    def test_trash_is_recoverable_delete_with_if_match_and_no_recursive(self):
        w, t, wr, gate, d = setup()
        w.write_response = (204, {}, b"")
        res = run(wr, gate, wr.draft_trash("100", "file"))
        self.assertTrue(res["result"]["recoverable"])
        c = w.writes()[0]
        self.assertEqual((c["method"], c["path"], c["q"]), ("DELETE", "/2.0/files/100", {}))
        self.assertEqual(c["headers"]["If-Match"], "e1")
        run(wr, gate, wr.draft_trash("11", "folder"))
        self.assertEqual(w.writes()[1]["q"], {})
        self.assertFalse([c for c in w.calls if "trash" in c["path"]])

    def test_name_validation_at_draft_time(self):
        w, t, wr, gate, d = setup()
        for bad in ("", "a/b", "..", " x"):
            with self.assertRaises(ValueError):
                wr.draft_rename("100", "file", bad)
            with self.assertRaises(ValueError):
                wr.draft_create_folder(bad, "10")
        with self.assertRaises(ValueError):
            wr.draft_copy("100", "file", "12", "a/b")
        with self.assertRaises(ValueError):
            wr.draft_trash("100", "image")

    def test_conflict_is_not_retried_or_renamed(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_create_folder("Dup", "10")
        w.write_response = err(409, "item_name_in_use", "exists")
        with self.assertRaises(Conflict):
            run(wr, gate, dr)
        self.assertEqual(len(w.writes()), 1)
        self.assertEqual(wr.store.get(dr["draft_id"]).state["apply"], "failed")

    def test_failed_draft_needs_new_approval_and_can_retry(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        w.write_response = err(403, "access_denied_insufficient_permissions", "no")
        with self.assertRaises(BoxError):
            run(wr, gate, dr)
        with self.assertRaises(ApprovalDenied):
            wr.apply(dr["draft_id"], "reused-or-guessed")
        w.write_response = None
        run(wr, gate, dr)
        self.assertEqual(len(w.writes()), 2)


class Etag(unittest.TestCase):
    def test_changed_before_apply_blocks_write(self):
        w, t, wr, gate, d = setup()
        for make_draft in (lambda: wr.draft_rename("100", "file", "n.txt"), lambda: wr.draft_move("100", "file", "12"),
                           lambda: wr.draft_trash("100", "file"), lambda: wr.draft_shared_link("100", "file"),
                           lambda: wr.draft_copy("100", "file", "12"), lambda: wr.draft_new_version("100", "up.txt")):
            w.items[("file", "100")]["etag"] = "e1"
            dr = make_draft()
            w.items[("file", "100")]["etag"] = "e99"
            with self.assertRaises(PreconditionFailed):
                run(wr, gate, dr)
        self.assertEqual(w.writes(), [])

    def test_server_412_is_final(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        w.write_response = err(412, "precondition_failed", "etag")
        with self.assertRaises(PreconditionFailed):
            run(wr, gate, dr)
        self.assertEqual(len(w.writes()), 1)

    def test_item_moved_out_of_scope_before_apply(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        w.items[("file", "100")]["parent"] = {"id": "20", "name": "Private"}
        w.items[("file", "100")]["path_collection"] = {"entries": [{"id": "20", "type": "folder", "name": "Private"}]}
        with self.assertRaises(OutOfScope):
            run(wr, gate, dr)
        self.assertEqual(w.writes(), [])


class Uncertain(unittest.TestCase):
    def test_500_marks_unknown_and_never_retries(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        w.write_response = err(500)
        with self.assertRaises(UncertainWrite):
            run(wr, gate, dr)
        w.write_response = None
        self.assertEqual(len(w.writes()), 1)
        with self.assertRaises(DraftStateError) as cm:
            run(wr, gate, dr)
        self.assertIn("UNKNOWN", str(cm.exception))
        self.assertEqual(len(w.writes()), 1)

    def test_network_error_marks_unknown(self):
        from tara_box import TransportError
        w, t, wr, gate, d = setup()
        dr = wr.draft_create_folder("X", "10")
        w.overrides.append(("POST", r"/2\.0/folders\?", TransportError("t")))
        with self.assertRaises(UncertainWrite):
            run(wr, gate, dr)
        self.assertEqual(wr.store.get(dr["draft_id"]).state["apply"], "unknown")

    def test_unreadable_success_body_is_unknown(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_rename("100", "file", "n.txt")
        w.write_response = (200, {}, b"<html>")
        with self.assertRaises(UncertainWrite):
            run(wr, gate, dr)


class SharedLinks(unittest.TestCase):
    def test_default_is_collaborators_only(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_shared_link("100", "file")
        self.assertEqual(dr["payload"]["access"], "collaborators")
        res = run(wr, gate, dr)
        c = w.writes()[0]
        self.assertEqual(json.loads(c["body"]), {"shared_link": {"access": "collaborators"}})
        self.assertEqual(c["headers"]["If-Match"], "e1")
        self.assertEqual(c["q"]["fields"], ["id,type,name,etag,shared_link"])
        self.assertEqual(res["result"]["access"], "collaborators")
        self.assertEqual(res["result"]["url"], LINK)
        self.assertNotIn("exposure_warning", res["result"])

    def test_open_is_impossible(self):
        w, t, wr, gate, d = setup(allow_company_links=True)
        for acc in ("open", "public", "anyone", "OPEN", "", None, "Collaborators"):
            with self.assertRaises(ValueError, msg=acc):
                wr.draft_shared_link("100", "file", access=acc)
        self.assertEqual(w.writes(), [])

    def test_company_needs_config(self):
        w, t, wr, gate, d = setup()
        with self.assertRaises(ValueError):
            wr.draft_shared_link("100", "file", access="company")
        w2, t2, wr2, gate2, d2 = setup(allow_company_links=True)
        run(wr2, gate2, wr2.draft_shared_link("100", "file", access="company", expires_at="2030-01-01T00:00:00Z", can_download=False))
        self.assertEqual(json.loads(w2.writes()[0]["body"]), {"shared_link": {"access": "company", "unshared_at": "2030-01-01T00:00:00Z",
                                                                             "permissions": {"can_download": False}}})

    def test_bad_options(self):
        w, t, wr, gate, d = setup()
        with self.assertRaises(ValueError):
            wr.draft_shared_link("100", "file", expires_at="soon")
        with self.assertRaises(ValueError):
            wr.draft_shared_link("100", "file", can_download="yes")
        with self.assertRaises(ValueError):
            wr.draft_shared_link("100", "file", remove="yes")

    def test_remove(self):
        w, t, wr, gate, d = setup()
        w.write_response = ok({"id": "100", "type": "file", "etag": "e3", "shared_link": None})
        res = run(wr, gate, wr.draft_shared_link("100", "file", remove=True))
        self.assertEqual(json.loads(w.writes()[0]["body"]), {"shared_link": None})
        self.assertTrue(res["result"]["link_removed"])

    def test_open_link_reported_by_box_is_flagged(self):
        w, t, wr, gate, d = setup()
        w.write_response = ok({"id": "100", "type": "file", "etag": "e3", "shared_link": {"url": LINK, "access": "collaborators", "effective_access": "open"}})
        res = run(wr, gate, wr.draft_shared_link("100", "file"))
        self.assertIn("exposure_warning", res["result"])

    def test_link_url_not_in_draft_or_reads(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_shared_link("100", "file")
        self.assertNotIn(LINK, str(dr))
        run(wr, gate, dr)
        w.items[("file", "100")]["shared_link"] = {"url": LINK, "access": "collaborators"}
        self.assertNotIn(LINK, str(t.file_info("100")))


class Uploads(unittest.TestCase):
    def test_upload_request_shape(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_upload("up.txt", "10", name="Report v2.txt")
        self.assertEqual(dr["payload"]["sha1"], hashlib.sha1(BODY).hexdigest())
        self.assertNotIn(d, str(dr))   # no absolute local path in the draft
        w.write_response = ok({"entries": [{"id": "300", "type": "file", "name": "Report v2.txt", "etag": "0"}]}, 201)
        res = run(wr, gate, dr)
        c = w.writes()[0]
        self.assertEqual((c["method"], c["host"], c["path"]), ("POST", "upload.box.com", "/api/2.0/files/content"))
        self.assertEqual(c["headers"]["Content-MD5"], hashlib.sha1(BODY).hexdigest())
        self.assertNotIn("If-Match", c["headers"])
        self.assertIn(b'"name":"Report v2.txt"', c["body"])
        self.assertIn(b'"parent":{"id":"10"}', c["body"])
        self.assertIn(BODY, c["body"])
        self.assertEqual(res["result"]["id"], "300")

    def test_upload_409_never_overwrites(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_upload("up.txt", "10")
        w.write_response = err(409, "item_name_in_use", "dup")
        with self.assertRaises(Conflict):
            run(wr, gate, dr)
        self.assertEqual(len(w.writes()), 1)

    def test_new_version(self):
        w, t, wr, gate, d = setup()
        run(wr, gate, wr.draft_new_version("100", "up.txt"))
        c = w.writes()[0]
        self.assertEqual(c["path"], "/api/2.0/files/100/content")
        self.assertEqual(c["headers"]["If-Match"], "e1")

    def test_local_file_changed_after_draft(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_upload("up.txt", "10")
        with open(os.path.join(d, "up.txt"), "ab") as fh:
            fh.write(b"tampered")
        with self.assertRaises(PreconditionFailed):
            run(wr, gate, dr)
        self.assertEqual(w.writes(), [])

    def test_local_path_rules(self):
        w, t, wr, gate, d = setup()
        outside = os.path.join(os.path.dirname(d), "outside_" + os.path.basename(d))
        with open(outside, "wb") as fh:
            fh.write(b"x")
        os.symlink(outside, os.path.join(d, "lnk.txt"))
        os.mkdir(os.path.join(d, "sub"))
        for name in ("../" + os.path.basename(outside), "/etc/passwd", "lnk.txt", "sub", "missing.txt", "", "a/../../x", None):
            with self.assertRaises((ValueError, OutOfScope), msg=name):
                wr.draft_upload(name, "10")
        os.unlink(outside)

    def test_secret_looking_names_refused(self):
        w, t, wr, gate, d = setup()
        for n in (".env", "id_rsa", "server.pem", "my_password_list.txt", "api_token.txt", "vault.kdbx", ".netrc"):
            with open(os.path.join(d, n), "wb") as fh:
                fh.write(b"x")
            with self.assertRaises(OutOfScope, msg=n):
                wr.draft_upload(n, "10")

    def test_size_cap_and_no_upload_dir(self):
        w, t, wr, gate, d = setup(max_upload_bytes=4)
        with self.assertRaises(TooLarge):
            wr.draft_upload("up.txt", "10")
        w2, t2, wr2, cfg, gate2, _ = make(writes=True)
        with self.assertRaises(NotEnabled):
            wr2.draft_upload("up.txt", "10")

    def test_upload_destination_out_of_scope(self):
        w, t, wr, gate, d = setup()
        with self.assertRaises(OutOfScope):
            wr.draft_upload("up.txt", "20")

    def test_upload_write_failure_500_unknown(self):
        w, t, wr, gate, d = setup()
        dr = wr.draft_upload("up.txt", "10")
        w.write_response = err(503)
        with self.assertRaises(UncertainWrite):
            run(wr, gate, dr)
        self.assertEqual(len(w.writes()), 1)


class Registry(unittest.TestCase):
    def test_write_tools_only_when_enabled(self):
        from tara_box import build_tool_registry, call_tool, create_box
        w, t, wr, gate, d = setup()
        reg = build_tool_registry(t, wr)
        self.assertIn("box_apply_draft", reg)
        self.assertIn("box_draft_shared_link", reg)
        self.assertEqual(len(reg), 20)
        off = build_tool_registry(t, None)
        self.assertNotIn("box_apply_draft", off)
        cfg = BoxConfig(enabled=True, allowed_folder_ids=("10",))
        reg2, parts = create_box(cfg, token_provider=lambda refresh=False: "x", transport=w)
        self.assertIsNone(parts["writer"])
        self.assertNotIn("box_draft_trash", reg2)
        cfg3 = BoxConfig(enabled=True, writes_enabled=True, allowed_folder_ids=("10",))
        reg3, parts3 = create_box(cfg3, token_provider=lambda refresh=False: "x", transport=w)
        self.assertIn("box_draft_trash", reg3)
        r = call_tool(reg3, "box_draft_rename", {"item_id": "100", "item_type": "file", "new_name": "q.txt"})
        self.assertFalse(r["isError"])
        bad = call_tool(reg3, "box_apply_draft", {"draft_id": r["result"]["draft_id"], "approval": "guess"})
        self.assertEqual(bad["error"]["type"], "approval_denied")
        self.assertEqual(w.writes(), [])
        self.assertEqual(call_tool(reg3, "box_draft_shared_link", {"item_id": "100", "item_type": "file", "access": "open"})["error"]["type"], "invalid_arguments")


if __name__ == "__main__":
    unittest.main()
