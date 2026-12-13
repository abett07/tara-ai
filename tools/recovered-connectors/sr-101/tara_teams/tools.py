"""Teams tools: read-only listing/reading of teams, channels, replies, chats and messages, plus LOCAL drafts and an
approval-gated send. Every result that contains Teams content is wrapped as untrusted data."""
import re

from .content import html_to_text, normalize_ws, truncate
from .core import wrap
from .errors import InvalidResponse, NotAllowed
from .scopes import ENDPOINTS

ID_RE = re.compile(r"^[A-Za-z0-9:_.@\-]{1,256}$")
ISO_RE = re.compile(r"^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,7})?Z$")
_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")
CHAT_TYPES = {"oneOnOne", "group", "meeting"}
PAGE_MAX, LIMIT_MAX, PAGES_MAX, MAX_ATTACH = 50, 200, 5, 20
DEFAULT_CHARS, MAX_CHARS = 4000, 20000
_REPLY_KINDS = ("channel_message", "channel_reply", "chat_message")


def _id(v, what):
    if not isinstance(v, str) or not ID_RE.match(v) or set(v) <= {"."}:
        raise ValueError("invalid %s" % what)
    return v


def _int(v, lo, hi, default, what):
    if v is None:
        return default
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise ValueError("%s must be an integer %d..%d" % (what, lo, hi))
    return v


def _s(v, n=300):
    return truncate(v, n) if isinstance(v, str) else None


def _sender(m):
    f = m.get("from")
    if isinstance(f, dict):
        for kind in ("user", "application", "device"):
            who = f.get(kind)
            if isinstance(who, dict):
                return {"kind": kind, "name": _s(who.get("displayName"), 200), "id": _s(who.get("id"), 80)}
    return None


def norm_message(m, max_chars=DEFAULT_CHARS):
    """chatMessage -> plain dict. Body HTML is converted to text; attachment metadata only (no URLs, no content)."""
    body = m.get("body") if isinstance(m.get("body"), dict) else {}
    raw = body.get("content") if isinstance(body.get("content"), str) else ""
    text = html_to_text(raw) if str(body.get("contentType") or "").lower() == "html" else normalize_ws(raw[:200000])
    atts = [{"name": _s(a.get("name"), 255), "content_type": _s(a.get("contentType"), 100)}
            for a in (m.get("attachments") or [])[:MAX_ATTACH] if isinstance(a, dict)]
    return {"id": _s(m.get("id"), 100), "reply_to_id": _s(m.get("replyToId"), 100), "type": _s(m.get("messageType"), 40),
            "created": _s(m.get("createdDateTime"), 40), "modified": _s(m.get("lastModifiedDateTime"), 40),
            "deleted": bool(m.get("deletedDateTime")), "subject": _s(m.get("subject"), 300),
            "importance": _s(m.get("importance"), 20), "from": _sender(m),
            "text": truncate(text, max_chars), "attachments": atts,
            "mention_count": len(m.get("mentions") or []), "reaction_count": len(m.get("reactions") or [])}


