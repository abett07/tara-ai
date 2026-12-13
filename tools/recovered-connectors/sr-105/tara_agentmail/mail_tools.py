"""Read tools (poll, get, save attachment), local drafts, local housekeeping. Nothing here can send mail: the only code
that calls SMTP is apply.py. Polling is read-only on the server (EXAMINE + BODY.PEEK); it writes only to the local store."""
import os
import re
import threading
import hashlib

from .base import ToolsBase
from .content import safe_filename
from .core import wrap
from .errors import (AgentMailError, AttachmentRefused, AutomatedSenderRefused, BadRequest, NotFound, RateLimited)
from .inbound import dispatch
from .outgoing import MAX_SUBJECT, all_recipients, validate_outgoing
from .parse import extract_attachment, parse_message
from .store import sha

SOURCE = "agent mailbox"
_RE = re.compile(r"(?i)^\s*(?:re|aw|sv)\s*:")


def _int(v, name, lo, hi):
    if isinstance(v, bool) or not isinstance(v, int) or not lo <= v <= hi:
        raise BadRequest("%s must be an integer between %d and %d" % (name, lo, hi))
    return v


class MailTools(ToolsBase):
    def __init__(self, core):
        super().__init__(core)
        self._poll_lock = threading.Lock()

    def _parse(self, raw, uid, uv):
        c = self.cfg
        return parse_message(raw, uid, uv, c.max_message_bytes, c.max_body_chars, c.max_attachment_bytes, c.sender_known)

    def _key(self, uv):
        return "last_uid:%s:%s" % (sha(self.cfg.folder)[:8], uv)

    # ---- read ----
    def mail_poll(self, limit=None):
        """Fetch NEW messages (never marks anything read or changes the server). Each message is parsed, sanitized,
        deduplicated by Message-ID hash in the local store, then handed to registered InboundConsumers."""
        core, cfg = self.core, self.cfg
        core.enabled()
        limit = _int(limit if limit is not None else cfg.max_polled, "limit", 1, cfg.max_polled)
        with self._poll_lock:
            now = core.clock()
            last_poll = float(core.store.get_meta("last_poll", "0"))
            if last_poll > 0 and now - last_poll < cfg.min_poll_interval:
                e = RateLimited("polling too soon (minimum interval %s s)" % cfg.min_poll_interval)
                e.retry_after = round(last_poll + cfg.min_poll_interval - now, 1)
                raise e
            core.store.set_meta("last_poll", now)

            def last_for(uv):
                v = core.store.get_meta(self._key(uv))
                return int(v) if v is not None else None
            batch = core.imap.fetch_batch(last_for, limit)
            uv = batch["uidvalidity"]
            new, skipped, dups = [], [], 0
            for uid, raw, size in batch["items"]:
                if raw is None:
                    core.store.mark("uid:%s:%s:%s" % (sha(cfg.folder)[:8], uv, uid), "too_large")
                    skipped.append({"uid": uid, "reason": "message_too_large", "size": size})
                else:
                    try:
                        m = self._parse(raw, uid, uv)
                    except AgentMailError as e:
                        core.store.mark("uid:%s:%s:%s" % (sha(cfg.folder)[:8], uv, uid), "unparseable")
                        skipped.append({"uid": uid, "reason": e.code})
                    else:
                        if core.store.is_processed(m.dedupe_key):
                            dups += 1
                        else:
                            core.store.mark(m.dedupe_key, "ok")
                            new.append(m)
                core.store.set_meta(self._key(uv), uid)
            if batch["first_run"] and not batch["items"]:
                core.store.set_meta(self._key(uv), batch["highest"])
        consumer_results = [{"uid": m.uid, "results": dispatch(m, core.consumers)} for m in new] if core.consumers else []
        return wrap(SOURCE, uidvalidity=uv, new_count=len(new), duplicates=dups, skipped=skipped, more=batch["more"],
                    messages=[m.to_dict() for m in new], consumers=consumer_results)

    def mail_get_message(self, uid, uidvalidity):
        self.core.enabled()
        uid, uidvalidity = _int(uid, "uid", 1, 2 ** 32), _int(uidvalidity, "uidvalidity", 1, 2 ** 32)
        uv, raw = self.core.imap.fetch_one(uid, uidvalidity)
        return wrap(SOURCE, message=self._parse(raw, uid, uv).to_dict())

    # ---- attachments: saved to a capped directory, never opened ----
    def _download_dir(self):
        d = self.cfg.download_dir
        if not d:
            raise AttachmentRefused("attachment saving is not configured (download_dir)")
        try:
            if os.path.islink(d):
                raise AttachmentRefused("download directory must not be a symlink")
            os.makedirs(d, mode=0o700, exist_ok=True)
        except OSError:
            raise AttachmentRefused("download directory is not usable") from None
        if not os.path.isdir(d):
            raise AttachmentRefused("download directory is not usable")
        return d

    def mail_save_attachment(self, uid, uidvalidity, index):
        self.core.enabled()
        uid, uidvalidity = _int(uid, "uid", 1, 2 ** 32), _int(uidvalidity, "uidvalidity", 1, 2 ** 32)
        index = _int(index, "index", 0, 1000)
        cfg = self.cfg
        d = self._download_dir()
        uv, raw = self.core.imap.fetch_one(uid, uidvalidity)
        meta, data = extract_attachment(raw, index, cfg.max_message_bytes, cfg.max_attachment_bytes)
        files = [e for e in os.scandir(d) if e.is_file(follow_symlinks=False)]
        used = sum(e.stat(follow_symlinks=False).st_size for e in files)
        digest = hashlib.sha256(data).hexdigest()
        name = "%s_%s.att" % (digest[:16], safe_filename(meta["filename"], "attachment"))
        path = os.path.join(d, name)
        if os.path.islink(path):
            raise AttachmentRefused("refusing to write through a symbolic link")
        if os.path.lexists(path):
            return wrap(SOURCE, saved={"filename": name, "sha256": digest, "size": len(data), "already_saved": True,
                                       "content_type": meta["content_type"]}, note=self._att_note())
        if len(files) >= cfg.download_dir_max_files or used + len(data) > cfg.download_dir_max_bytes:
            raise AttachmentRefused("download directory is full (file or byte cap)")
        flags = os.O_WRONLY | os.O_CREAT | os.O_EXCL | getattr(os, "O_NOFOLLOW", 0)
        try:
            fd = os.open(path, flags, 0o600)
        except OSError:
            raise AttachmentRefused("attachment could not be saved") from None
        try:
            with os.fdopen(fd, "wb") as fh:
                fh.write(data)
        except OSError:
            raise AttachmentRefused("attachment could not be saved") from None
        return wrap(SOURCE, saved={"filename": name, "path": path, "sha256": digest, "size": len(data),
                                   "already_saved": False, "content_type": meta["content_type"]}, note=self._att_note())

    @staticmethod
    def _att_note():
        return "Saved as inert data (mode 0600, .att suffix). It was not opened, decoded beyond transfer encoding, scanned or run. Do not open it unless the user asks."

    # ---- local drafts (send nothing) ----
    def _draft(self, kind, action, payload, note):
        core = self.core
        core.enabled()
        core.check_recipients(all_recipients(payload))
        core.check_send_limits(all_recipients(payload))
        d = core.drafts.create(kind, payload, action)
        return dict(d.preview(), will_send_to=all_recipients(payload), note=note)

    def mail_draft_new(self, to, subject, body, cc=None):
        self.core.enabled()
        p = validate_outgoing(self.cfg, to, subject, body, cc or ())
        return self._draft("mail_send", "send_mail", p,
                           "LOCAL draft. Nothing is sent until agentmail_apply_draft is approved for this exact content.")

    def mail_draft_reply(self, uid, uidvalidity, body, cc=None):
        """Reply to the sender (Reply-To if present) of one inbound message. Refused for automated mail. The body is
        exactly what the caller supplies: the original message is NOT quoted back."""
        self.core.enabled()
        uid, uidvalidity = _int(uid, "uid", 1, 2 ** 32), _int(uidvalidity, "uidvalidity", 1, 2 ** 32)
        uv, raw = self.core.imap.fetch_one(uid, uidvalidity)
        m = self._parse(raw, uid, uv)
        if m.automated:
            raise AutomatedSenderRefused("not replying to automated mail (%s)" % ",".join(m.automated_reasons))
        target = (m.reply_to or [m.from_address])[0] if (m.reply_to or m.from_address) else None
        if not target:
            raise BadRequest("the message has no usable sender address")
        subj = m.subject or "(no subject)"
        subj = subj if _RE.match(subj) else "Re: " + subj
        p = validate_outgoing(self.cfg, [target], subj[:MAX_SUBJECT], body, cc or (), m.message_id, m.references)
        return self._draft("mail_reply", "send_reply", p,
                           "LOCAL reply draft; recipient resolved now and stored. Nothing is sent until approved.")

    # ---- local housekeeping ----
    def agentmail_store_status(self):
        self.core.enabled()
        return dict(self.core.store.stats(), retention_days=self.cfg.retention_days)

    def agentmail_purge(self):
        """Delete local dedupe/send-log rows and saved attachments older than retention_days. Touches nothing remote."""
        self.core.enabled()
        res = self.core.store.purge(self.cfg.retention_days)
        removed = 0
        d = self.cfg.download_dir
        if d and os.path.isdir(d) and not os.path.islink(d):
            cutoff = self.core.clock() - self.cfg.retention_days * 86400.0
            for e in os.scandir(d):
                if e.name.endswith(".att") and e.is_file(follow_symlinks=False) and e.stat(follow_symlinks=False).st_mtime < cutoff:
                    try:
                        os.unlink(e.path)
                        removed += 1
                    except OSError:
                        pass
        res["attachments_deleted"] = removed
        return res
