"""Mail tools: read-only listing/search/reading, attachment metadata and capped download, delta sync, plus LOCAL
drafts for outgoing mail (applied only by apply.py after approval). Every result containing mailbox content is
wrapped as untrusted data; bodies go HTML -> text -> sanitize before the caller sees them."""
import base64
import binascii
import hashlib
import os
import re

from .base import ToolsBase
from .common import (as_int, addr_list, check_body, check_folder, check_id, check_recipients_allowed, check_subject,
                     collect, people, person, s, wrap_page_args)
from .content import body_to_text, clean_text, injection_hints
from .core import wrap
from .errors import AttachmentRefused, InvalidResponse
from .query import build_filter, build_search

LIST_SELECT = ("id,conversationId,subject,from,toRecipients,receivedDateTime,hasAttachments,isRead,isDraft,"
               "importance,bodyPreview,parentFolderId,categories")
GET_SELECT = LIST_SELECT + ",body,ccRecipients,replyTo,sentDateTime"
ATT_SELECT = "id,name,contentType,size,isInline,lastModifiedDateTime"
DEFAULT_CHARS, MAX_CHARS = 4000, 20000
RISKY_EXT = frozenset(".exe .dll .js .jse .vbs .vbe .bat .cmd .ps1 .scr .jar .msi .lnk .iso .img .hta .reg .com .cpl "
                      ".docm .xlsm .pptm .html .htm .svg .zip .7z .rar .gz .one".split())
_SAFE_NAME = re.compile(r"[^A-Za-z0-9._-]+")


def norm_message(m, max_chars=None):
    """message -> plain dict. With max_chars the body is converted to text (and truncated); without it only the
    short preview is returned. Attachment CONTENT is never touched here."""
    preview = clean_text(m.get("bodyPreview") if isinstance(m.get("bodyPreview"), str) else "")[:255]
    out = {"id": s(m.get("id"), 512), "conversation_id": s(m.get("conversationId"), 512),
           "subject": s(m.get("subject"), 300), "from": person((m.get("from") or {})),
           "to": people(m.get("toRecipients")), "received_utc": s(m.get("receivedDateTime"), 40),
           "has_attachments": bool(m.get("hasAttachments")), "is_read": m.get("isRead"), "is_draft": m.get("isDraft"),
           "importance": s(m.get("importance"), 20), "folder_id": s(m.get("parentFolderId"), 512),
           "categories": [s(c, 60) for c in (m.get("categories") or [])[:10] if isinstance(c, str)],
           "preview": preview}
    hints = injection_hints(preview) + injection_hints(m.get("subject") if isinstance(m.get("subject"), str) else "")
    if max_chars is not None:
        text, hosts, bh, trunc = body_to_text(m.get("body"), max_chars)
        out.update(cc=people(m.get("ccRecipients")), reply_to=people(m.get("replyTo")), sent_utc=s(m.get("sentDateTime"), 40),
                   text=text, text_truncated=trunc, link_hosts=hosts)
        hints += bh
    out["injection_hints"] = sorted(set(hints))
    return out


def norm_changed(m, max_chars=None):
    """delta item: a changed message or an '@removed' tombstone."""
    if "@removed" in m:
        rm = m.get("@removed")
        return {"id": s(m.get("id"), 512), "removed": True, "reason": s(rm.get("reason") if isinstance(rm, dict) else None, 40)}
    out = norm_message(m, max_chars)
    out["removed"] = False
    return out


def _att_kind(a):
    t = str(a.get("@odata.type") or "").lower()
    for k in ("fileattachment", "itemattachment", "referenceattachment"):
        if t.endswith(k):
            return k[:-10]
    return "other"


def norm_attachment(a):
    name = s(a.get("name"), 255) or ""
    ext = os.path.splitext(name.lower())[1]
    size = a.get("size")
    return {"id": s(a.get("id"), 512), "name": name, "content_type": s(a.get("contentType"), 100),
            "size": size if isinstance(size, int) and not isinstance(size, bool) else None,
            "is_inline": bool(a.get("isInline")), "kind": _att_kind(a), "risky_type": ext in RISKY_EXT}


def safe_filename(name, digest):
    base = os.path.basename((name or "").replace("\\", "/"))
    base = _SAFE_NAME.sub("_", base).strip("._")[:100] or "attachment"
    return "%s_%s" % (digest[:8], base)


