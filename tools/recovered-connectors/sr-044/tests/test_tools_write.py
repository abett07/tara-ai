import unittest

from tara_browser.errors import (ApprovalRequired, CDPTimeout, DomainNotAllowed, DraftNotFound, DraftStateError,
                                 ElementNotFound, InvalidUrl, PrivateHostBlocked, RefusedAction, SensitiveField,
                                 StaleElement, TabOffAllowList, TooLarge, WritesDisabled)

from .helpers import approve, el, make

LINK = el("a", "Docs", "body:2>a:1", href="https://alpha.example/docs", role="link")
OFF = el("a", "Out", "body:2>a:2", href="https://evil.example/x", role="link")
MAIL = el("a", "Mail", "body:2>a:3", href="mailto:a@b.example", role="link")
SAVE = el("button", "Save", "body:2>button:4")
SUBJ = el("input", "Subject", "body:2>input:5", editable=True, type="text")
MSG = el("textarea", "Message", "body:2>textarea:6", editable=True)
PW = el("input", "Password", "body:2>input:7", editable=True, type="password")
FILE = el("input", "Upload", "body:2>input:8", type="file")
LOGIN = el("button", "Sign in", "body:2>form:9>button:1", form_fields=[{"type": "text", "name": "user"}, {"type": "password", "name": "pw"}])
POST = el("button", "Post", "body:2>form:10>button:1", form_fields=[{"type": "text", "name": "title"}])
DIS = el("button", "Nope", "body:2>button:11", disabled=True)
ALL = [LINK, OFF, MAIL, SAVE, SUBJ, MSG, PW, FILE, LOGIN, POST, DIS]


def setup(**kw):
    t, drv, ops, gate, clock = make(elements=ALL, **kw)
    s = t.snapshot()
    refs = {e["name"]: e["ref"] for e in s["elements"]}
    return t, drv, ops, gate, clock, refs


def apply(t, gate, d, action):
    return t.apply_draft(d["draft_id"], approve(gate, d, action))


