"""Read-only IMAP over implicit TLS (imaplib.IMAP4_SSL). The wrapper exposes exactly three commands: UID SEARCH, UID FETCH
RFC822.SIZE and UID FETCH BODY.PEEK[] (PEEK does not set the Seen flag), on a mailbox opened with EXAMINE (readonly).
There is no STORE, COPY, MOVE, EXPUNGE, DELETE, APPEND or CREATE anywhere in this package, so reading mail can never change
the mailbox. Retries (reads only): transient network errors with exponential backoff; TLS and login errors never."""
import imaplib
import re
import socket
import ssl
import time

from .errors import (AgentMailError, AuthRequired, ConfigError, DisallowedRequest, NotFound, ProtocolError,
                     TlsRequired, TransportError)

_ALLOWED_UID_CMDS = ("SEARCH", "FETCH")
_FETCH_SPECS = ("(RFC822.SIZE)", "(BODY.PEEK[])")
_SIZE = re.compile(rb"RFC822\.SIZE\s+(\d+)")
_UID_SET = re.compile(r"^(?:ALL|UID \d{1,12}:\*)$")


def default_imap_factory(host, port, timeout, ctx):
    return imaplib.IMAP4_SSL(host, port, ssl_context=ctx, timeout=timeout)


class _Session:
    """One logged-in, read-only connection."""

    def __init__(self, conn, folder):
        self.conn, self.folder, self.uidvalidity = conn, folder, None

    def open_readonly(self):
        typ, _ = self.conn.select(self.folder, readonly=True)
        if typ != "OK":
            raise NotFound("mailbox folder could not be opened read-only")
        typ, data = self.conn.response("UIDVALIDITY")
        try:
            self.uidvalidity = int(data[0])
        except (TypeError, ValueError, IndexError):
            raise ProtocolError("server sent no UIDVALIDITY") from None

    def _uid(self, cmd, *args):
        if cmd not in _ALLOWED_UID_CMDS:
            raise DisallowedRequest("IMAP command is not on the read-only allow-list")
        if cmd == "FETCH" and args[1] not in _FETCH_SPECS:
            raise DisallowedRequest("IMAP fetch spec is not on the read-only allow-list")
        if cmd == "SEARCH" and not _UID_SET.match(" ".join(args)):
            raise DisallowedRequest("IMAP search is not on the allow-list")
        typ, data = self.conn.uid(cmd, *args)
        if typ != "OK":
            raise ProtocolError("IMAP server refused a read request")
        return data

    def search(self, spec):
        data = self._uid("SEARCH", *spec.split(" ", 1)) if spec != "ALL" else self._uid("SEARCH", "ALL")
        try:
            raw = data[0] if data and data[0] else b""
            return sorted(int(x) for x in raw.split())
        except (ValueError, AttributeError):
            raise ProtocolError("unparseable SEARCH response") from None

    def size(self, uid):
        for item in self._uid("FETCH", str(int(uid)), "(RFC822.SIZE)") or []:
            blob = item[0] if isinstance(item, tuple) else item
            m = _SIZE.search(blob if isinstance(blob, bytes) else b"")
            if m:
                return int(m.group(1))
        raise NotFound("message is gone or has no size")

    def body(self, uid):
        for item in self._uid("FETCH", str(int(uid)), "(BODY.PEEK[])") or []:
            if isinstance(item, tuple) and len(item) >= 2 and isinstance(item[1], (bytes, bytearray)):
                return bytes(item[1])
        raise NotFound("message is gone or empty")

    def close(self):
        try:
            self.conn.logout()
        except Exception:
            pass


class ImapReader:
    def __init__(self, cfg, factory=None, sleep=time.sleep):
        self.cfg, self.factory, self.sleep = cfg, factory or default_imap_factory, sleep

    def _connect(self):
        c = self.cfg
        if not c.imap_host:
            raise ConfigError("imap_host is not configured")
        if not callable(c.credential_provider):
            raise AuthRequired("no credential provider configured")
        user, secret = c.credential_provider()
        try:
            conn = self.factory(c.imap_host, c.imap_port, c.timeout, c.context())
        except ssl.SSLError:
            raise TlsRequired("TLS connection to the IMAP server failed") from None
        try:
            typ, _ = conn.login(user, secret)
            if typ != "OK":
                raise AuthRequired("IMAP login rejected")
        except AgentMailError:
            raise
        except imaplib.IMAP4.error:
            raise AuthRequired("IMAP login rejected") from None
        sess = _Session(conn, c.folder)
        try:
            sess.open_readonly()
        except Exception:
            sess.close()
            raise
        return sess

    def _run(self, fn):
        attempt = 0
        while True:
            sess = None
            try:
                sess = self._connect()
                return fn(sess)
            except AgentMailError:
                raise
            except ssl.SSLError:
                raise TlsRequired("TLS error talking to the IMAP server") from None
            except (imaplib.IMAP4.abort, OSError, socket.timeout):
                if attempt >= self.cfg.max_retries:
                    raise TransportError("IMAP server unreachable") from None
                self.sleep(self.cfg.base_delay * (2 ** attempt))
                attempt += 1
            except imaplib.IMAP4.error:
                raise ProtocolError("IMAP protocol error") from None
            finally:
                if sess is not None:
                    sess.close()

    def fetch_batch(self, get_last_uid, limit):
        """-> {uidvalidity, items [(uid, raw_or_None, size)], more, first_run, highest}. get_last_uid(uidvalidity) -> int or None
        (None = first run: only the newest initial_backfill messages are taken). Oversized messages are not downloaded."""
        c = self.cfg

        def op(s):
            last = get_last_uid(s.uidvalidity)
            first_run = last is None
            if first_run:
                every = s.search("ALL")
                highest = every[-1] if every else 0
                uids = every[-c.initial_backfill:] if c.initial_backfill else []
            else:
                uids = [u for u in s.search("UID %d:*" % (last + 1)) if u > last]
                highest = uids[-1] if uids else last
            more = len(uids) > limit
            items = []
            for uid in uids[:limit]:
                size = s.size(uid)
                items.append((uid, None if size > c.max_message_bytes else s.body(uid), size))
            return {"uidvalidity": s.uidvalidity, "items": items, "more": more, "first_run": first_run,
                    "highest": highest}
        return self._run(op)

    def fetch_one(self, uid, uidvalidity=None):
        """-> (uidvalidity, raw). A changed UIDVALIDITY means the UID no longer refers to the same message."""
        def op(s):
            if uidvalidity is not None and s.uidvalidity != uidvalidity:
                raise NotFound("mailbox was renumbered (UIDVALIDITY changed); poll again")
            size = s.size(uid)
            if size > self.cfg.max_message_bytes:
                from .errors import MessageTooLarge
                raise MessageTooLarge("message exceeds the size cap")
            return s.uidvalidity, s.body(uid)
        return self._run(op)
