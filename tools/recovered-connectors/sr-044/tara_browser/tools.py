"""Browser tools: read actions are direct; every state-changing action is a local draft + approval-gated apply."""
import collections
import hashlib
import os
import re
import secrets
import time

from .drafts import DraftStore
from .errors import (ApprovalRequired, BrowserError, DomainNotAllowed, DraftStateError, ElementNotFound,
                     FeatureDisabled, RateLimited, RefusedAction, SensitiveField, StaleElement,
                     TabNotFound, TabOffAllowList, TooLarge, TooManyTabs, WritesDisabled)
from .fields import classify_field, classify_form, text_is_sensitive
from .ops import PageOps, valid_path
from .redact import log_url
from .sanitize import clean_block, clean_text, looks_injected, wrap
from .urls import check_url, host_allowed, require_allowed, tab_url_ok, url_host

_TAB_RE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_REF_RE = re.compile(r"^e\d{1,5}$")
_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f\u202a-\u202e\u2066-\u2069]")
_NOEDIT = ("checkbox", "radio", "file")


def _strip_url(url):
    """Page URL as shown to the model/logs: no query, fragment or userinfo."""
    return log_url(url) if isinstance(url, str) and url.startswith(("http://", "https://")) else str(url or "")[:40]


class BrowserTools:
    def __init__(self, config, driver, ops=None, clock=time.time, drafts=None, sleep=time.sleep):
        self.cfg, self.driver, self.clock, self.sleep = config, driver, clock, sleep
        self.ops = ops or PageOps(driver)
        self.drafts = drafts or DraftStore(clock=clock, ttl=config.draft_ttl_seconds)
        self.approved_hosts = set()         # hosts the user approved via draft_navigate (this session only)
        self._snaps, self._active, self._navs = {}, None, collections.deque()
        self._setup_done = False

    # ---------- plumbing ----------
    def _enabled(self):
        if self.cfg.enabled is not True:
            raise FeatureDisabled("browser tools are disabled (opt-in: enabled=True)")
        if not self._setup_done:
            self.driver.setup()
            self._setup_done = True

    def _tabs(self):
        return self.driver.list_tabs()

    def _pick(self, tab_id=None):
        tabs = self._tabs()
        if tab_id is not None:
            if not isinstance(tab_id, str) or not _TAB_RE.match(tab_id):
                raise TabNotFound("invalid tab id")
            for t in tabs:
                if t["id"] == tab_id:
                    return t
            raise TabNotFound("tab not found")
        for t in tabs:
            if t["id"] == self._active:
                return t
        if tabs:
            return tabs[0]
        raise TabNotFound("no open tabs; use open_url")

    def _guard(self, tab):
        if not tab_url_ok(tab.get("url", ""), self.cfg, self.approved_hosts):
            raise TabOffAllowList("this tab is not on an allowed host; close it or open an allowed URL")
        return tab

    def _nav_rate(self):
        now = self.clock()
        while self._navs and now - self._navs[0] > 60:
            self._navs.popleft()
        if len(self._navs) >= self.cfg.nav_per_minute:
            raise RateLimited("too many navigations this minute")
        self._navs.append(now)

    def _after_nav(self, tab_id):
        """Redirect / click-triggered navigation off the allow-list: park the tab on about:blank."""
        cur = next((t for t in self._tabs() if t["id"] == tab_id), None)
        if cur is None:
            raise TabNotFound("tab closed during the action")
        if not tab_url_ok(cur["url"], self.cfg, self.approved_hosts):
            try:
                self.driver.navigate(tab_id, "about:blank", self.cfg.nav_timeout)
            except BrowserError:
                pass
            raise DomainNotAllowed("the page moved off the allow-list; the tab was parked on about:blank")
        return cur

    def _source(self, url):
        return "web page " + (url_host(url) or "unknown")

    # ---------- read actions ----------
    def open_url(self, url, tab_id=None):
        self._enabled()
        url, host = require_allowed(url, self.cfg, self.approved_hosts)
        return self._open(url, tab_id)

    def _open(self, url, tab_id):
        self._nav_rate()
        tabs = self._tabs()
        if tab_id is None and not tabs:
            if len(tabs) >= self.cfg.max_tabs:
                raise TooManyTabs("too many tabs")
            tab_id = self.driver.new_tab()
        elif tab_id is None:
            tab_id = self._pick()["id"]
        else:
            tab_id = self._pick(tab_id)["id"]
        self._active = tab_id
        self._snaps.pop(tab_id, None)
        self.driver.navigate(tab_id, url, self.cfg.nav_timeout)
        cur = self._after_nav(tab_id)
        return wrap(self._source(cur["url"]), tab_id=tab_id, url=_strip_url(cur["url"]),
                    title=clean_text(cur.get("title"), 200))

    def list_tabs(self):
        self._enabled()
        out = []
        for t in self._tabs():
            out.append({"tab_id": t["id"], "url": _strip_url(t.get("url")), "title": clean_text(t.get("title"), 120),
                        "allowed": tab_url_ok(t.get("url", ""), self.cfg, self.approved_hosts),
                        "active": t["id"] == self._active})
        return wrap("browser tab titles", tabs=out)

    def new_tab(self, url=None):
        self._enabled()
        if len(self._tabs()) >= self.cfg.max_tabs:
            raise TooManyTabs("too many tabs; close one first")
        if url is not None:
            url, _ = require_allowed(url, self.cfg, self.approved_hosts)     # validate before opening anything
        tab_id = self.driver.new_tab()
        self._active = tab_id
        if url is not None:
            return self._open(url, tab_id)
        return {"tab_id": tab_id}

    def switch_tab(self, tab_id):
        self._enabled()
        t = self._pick(tab_id)
        self.driver.activate_tab(t["id"])
        self._active = t["id"]
        return {"tab_id": t["id"], "active": True}

    def close_tab(self, tab_id):
        self._enabled()
        t = self._pick(tab_id)
        self.driver.close_tab(t["id"])
        self._snaps.pop(t["id"], None)
        if self._active == t["id"]:
            self._active = None
        return {"closed": t["id"]}

    def read_page(self, tab_id=None, max_chars=None):
        self._enabled()
        tab = self._guard(self._pick(tab_id))
        cap = self._cap(max_chars, self.cfg.max_text_chars)
        res = self.ops.read_text(tab["id"], cap)
        if not tab_url_ok(res.get("url", ""), self.cfg, self.approved_hosts):
            raise TabOffAllowList("page is not on an allowed host")
        text, cut = clean_block(res["text"], cap)
        title = clean_text(res.get("title"), 200)
        return wrap(self._source(res["url"]), tab_id=tab["id"], url=_strip_url(res["url"]), title=title, text=text,
                    truncated=cut, injection_suspected=looks_injected(text, title))

    def snapshot(self, tab_id=None, max_elements=None):
        self._enabled()
        tab = self._guard(self._pick(tab_id))
        res = self.ops.snapshot(tab["id"], self._cap(max_elements, self.cfg.max_elements))
        if not tab_url_ok(res.get("url", ""), self.cfg, self.approved_hosts):
            raise TabOffAllowList("page is not on an allowed host")
        els, raw = [], {}
        for i, d in enumerate(res["elements"][: self.cfg.max_elements], start=1):
            if not isinstance(d, dict) or not valid_path(d.get("path")):
                continue
            ref = "e%d" % i
            raw[ref] = d
            els.append(self._public(ref, d))
        snap_id = "s_" + secrets.token_hex(4)
        self._snaps[tab["id"]] = {"id": snap_id, "url": res["url"], "els": raw}
        return wrap(self._source(res["url"]), tab_id=tab["id"], url=_strip_url(res["url"]),
                    title=clean_text(res.get("title"), 200), snapshot_id=snap_id, elements=els,
                    more=bool(res.get("more")),
                    note="Field values are never read. Elements marked protected are password/card/code fields "
                         "the agent will never type into.",
                    injection_suspected=looks_injected(*[e.get("name") for e in els]))

    def find(self, query=None, role=None, tab_id=None, limit=20):
        self._enabled()
        if not isinstance(query, str) and role is None:
            raise ValueError("give a query and/or a role")
        tab = self._guard(self._pick(tab_id))
        snap = self._snaps.get(tab["id"])
        if snap is None or snap["url"] != tab.get("url", snap["url"]):
            self.snapshot(tab["id"])
            snap = self._snaps[tab["id"]]
        q = query.lower().strip() if isinstance(query, str) else ""
        out = []
        for ref, d in snap["els"].items():
            hay = " ".join(str(d.get(k) or "") for k in ("name", "placeholder", "id", "aria", "href")).lower()
            if (not q or q in hay) and (role is None or d.get("role") == role):
                out.append(self._public(ref, d))
                if len(out) >= max(1, min(int(limit), 100)):
                    break
        return wrap(self._source(snap["url"]), tab_id=tab["id"], snapshot_id=snap["id"], matches=out)

    def screenshot(self, tab_id=None):
        self._enabled()
        tab = self._guard(self._pick(tab_id))
        data = self.driver.screenshot(tab["id"])
        if not isinstance(data, (bytes, bytearray)) or len(data) > self.cfg.max_screenshot_bytes:
            raise TooLarge("screenshot missing or larger than the cap")
        d = self.cfg.screenshot_dir
        os.makedirs(d, mode=0o700, exist_ok=True)
        os.chmod(d, 0o700)
        path = os.path.join(d, "shot_%d_%s.png" % (int(self.clock()), secrets.token_hex(3)))
        fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "wb") as f:
            f.write(bytes(data))
        return {"path": path, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
                "note": "Local file only (chmod 600). It may show private page content: do not upload or share it."}

    @staticmethod
    def _cap(v, default):
        try:
            return max(1, min(int(v), default)) if v is not None else default
        except (TypeError, ValueError):
            return default

    def _public(self, ref, d):
        href = d.get("href") or ""
        return {"ref": ref, "role": clean_text(d.get("role"), 30), "tag": d.get("tag"),
                "name": clean_text(d.get("name"), 100), "type": clean_text(d.get("type"), 20) or None,
                "href": _strip_url(href) if href else None, "disabled": bool(d.get("disabled")),
                "editable": bool(d.get("editable")), "protected": classify_field(d) if d.get("editable") else None}

    # ---------- drafts (local only) ----------
    def _element(self, ref, tab_id):
        self._enabled()
        if not isinstance(ref, str) or not _REF_RE.match(ref):
            raise ElementNotFound("invalid element ref")
        tab = self._guard(self._pick(tab_id))
        snap = self._snaps.get(tab["id"])
        if snap is None or ref not in snap["els"]:
            raise ElementNotFound("unknown ref; take a fresh snapshot first")
        if snap["url"] != tab.get("url", snap["url"]):
            raise StaleElement("the page changed since the snapshot; take a fresh snapshot")
        return tab, snap, snap["els"][ref]

    @staticmethod
    def _fp(d):
        return {"path": d.get("path"), "tag": d.get("tag"), "type": d.get("type") or "", "role": d.get("role"),
                "name": clean_text(d.get("name"), 100) or ""}

    def _draft(self, kind, tab, snap, ref, d, **extra):
        payload = {"kind": kind, "tab_id": tab["id"], "page": _strip_url(snap["url"]), "host": url_host(snap["url"]),
                   "snapshot_id": snap["id"], "ref": ref, "element": self._fp(d)}
        payload.update(extra)
        dr = self.drafts.create(kind, payload)
        out = dr.preview()
        out["note"] = "Local draft only. Nothing happens in the browser until apply_draft is approved."
        return out

    def draft_click(self, ref, tab_id=None):
        tab, snap, d = self._element(ref, tab_id)
        self._check_clickable(d)
        return self._draft("click", tab, snap, ref, d)

    def draft_type(self, ref, text, clear=True, tab_id=None):
        tab, snap, d = self._element(ref, tab_id)
        self._check_typeable(d, text, clear)
        return self._draft("type", tab, snap, ref, d, text=text, clear=bool(clear))

    def draft_submit(self, ref, tab_id=None):
        tab, snap, d = self._element(ref, tab_id)
        self._check_submit(d)
        return self._draft("submit", tab, snap, ref, d)

    def draft_navigate(self, url):
        self._enabled()
        url, host = check_url(url, self.cfg)
        if host_allowed(host, self.cfg.allowed_domains) or host in self.approved_hosts:
            raise RefusedAction("this host is already allowed; use open_url")
        dr = self.drafts.create("navigate", {"kind": "navigate", "url": url, "host": host})
        out = dr.preview()
        out["note"] = "Off-allow-list navigation. Nothing happens until apply_draft is approved."
        return out

    def show_draft(self, draft_id):
        self._enabled()
        return self.drafts.get(draft_id).preview()

    def discard_draft(self, draft_id):
        self._enabled()
        return {"discarded": self.drafts.discard(draft_id)}

    # ---------- element checks (run at draft time AND again live at apply time) ----------
    def _check_clickable(self, d):
        if d.get("disabled"):
            raise RefusedAction("element is disabled")
        if d.get("type") == "file":
            raise RefusedAction("file inputs are never clicked")
        if d.get("tag") == "a" and d.get("href"):
            h = url_host(d["href"])
            if d["href"].startswith(("http://", "https://")) and not tab_url_ok(d["href"], self.cfg, self.approved_hosts):
                raise DomainNotAllowed("link leaves the allow-list (%s); use draft_navigate" % (h or "?"))
            if not d["href"].startswith(("http://", "https://")) and not d["href"].lower().startswith("about:blank"):
                raise RefusedAction("only http(s) links may be clicked")
        if d.get("form_fields") is not None:
            kind = classify_form(d["form_fields"])
            if kind:
                raise SensitiveField("this button belongs to a form with %s fields; the user must do this themselves" % kind)

    def _check_typeable(self, d, text, clear):
        if not d.get("editable") or d.get("disabled") or d.get("type") in _NOEDIT:
            raise RefusedAction("element is not a text field the agent may type into")
        kind = classify_field(d)
        if kind:
            raise SensitiveField("refusing to type into a %s field; the user must enter it themselves" % kind)
        if not isinstance(text, str) or not text:
            raise ValueError("text must be a non-empty string")
        if len(text) > self.cfg.max_type_chars:
            raise TooLarge("text is longer than max_type_chars")
        if _CTRL.search(text) or ("\n" in text and d.get("tag") != "textarea"):
            raise RefusedAction("text contains control characters or a newline in a single-line field")
        if text_is_sensitive(text):
            raise SensitiveField("text looks like a card or ID number; refusing to type it")

    def _check_submit(self, d):
        if d.get("form_fields") is None:
            raise RefusedAction("element is not a submit button inside a form")
        if d.get("disabled"):
            raise RefusedAction("element is disabled")
        kind = classify_form(d["form_fields"])
        if kind:
            raise SensitiveField("the form has %s fields; the user must submit it themselves" % kind)

    # ---------- the only state-changing path ----------
    def apply_draft(self, draft_id, approval=None):
        self._enabled()
        if self.cfg.writes_enabled is not True:
            raise WritesDisabled("state-changing actions are disabled (opt-in: writes_enabled=True)")
        d = self.drafts.get(draft_id)
        action = "apply_" + d.kind
        p = d.payload
        if d.kind == "navigate":
            url, host = check_url(p["url"], self.cfg)           # re-validate before any approval is consumed
            call = lambda: self._do_navigate(url, host)
        elif d.kind in ("click", "type", "submit"):
            self._live(p)                                       # cheap pre-check, consumes nothing
            call = lambda: self._do_element(d.kind, p)
        else:
            raise DraftStateError("unknown draft kind")
        return self._perform(d, action, approval, call)

    def _live(self, p):
        tab = self._guard(self._pick(p["tab_id"]))
        live = self.ops.resolve(tab["id"], p["element"]["path"])
        if not live:
            raise ElementNotFound("element is gone; take a fresh snapshot")
        if self._fp(live) != p["element"] or url_host(tab.get("url", "")) != p["host"]:
            raise StaleElement("the element or page changed since the draft; take a fresh snapshot and draft again")
        if p["kind"] == "click":
            self._check_clickable(live)
            r = live.get("rect") or {}
            if not live.get("visible") or not live.get("hit") or r.get("w", 0) <= 0 or not (
                    0 <= r.get("x", -1) + r["w"] / 2 <= r.get("vw", 0) and 0 <= r.get("y", -1) + r["h"] / 2 <= r.get("vh", 0)):
                raise RefusedAction("element is hidden, off-screen or covered by another element")
        elif p["kind"] == "type":
            self._check_typeable(live, p["text"], p["clear"])
        else:
            self._check_submit(live)
        return tab, live

    def _do_element(self, kind, p):
        tab, live = self._live(p)                                # live again, right before acting
        before = {t["id"] for t in self._tabs()}
        if kind == "click":
            r = live["rect"]
            self.driver.mouse_click(tab["id"], r["x"] + r["w"] / 2, r["y"] + r["h"] / 2)
        elif kind == "type":
            if not self.ops.focus(tab["id"], p["element"]["path"], p["clear"]):
                raise RefusedAction("could not focus the element")
            self.driver.insert_text(tab["id"], p["text"])
        else:
            if not self.ops.submit(tab["id"], p["element"]["path"]):
                raise RefusedAction("could not submit the form")
        self._snaps.pop(tab["id"], None)
        res = {"ok": True, "action": kind, "tab_id": tab["id"]}
        if kind != "type":
            self.sleep(0.3)
            try:
                cur = self._after_nav(tab["id"])
                res["url"] = _strip_url(cur["url"])
            except DomainNotAllowed as e:
                res["warning"] = str(e)
            new = [t for t in self._tabs() if t["id"] not in before]
            if new:
                res["new_tabs"] = [{"tab_id": t["id"], "allowed": tab_url_ok(t.get("url", ""), self.cfg, self.approved_hosts)}
                                   for t in new]
        return res

    def _do_navigate(self, url, host):
        self.approved_hosts.add(host)
        try:
            out = self._open(url, None)
        except BrowserError:
            if not host_allowed(host, self.cfg.allowed_domains):
                self.approved_hosts.discard(host)
            raise
        out["approved_host"] = host
        return out

    def _approve(self, draft, action, approval):
        if not callable(self.cfg.approver):
            raise ApprovalRequired("no approver configured; state-changing actions are refused")
        try:
            ok = self.cfg.approver(draft.id, approval, draft.preview(action))
        except Exception:
            raise ApprovalRequired("approver failed; refusing") from None
        if ok is not True:      # only the literal True approves
            raise ApprovalRequired("approval not granted for this draft and action")

    def _perform(self, draft, action, approval, call):
        """State per (draft, action): sending -> done | failed (retry needs NEW approval) | unknown (never auto-retried)."""
        with self.drafts.lock:
            st = draft.state.get(action)
            if st in ("sending", "done"):
                raise DraftStateError("this action is %s for this draft" % ("in progress" if st == "sending" else "already done"))
            if st == "unknown":
                raise DraftStateError("outcome of a previous attempt is unknown; look at the page before drafting again")
            self._approve(draft, action, approval)
            draft.state[action] = "sending"
        try:
            result = call()
        except BrowserError as e:
            draft.state[action] = "unknown" if e.uncertain else "failed"
            raise
        except Exception:
            draft.state[action] = "unknown"
            raise
        draft.state[action] = "done"
        return result

    def close(self):
        self.driver.close()