class TestDraftsAreLocal(unittest.TestCase):
    def test_drafting_never_touches_the_browser(self):
        t, drv, ops, gate, clock, r = setup()
        n = len(drv.calls)
        c = t.draft_click(r["Save"])
        t.draft_type(r["Subject"], "hi")
        t.draft_submit(r["Post"])
        t.draft_navigate("https://other.example/")
        self.assertEqual(drv.calls[n:], [])
        self.assertEqual([c[0] for c in ops.calls if c[0] in ("focus", "submit")], [])
        self.assertIn("Nothing happens", c["note"])
        self.assertEqual(t.show_draft(c["draft_id"])["payload"]["element"]["name"], "Save")

    def test_type_draft_shows_the_exact_text_to_the_user(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_type(r["Message"], "line1\nline2")
        self.assertEqual(d["payload"]["text"], "line1\nline2")
        self.assertEqual(d["payload"]["host"], "alpha.example")

    def test_refs_and_ids_validated(self):
        t, drv, ops, gate, clock, r = setup()
        for bad in ("e99", "x", "e1;alert(1)", None, 5):
            with self.assertRaises(ElementNotFound):
                t.draft_click(bad)
        for bad in ("../x", "drf_1", None, "drf_zzzzzzzzzzzz"):
            with self.assertRaises(DraftNotFound):
                t.show_draft(bad)

    def test_stale_snapshot(self):
        t, drv, ops, gate, clock, r = setup()
        drv.tabs["T1"]["url"] = "https://alpha.example/other"
        with self.assertRaises(StaleElement):
            t.draft_click(r["Save"])
        t2, *_ = make()
        with self.assertRaises(ElementNotFound):
            t2.draft_click("e1")

    def test_discard_expiry_and_limit(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_click(r["Save"])
        self.assertTrue(t.discard_draft(d["draft_id"])["discarded"])
        self.assertFalse(t.discard_draft(d["draft_id"])["discarded"])
        d = t.draft_click(r["Save"])
        clock.t += 3601
        with self.assertRaises(DraftStateError):
            t.show_draft(d["draft_id"])
        t3, *_ = setup()
        t3.drafts.max_drafts = 2
        t3.draft_click("e4")
        t3.draft_click("e4")
        with self.assertRaises(DraftStateError):
            t3.draft_click("e4")


class TestDraftRefusals(unittest.TestCase):
    def setUp(self):
        self.t, self.drv, self.ops, self.gate, self.clock, self.r = setup()

    def test_click_refusals(self):
        t, r = self.t, self.r
        with self.assertRaises(DomainNotAllowed):
            t.draft_click(r["Out"])
        with self.assertRaises(RefusedAction):
            t.draft_click(r["Mail"])
        with self.assertRaises(RefusedAction):
            t.draft_click(r["Upload"])
        with self.assertRaises(RefusedAction):
            t.draft_click(r["Nope"])
        with self.assertRaises(SensitiveField):
            t.draft_click(r["Sign in"])
        t.draft_click(r["Docs"])
        t.draft_click(r["Save"])
        t.draft_click(r["Post"])

    def test_type_refusals(self):
        t, r = self.t, self.r
        with self.assertRaises(SensitiveField):
            t.draft_type(r["Password"], "x")
        for text in ("4111 1111 1111 1111", "123-45-6789"):
            with self.assertRaises(SensitiveField):
                t.draft_type(r["Subject"], text)
        with self.assertRaises(RefusedAction):
            t.draft_type(r["Save"], "x")
        with self.assertRaises(RefusedAction):
            t.draft_type(r["Upload"], "x")
        with self.assertRaises(RefusedAction):
            t.draft_type(r["Subject"], "a\nb")                  # newline in a single-line field
        with self.assertRaises(RefusedAction):
            t.draft_type(r["Subject"], "a\x07b")
        with self.assertRaises(RefusedAction):
            t.draft_type(r["Subject"], "a\u202eb")
        with self.assertRaises(ValueError):
            t.draft_type(r["Subject"], "")
        with self.assertRaises(ValueError):
            t.draft_type(r["Subject"], 5)
        with self.assertRaises(TooLarge):
            t.draft_type(r["Subject"], "x" * 3000)
        t.draft_type(r["Message"], "ok\nfine")

    def test_sensitive_by_autocomplete_name_and_label(self):
        for kw in ({"autocomplete": "cc-number"}, {"autocomplete": "one-time-code"}, {"nameAttr": "otp"},
                   {"aria": "Card number"}, {"placeholder": "CVV"}, {"id": "ssn"}):
            t, drv, ops, gate, clock = make(elements=[el("input", "Field", "body:2>input:1", editable=True, type="text", **kw)])
            ref = {e["name"]: e["ref"] for e in t.snapshot()["elements"]}["Field"]
            with self.assertRaises(SensitiveField, msg=str(kw)):
                t.draft_type(ref, "abc")

    def test_submit_refusals(self):
        t, r = self.t, self.r
        with self.assertRaises(SensitiveField):
            t.draft_submit(r["Sign in"])
        with self.assertRaises(RefusedAction):
            t.draft_submit(r["Save"])
        with self.assertRaises(RefusedAction):
            t.draft_submit(r["Nope"])
        t.draft_submit(r["Post"])

    def test_navigate_refusals(self):
        t = self.t
        with self.assertRaises(RefusedAction):
            t.draft_navigate("https://alpha.example/")
        with self.assertRaises(PrivateHostBlocked):
            t.draft_navigate("http://localhost/")
        with self.assertRaises(PrivateHostBlocked):
            t.draft_navigate("http://10.1.2.3/")
        with self.assertRaises(InvalidUrl):
            t.draft_navigate("file:///etc/passwd")
        with self.assertRaises(InvalidUrl):
            t.draft_navigate("https://user:pw@other.example/")


class TestApprovalGate(unittest.TestCase):
    def test_writes_disabled_by_default_switch(self):
        t, drv, ops, gate, clock, r = setup(cfg_kw={"writes_enabled": False})
        d = t.draft_click(r["Save"])
        with self.assertRaises(WritesDisabled):
            apply(t, gate, d, "apply_click")
        self.assertNotIn("click", drv.names())

    def test_no_approver_or_bad_approver(self):
        for appr in (None, lambda *a: "yes", lambda *a: 1, lambda *a: None, lambda *a: (_ for _ in ()).throw(RuntimeError("boom"))):
            t, drv, ops, gate, clock, r = setup(cfg_kw={"approver": appr})
            d = t.draft_click(r["Save"])
            with self.assertRaises(ApprovalRequired):
                t.apply_draft(d["draft_id"], "appr_whatever")
            self.assertNotIn("click", drv.names())

    def test_only_literal_true_approves(self):
        t, drv, ops, gate, clock, r = setup(cfg_kw={"approver": lambda *a: True})
        d = t.draft_click(r["Save"])
        self.assertTrue(t.apply_draft(d["draft_id"])["ok"])

    def test_token_is_bound_single_use_and_expires(self):
        t, drv, ops, gate, clock, r = setup()
        a, b = t.draft_click(r["Save"]), t.draft_click(r["Docs"])
        tok = approve(gate, a, "apply_click")
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(b["draft_id"], tok)                  # token for another draft
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(a["draft_id"], approve(gate, a, "apply_type"))   # wrong action
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(a["draft_id"], gate.grant(a["draft_id"], "0" * 64, "apply_click"))   # wrong content hash
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(a["draft_id"], None)
        self.assertNotIn("click", drv.names())
        self.assertTrue(t.apply_draft(a["draft_id"], tok)["ok"])     # not consumed by the failed attempts
        with self.assertRaises(DraftStateError):
            t.apply_draft(a["draft_id"], tok)                      # already done
        stale = approve(gate, b, "apply_click")
        clock.t += 601
        with self.assertRaises(ApprovalRequired):
            t.apply_draft(b["draft_id"], stale)                    # expired after 600 s
        self.assertEqual(drv.names().count("click"), 1)


class TestApplyElement(unittest.TestCase):
    def test_click_clicks_the_centre_and_reports(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_click(r["Save"])
        res = apply(t, gate, d, "apply_click")
        self.assertEqual(res["action"], "click")
        self.assertIn(("click", "T1", 60.0, 20.0), drv.calls)
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_click": "done"})
        with self.assertRaises(ElementNotFound):
            t.draft_click(r["Save"])                                  # snapshot invalidated by the action

    def test_changed_or_missing_element_is_refused_before_approval_is_used(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_click(r["Save"])
        tok = approve(gate, d, "apply_click")
        ops.elements[3] = dict(SAVE, name="Delete everything")
        with self.assertRaises(StaleElement):
            t.apply_draft(d["draft_id"], tok)
        ops.elements[3] = dict(SAVE, tag="div")
        with self.assertRaises(StaleElement):
            t.apply_draft(d["draft_id"], tok)
        ops.elements.pop(3)
        with self.assertRaises(ElementNotFound):
            t.apply_draft(d["draft_id"], tok)
        ops.elements.insert(3, SAVE)
        self.assertTrue(t.apply_draft(d["draft_id"], tok)["ok"])      # the token was never consumed

    def test_covered_hidden_or_offscreen_elements_are_not_clicked(self):
        for change in ({"_nohit": True}, {"visible": False}, {"rect": {"x": 5000, "y": 5, "w": 10, "h": 10, "vw": 800, "vh": 600}},
                       {"rect": {"x": 5, "y": 5, "w": 0, "h": 0, "vw": 800, "vh": 600}}):
            t, drv, ops, gate, clock, r = setup()
            d = t.draft_click(r["Save"])
            ops.elements[3] = dict(SAVE, **change)
            with self.assertRaises(RefusedAction, msg=str(change)):
                apply(t, gate, d, "apply_click")
            self.assertNotIn("click", drv.names())

    def test_page_or_host_change_between_draft_and_apply(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_click(r["Save"])
        drv.tabs["T1"]["url"] = "https://beta.example/"
        with self.assertRaises(StaleElement):
            apply(t, gate, d, "apply_click")
        drv.tabs["T1"]["url"] = "https://evil.example/"
        with self.assertRaises(TabOffAllowList):
            apply(t, gate, d, "apply_click")
        self.assertNotIn("click", drv.names())

    def test_element_becoming_sensitive_is_refused_live(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_type(r["Subject"], "hello")
        ops.elements[4] = dict(SUBJ, autocomplete="cc-number")        # same fingerprint, now a card field
        with self.assertRaises(SensitiveField):
            apply(t, gate, d, "apply_type")
        ops.elements[4] = dict(SUBJ, type="password")                 # type is part of the fingerprint
        with self.assertRaises(StaleElement):
            apply(t, gate, d, "apply_type")
        self.assertNotIn("insert_text", drv.names())

    def test_click_leading_off_list_parks_tab_and_reports_new_tabs(self):
        t, drv, ops, gate, clock, r = setup()

        def hook(d):
            d.tabs["T1"]["url"] = "https://evil.example/landing"
            d.new_tab("https://evil.example/popup")
        drv.on_click = hook
        res = apply(t, gate, t.draft_click(r["Save"]), "apply_click")
        self.assertIn("off the allow-list", res["warning"])
        self.assertEqual(drv.tabs["T1"]["url"], "about:blank")
        self.assertEqual(res["new_tabs"][0]["allowed"], False)
        with self.assertRaises(TabOffAllowList):
            t.read_page(tab_id="T2")

    def test_type_focuses_clears_and_inserts(self):
        t, drv, ops, gate, clock, r = setup()
        res = apply(t, gate, t.draft_type(r["Subject"], "hello"), "apply_type")
        self.assertEqual(res["action"], "type")
        self.assertIn(("focus", "body:2>input:5", True), ops.calls)
        self.assertIn(("insert_text", "T1", "hello"), drv.calls)
        t, drv, ops, gate, clock, r = setup()
        apply(t, gate, t.draft_type(r["Message"], "a\nb", clear=False), "apply_type")
        self.assertIn(("focus", "body:2>textarea:6", False), ops.calls)

    def test_type_not_focused_is_a_failure_that_needs_a_new_approval(self):
        t, drv, ops, gate, clock, r = setup()
        ops.focus_ok = False
        d = t.draft_type(r["Subject"], "hello")
        with self.assertRaises(RefusedAction):
            apply(t, gate, d, "apply_type")
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_type": "failed"})
        self.assertNotIn("insert_text", drv.names())
        ops.focus_ok = True
        self.assertTrue(apply(t, gate, d, "apply_type")["ok"])      # a NEW approval may retry a clean failure

    def test_submit(self):
        t, drv, ops, gate, clock, r = setup()
        res = apply(t, gate, t.draft_submit(r["Post"]), "apply_submit")
        self.assertEqual(res["action"], "submit")
        self.assertIn(("submit", "body:2>form:10>button:1"), ops.calls)

    def test_uncertain_outcome_is_never_retried(self):
        t, drv, ops, gate, clock, r = setup()
        drv.click_error = CDPTimeout("CDP call timed out: Input.dispatchMouseEvent")
        d = t.draft_click(r["Save"])
        with self.assertRaises(CDPTimeout):
            apply(t, gate, d, "apply_click")
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_click": "unknown"})
        drv.click_error = None
        with self.assertRaises(DraftStateError):
            apply(t, gate, d, "apply_click")
        self.assertEqual(drv.names().count("click"), 1)

    def test_unexpected_exception_is_also_unknown(self):
        t, drv, ops, gate, clock, r = setup()
        drv.click_error = RuntimeError("driver crashed")
        d = t.draft_click(r["Save"])
        with self.assertRaises(RuntimeError):
            apply(t, gate, d, "apply_click")
        self.assertEqual(t.show_draft(d["draft_id"])["state"], {"apply_click": "unknown"})


class TestApplyNavigate(unittest.TestCase):
    def test_approved_navigation_grants_that_host_only(self):
        t, drv, ops, gate, clock, r = setup()
        with self.assertRaises(DomainNotAllowed):
            t.open_url("https://other.example/")
        d = t.draft_navigate("https://other.example/start?x=1")
        res = apply(t, gate, d, "apply_navigate")
        self.assertEqual(res["approved_host"], "other.example")
        self.assertEqual(drv.tabs["T1"]["url"], "https://other.example/start?x=1")
        self.assertEqual(t.read_page()["source"], "web page other.example")
        t.open_url("https://other.example/next")                      # approved host now readable and openable
        with self.assertRaises(DomainNotAllowed):
            t.open_url("https://third.example/")
        self.assertNotIn("other.example", t.cfg.allowed_domains)

    def test_navigation_applies_without_writes_switch_refused(self):
        t, drv, ops, gate, clock, r = setup(cfg_kw={"writes_enabled": False})
        d = t.draft_navigate("https://other.example/")
        with self.assertRaises(WritesDisabled):
            apply(t, gate, d, "apply_navigate")
        self.assertNotIn("navigate", drv.names())

    def test_redirect_after_approved_navigation_is_parked_and_host_not_kept(self):
        t, drv, ops, gate, clock, r = setup()
        drv.redirects["https://other.example/"] = "https://third.example/"
        d = t.draft_navigate("https://other.example/")
        with self.assertRaises(DomainNotAllowed):
            apply(t, gate, d, "apply_navigate")
        self.assertEqual(drv.tabs["T1"]["url"], "about:blank")
        self.assertNotIn("other.example", t.approved_hosts)

    def test_tampered_draft_url_is_revalidated(self):
        t, drv, ops, gate, clock, r = setup()
        d = t.draft_navigate("https://other.example/")
        t.drafts.get(d["draft_id"]).payload["url"] = "http://localhost/admin"
        with self.assertRaises(PrivateHostBlocked):
            t.apply_draft(d["draft_id"], "appr_x")


if __name__ == "__main__":
    unittest.main()