class TeamsTools:
    def __init__(self, core):
        self.core = core
        self.cfg, self.http = core.cfg, core.http

    # ---- guards ----
    def _team_ok(self, team_id):
        _id(team_id, "team_id")
        if self.cfg.allowed_team_ids is not None and team_id not in self.cfg.allowed_team_ids:
            raise NotAllowed("team is not on the allow-list")

    def _chat_ok(self, chat_id):
        _id(chat_id, "chat_id")
        if self.cfg.allowed_chat_ids is not None and chat_id not in self.cfg.allowed_chat_ids:
            raise NotAllowed("chat is not on the allow-list")

    def _collect(self, path, params, limit, max_pages, page_token, norm):
        """Follow @odata.nextLink until limit items or max_pages. limit is SOFT: whole pages are returned."""
        http, expect = self.http, self.http.expected(path)
        if page_token is not None and not isinstance(page_token, str):
            raise ValueError("page_token must be a string")
        data = http.get_next(page_token, expect) if page_token else http.get(path, params)
        items, pages = [], 0
        while True:
            pages += 1
            vals = data.get("value", [])
            if not isinstance(vals, list):
                raise InvalidResponse("Graph returned an unexpected list")
            for v in vals:
                if isinstance(v, dict):
                    n = norm(v)
                    if n is not None:
                        items.append(n)
            nxt = data.get("@odata.nextLink")
            nxt = nxt if isinstance(nxt, str) and nxt else None
            if nxt is None or len(items) >= limit or pages >= max_pages:
                return items, nxt
            data = http.get_next(nxt, expect)

    def _page_args(self, limit, max_pages, default_limit=20):
        limit = _int(limit, 1, LIMIT_MAX, default_limit, "limit")
        return limit, _int(max_pages, 1, PAGES_MAX, 3, "max_pages"), {"$top": str(min(limit, PAGE_MAX))}

    # ---- read tools ----
    def teams_list_joined(self):
        self.core.enabled()
        allow = self.cfg.allowed_team_ids

        def norm(t):
            if allow is not None and t.get("id") not in allow:
                return None
            return {"id": _s(t.get("id"), 100), "display_name": _s(t.get("displayName"), 300),
                    "description": _s(t.get("description"), 500), "archived": t.get("isArchived")}
        items, nxt = self._collect("/me/joinedTeams", None, LIMIT_MAX, PAGES_MAX, None, norm)
        return wrap("teams:joined_teams", teams=items, count=len(items), has_more=bool(nxt))

    def teams_list_channels(self, team_id, membership_type=None):
        self.core.enabled()
        self._team_ok(team_id)
        params = None
        if membership_type is not None:
            if membership_type not in ("standard", "private", "shared"):
                raise ValueError("membership_type must be standard, private or shared")
            params = {"$filter": "membershipType eq '%s'" % membership_type}
        items, nxt = self._collect("/teams/%s/channels" % team_id, params, LIMIT_MAX, PAGES_MAX, None, lambda c: {
            "id": _s(c.get("id"), 120), "display_name": _s(c.get("displayName"), 300),
            "description": _s(c.get("description"), 500), "membership_type": _s(c.get("membershipType"), 20),
            "created": _s(c.get("createdDateTime"), 40)})
        return wrap("teams:channels", team_id=team_id, channels=items, count=len(items), has_more=bool(nxt))

    def _messages(self, source, path, params, limit, max_pages, page_token, max_chars, **ids):
        max_chars = _int(max_chars, 100, MAX_CHARS, DEFAULT_CHARS, "max_chars")
        items, nxt = self._collect(path, params, limit, max_pages, page_token, lambda m: norm_message(m, max_chars))
        return wrap(source, messages=items, count=len(items), has_more=bool(nxt), next_page_token=nxt, **ids)

    def teams_read_channel_messages(self, team_id, channel_id, limit=None, max_pages=None, max_chars=None, page_token=None):
        self.core.enabled()
        self._team_ok(team_id)
        _id(channel_id, "channel_id")
        limit, max_pages, params = self._page_args(limit, max_pages)
        return self._messages("teams:channel_messages", "/teams/%s/channels/%s/messages" % (team_id, channel_id), params,
                              limit, max_pages, page_token, max_chars, team_id=team_id, channel_id=channel_id)

    def teams_read_channel_message(self, team_id, channel_id, message_id, max_chars=None):
        self.core.enabled()
        self._team_ok(team_id)
        _id(channel_id, "channel_id")
        _id(message_id, "message_id")
        mc = _int(max_chars, 100, MAX_CHARS, DEFAULT_CHARS, "max_chars")
        m = self.http.get("/teams/%s/channels/%s/messages/%s" % (team_id, channel_id, message_id))
        return wrap("teams:channel_message", team_id=team_id, channel_id=channel_id, message=norm_message(m, mc))

    def teams_read_replies(self, team_id, channel_id, message_id, limit=None, max_pages=None, max_chars=None, page_token=None):
        self.core.enabled()
        self._team_ok(team_id)
        _id(channel_id, "channel_id")
        _id(message_id, "message_id")
        limit, max_pages, params = self._page_args(limit, max_pages)
        return self._messages("teams:channel_replies", "/teams/%s/channels/%s/messages/%s/replies" % (
            team_id, channel_id, message_id), params, limit, max_pages, page_token, max_chars,
            team_id=team_id, channel_id=channel_id, message_id=message_id)

    def teams_list_chats(self, chat_type=None, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        limit, max_pages, params = self._page_args(limit, max_pages)
        if chat_type is not None:
            if chat_type not in CHAT_TYPES:
                raise ValueError("chat_type must be oneOnOne, group or meeting")
            params["$filter"] = "chatType eq '%s'" % chat_type
        allow = self.cfg.allowed_chat_ids

        def norm(c):
            if allow is not None and c.get("id") not in allow:
                return None
            return {"id": _s(c.get("id"), 120), "chat_type": _s(c.get("chatType"), 20), "topic": _s(c.get("topic"), 300),
                    "created": _s(c.get("createdDateTime"), 40), "last_updated": _s(c.get("lastUpdatedDateTime"), 40)}
        items, nxt = self._collect("/me/chats", params, limit, max_pages, page_token, norm)
        return wrap("teams:chats", chats=items, count=len(items), has_more=bool(nxt), next_page_token=nxt)

    def teams_read_chat_messages(self, chat_id, limit=None, max_pages=None, max_chars=None, since=None, page_token=None):
        self.core.enabled()
        self._chat_ok(chat_id)
        limit, max_pages, params = self._page_args(limit, max_pages)
        if since is not None:       # Graph needs $orderby and $filter on the SAME property or it ignores the filter
            if not isinstance(since, str) or not ISO_RE.match(since):
                raise ValueError("since must be an RFC3339 UTC time like 2026-12-01T00:00:00Z")
            params["$orderby"] = "lastModifiedDateTime desc"
            params["$filter"] = "lastModifiedDateTime gt " + since
        return self._messages("teams:chat_messages", "/chats/%s/messages" % chat_id, params, limit, max_pages,
                              page_token, max_chars, chat_id=chat_id)

    # ---- local drafts (no network) ----
    def _body(self, text):
        if not isinstance(text, str) or not text.strip():
            raise ValueError("text must be a non-empty string")
        if len(text) > self.cfg.max_body_chars:
            raise ValueError("text exceeds %d characters" % self.cfg.max_body_chars)
        if _CTRL.search(text):
            raise ValueError("text contains control characters")
        return text

    def _target_ok(self, target):
        if target not in self.cfg.allowed_send_targets:
            raise NotAllowed("target is not on the send allow-list (allowed_send_targets)")

    def _draft(self, kind, target, text, **ids):
        self.core.enabled()
        self._target_ok(target)
        d = self.core.drafts.create(kind, dict(ids, kind=kind, target=target, text=text))
        return {"draft_id": d.id, "kind": kind, "target": target, "text": text, "chars": len(text),
                "payload_sha256": d.sha256, "sent": False,
                "notice": "LOCAL draft only. Nothing was sent. Show it to the user; sending needs their explicit approval."}

    def teams_draft_channel_message(self, team_id, channel_id, text, reply_to_message_id=None):
        self.core.enabled()
        self._team_ok(team_id)
        _id(channel_id, "channel_id")
        text = self._body(text)
        target = "channel:%s/%s" % (team_id, channel_id)
        if reply_to_message_id is None:
            return self._draft("channel_message", target, text, team_id=team_id, channel_id=channel_id)
        _id(reply_to_message_id, "reply_to_message_id")
        return self._draft("channel_reply", target, text, team_id=team_id, channel_id=channel_id,
                           reply_to_message_id=reply_to_message_id)

    def teams_draft_chat_message(self, chat_id, text):
        self.core.enabled()
        self._chat_ok(chat_id)
        text = self._body(text)
        return self._draft("chat_message", "chat:" + chat_id, text, chat_id=chat_id)

    def teams_discard_draft(self, draft_id):
        self.core.enabled()
        return {"discarded": self.core.drafts.discard(draft_id)}

    # ---- the only write ----
    def teams_send_draft(self, draft_id, approval=None):
        self.core.enabled()
        d = self.core.drafts.get(draft_id, _REPLY_KINDS)
        p = d.payload
        ep = {"channel_message": "channel_post", "channel_reply": "channel_reply_post", "chat_message": "chat_post"}[d.kind]
        self.core.writes(ep)                      # enabled + writes_enabled + scope, before any approval is consumed
        self._target_ok(p["target"])              # the allow-list may have changed since the draft was made
        if d.kind == "chat_message":
            path = "/chats/%s/messages" % p["chat_id"]
        else:
            path = "/teams/%s/channels/%s/messages" % (p["team_id"], p["channel_id"])
            if d.kind == "channel_reply":
                path += "/%s/replies" % p["reply_to_message_id"]
        assert ENDPOINTS[ep].side_effect
        body = {"body": {"contentType": "text", "content": p["text"]}}    # text, never HTML: nothing is interpreted

        def call():
            r = self.http.post(path, body)
            return {"sent": True, "message_id": _s(r.get("id"), 100), "created": _s(r.get("createdDateTime"), 40),
                    "target": p["target"]}
        return self.core.perform(d, "send", approval, call)