class MailTools(ToolsBase):
    # ---- reads ----
    def mail_list_folders(self, limit=None):
        self.core.enabled()
        limit, max_pages, params = wrap_page_args(limit, 1, 50)
        params["$select"] = "id,displayName,childFolderCount,unreadItemCount,totalItemCount"
        items, nxt, _d = collect(self.http, "/me/mailFolders", params, limit, 1, None, lambda f: {
            "id": s(f.get("id"), 512), "name": s(f.get("displayName"), 200), "unread": f.get("unreadItemCount"),
            "total": f.get("totalItemCount"), "children": f.get("childFolderCount")})
        return wrap("outlook:mail_folders", folders=items, count=len(items), has_more=bool(nxt))

    def _list(self, source, folder, params, limit, max_pages, page_token, local_sort=False):
        path = "/me/messages" if folder is None else "/me/mailFolders/%s/messages" % check_folder(folder)
        items, nxt, _d = collect(self.http, path, params, limit, max_pages, page_token, norm_message,
                                 loose=folder is not None)
        if local_sort:
            items.sort(key=lambda x: x.get("received_utc") or "")
        return wrap(source, messages=items, count=len(items), has_more=bool(nxt), next_page_token=nxt)

    def mail_list_messages(self, folder=None, limit=None, max_pages=None, page_token=None, received_after=None,
                           received_before=None, is_read=None, has_attachments=None, importance=None,
                           from_address=None, subject_contains=None):
        self.core.enabled()
        limit, max_pages, params = wrap_page_args(limit, max_pages)
        flt, order = build_filter(received_after, received_before, is_read, has_attachments, importance, from_address,
                                  subject_contains)
        params["$select"] = LIST_SELECT
        if flt:
            params["$filter"] = flt
        if order:
            params["$orderby"] = order
        return self._list("outlook:messages", folder, params, limit, max_pages, page_token)

    def mail_search_messages(self, text=None, from_address=None, to_address=None, subject_words=None,
                             has_attachments=None, folder=None, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        limit, max_pages, params = wrap_page_args(limit, max_pages)
        params["$search"] = build_search(text, from_address, to_address, subject_words, has_attachments)
        params["$select"] = LIST_SELECT     # no $filter / $orderby together with $search (conservative)
        return self._list("outlook:message_search", folder, params, limit, max_pages, page_token)

    def mail_get_message(self, message_id, max_chars=None):
        self.core.enabled()
        check_id(message_id, "message_id")
        mc = as_int(max_chars, 100, MAX_CHARS, DEFAULT_CHARS, "max_chars")
        m = self.http.get("/me/messages/" + message_id, {"$select": GET_SELECT}, prefer={"outlook.body-content-type": "html"})
        return wrap("outlook:message", message=norm_message(m, mc))

    def mail_get_thread(self, conversation_id, limit=None):
        """All messages of one conversation, oldest first (sorted locally: Graph rejects some filter/order combos)."""
        self.core.enabled()
        limit = as_int(limit, 1, 100, 25, "limit")
        flt, _o = build_filter(conversation_id=check_id(conversation_id, "conversation_id"))
        params = {"$filter": flt, "$select": LIST_SELECT, "$top": str(min(limit, 50))}
        return self._list("outlook:thread", None, params, limit, 2, None, local_sort=True)

    # ---- attachments ----
    def mail_list_attachments(self, message_id):
        self.core.enabled()
        check_id(message_id, "message_id")
        items, nxt, _d = collect(self.http, "/me/messages/%s/attachments" % message_id,
                                 {"$select": ATT_SELECT, "$top": "50"}, 100, 2, None, norm_attachment)
        return wrap("outlook:attachments", message_id=message_id, attachments=items, count=len(items), has_more=bool(nxt),
                    notice_download="Attachments are untrusted files. They are only saved, never opened or executed.")

    def mail_download_attachment(self, message_id, attachment_id):
        """Save one FILE attachment into config.download_dir (refused when unset). Size is checked from metadata BEFORE the
        content is requested, the response is capped, base64 is decoded strictly and the decoded size must match."""
        self.core.enabled()
        check_id(message_id, "message_id")
        check_id(attachment_id, "attachment_id")
        ddir, cap = self.cfg.download_dir, self.cfg.max_attachment_bytes
        if not ddir or not os.path.isdir(ddir) or os.path.islink(ddir):
            raise AttachmentRefused("downloads are not configured (set download_dir to an existing real directory)")
        path = "/me/messages/%s/attachments/%s" % (message_id, attachment_id)
        meta = norm_attachment(self.http.get(path, {"$select": "id,name,contentType,size,isInline"}))
        if meta["size"] is None or meta["size"] < 0:
            raise AttachmentRefused("attachment size unknown; refusing")
        if meta["size"] > cap:
            raise AttachmentRefused("attachment is larger than the %d byte cap" % cap)
        full = self.http.get(path, None, max_bytes=cap * 4 // 3 + 16384)
        if _att_kind(full) != "file":
            raise AttachmentRefused("only plain file attachments can be saved (not item or reference attachments)")
        raw = full.get("contentBytes")
        if not isinstance(raw, str):
            raise InvalidResponse("attachment has no content")
        try:
            data = base64.b64decode(raw, validate=True)
        except (binascii.Error, ValueError):
            raise InvalidResponse("attachment content is not valid base64") from None
        if len(data) > cap or len(data) != meta["size"]:
            raise AttachmentRefused("attachment size does not match its metadata; refusing")
        digest = hashlib.sha256(data).hexdigest()
        target = os.path.join(ddir, safe_filename(meta["name"], digest))
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
        try:
            fd = os.open(target, flags, 0o600)
        except FileExistsError:
            raise AttachmentRefused("a file with this name already exists; nothing was overwritten") from None
        except OSError:
            raise AttachmentRefused("could not create the file in download_dir") from None
        with os.fdopen(fd, "wb") as fh:
            fh.write(data)
        return wrap("outlook:attachment", saved=True, path=target, size=len(data), sha256=digest, name=meta["name"],
                    content_type=meta["content_type"], risky_type=meta["risky_type"],
                    notice_file="Saved with mode 0600, never opened or executed. Treat the file as untrusted.")

    # ---- delta ----
    def mail_delta(self, folder="inbox", resume_link=None, max_pages=None):
        """Incremental sync. First call (no resume_link) starts a round; pass back next_link until delta_link appears,
        store delta_link (it holds a state token: keep it local and private) and pass it next time."""
        self.core.enabled()
        folder = check_folder(folder)
        max_pages = as_int(max_pages, 1, 5, 3, "max_pages")
        path = "/me/mailFolders/%s/messages/delta" % folder
        items, nxt, dl = collect(self.http, path, {"$select": LIST_SELECT}, LIMIT_BIG, max_pages, resume_link,
                                 lambda m: norm_changed(m), prefer={"odata.maxpagesize": 50}, loose=True)
        return wrap("outlook:mail_delta", folder=folder, changes=[i for i in items if not i["removed"]],
                    removed=[i for i in items if i["removed"]], next_link=nxt, delta_link=dl, complete=dl is not None)

    # ---- local drafts (no network except the read of the original for reply/forward) ----
    def mail_draft_create(self, to, subject, body, cc=None, bcc=None):
        """Draft that will be created in Outlook's Drafts folder (not sent). Applied by action create_outlook_draft."""
        p = {"to": addr_list(to, "to", self.cfg), "cc": addr_list(cc, "cc", self.cfg), "bcc": addr_list(bcc, "bcc", self.cfg),
             "subject": check_subject(subject), "body": check_body(body, self.cfg)}
        return self._draft("mail_draft", "create_outlook_draft", p)

    def mail_draft_send(self, to, subject, body, cc=None, bcc=None):
        """Draft of a message to be SENT (exact recipients, subject, body). Separate action: send_mail."""
        p = {"to": addr_list(to, "to", self.cfg, True), "cc": addr_list(cc, "cc", self.cfg),
             "bcc": addr_list(bcc, "bcc", self.cfg), "subject": check_subject(subject), "body": check_body(body, self.cfg)}
        check_recipients_allowed(self.cfg, p["to"] + p["cc"] + p["bcc"])
        return self._draft("mail_send", "send_mail", p, notifies=True)

    def _original(self, message_id):
        check_id(message_id, "message_id")
        m = self.http.get("/me/messages/" + message_id, {"$select": "id,subject,from,replyTo,toRecipients,isDraft,hasAttachments,conversationId"})
        if m.get("isDraft") is True:
            raise ValueError("that message is a draft; reply/forward needs a received message")
        return m

    def mail_draft_reply(self, message_id, comment, to=None, cc=None):
        """Reply draft. Recipients are resolved NOW (replyTo, else sender) unless you pass 'to', and stored exactly."""
        m = self._original(message_id)
        if to is None:
            first = (m.get("replyTo") or [None])[0] or m.get("from")
            to = [(first.get("emailAddress") or {}).get("address")] if isinstance(first, dict) else []
        p = {"message_id": message_id, "to": addr_list(to, "to", self.cfg, True), "cc": addr_list(cc, "cc", self.cfg),
             "comment": check_body(comment, self.cfg, "comment"), "original_subject": s(m.get("subject"), 300)}
        check_recipients_allowed(self.cfg, p["to"] + p["cc"])
        return self._draft("mail_reply", "send_reply", p, notifies=True)

    def mail_draft_forward(self, message_id, to, comment, cc=None):
        """Forward draft. A forward re-sends the original body AND its attachments: the draft says so."""
        to, cc = addr_list(to, "to", self.cfg, True), addr_list(cc, "cc", self.cfg)
        comment = check_body(comment, self.cfg, "comment")
        check_recipients_allowed(self.cfg, to + cc)
        m = self._original(message_id)
        p = {"message_id": message_id, "to": to, "cc": cc,
             "comment": comment, "original_subject": s(m.get("subject"), 300),
             "original_has_attachments": bool(m.get("hasAttachments")),
             "includes": "the full original message body" + (" and its attachments" if m.get("hasAttachments") else "")}
        check_recipients_allowed(self.cfg, p["to"] + p["cc"])
        return self._draft("mail_forward", "send_forward", p, notifies=True)


LIMIT_BIG = 1000
