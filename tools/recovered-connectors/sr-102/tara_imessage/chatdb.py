"""Read-only access to a Messages chat.db SNAPSHOT.

Copy-on-read: the live database (and its -wal/-shm files, which hold recent messages) is COPIED into a private
temp directory (mode 0700) and the copy is opened with sqlite URI mode=ro + query_only. The live file is never
opened by sqlite, so Messages.app's database cannot be locked, modified or corrupted by us. The copy is refreshed
after snapshot_ttl seconds and deleted by close(). It holds your whole message history in clear text while it
exists: put snapshot_dir on tmpfs/encrypted storage if that matters to you.

Only table/column names from fixed lists are ever put into SQL; every value is a bound parameter.
ASSUMPTION / UNVERIFIED: the schema subset below is from memory of macOS chat.db and may change with macOS updates;
a missing required column raises DbError naming it instead of guessing."""
import os
import shutil
import sqlite3
import stat
import tempfile
import threading
import time
from urllib.parse import quote

from .decode import apple_time_to_unix, message_text
from .errors import AccessDenied, DbError

REQUIRED = {
    "message": ("ROWID", "text", "handle_id", "date", "is_from_me"),
    "handle": ("ROWID", "id"),
    "chat": ("ROWID", "guid", "chat_identifier"),
    "chat_message_join": ("chat_id", "message_id"),
    "chat_handle_join": ("chat_id", "handle_id"),
}
OPTIONAL = {
    "message": ("guid", "attributedBody", "associated_message_type", "cache_has_attachments", "service"),
    "chat": ("display_name", "style", "service_name"),
}


class ChatDB:
    def __init__(self, cfg, clock=time.time):
        self.cfg, self._clock = cfg, clock
        self._conn, self._dir, self._taken, self._cols = None, None, 0.0, {}
        self.lock = threading.RLock()
        self.snapshots_taken = 0

    # ---- snapshot -------------------------------------------------------------------------------------------
    def _drop(self):
        if self._conn is not None:
            try:
                self._conn.close()
            except sqlite3.Error:
                pass
        self._conn = None
        if self._dir:
            shutil.rmtree(self._dir, ignore_errors=True)
        self._dir = None

    def close(self):
        with self.lock:
            self._drop()

    def _take(self):
        src = self.cfg.db_path
        if not src:
            raise DbError("db_path is not configured")
        try:
            st = os.stat(src)
        except PermissionError:
            raise AccessDenied("cannot read the Messages database: grant Full Disk Access to the app running the "
                               "relay (System Settings > Privacy & Security)") from None
        except OSError:
            raise DbError("Messages database not found") from None
        if not stat.S_ISREG(st.st_mode):
            raise DbError("db_path is not a regular file")
        if st.st_size > self.cfg.max_db_bytes:
            raise DbError("database larger than max_db_bytes; refusing to copy")
        tmp = tempfile.mkdtemp(prefix="tara_imsg_", dir=self.cfg.snapshot_dir)
        os.chmod(tmp, 0o700)
        conn = None
        try:
            dst = os.path.join(tmp, "chat.db")
            for suffix in ("", "-wal", "-shm"):
                s = src + suffix
                if os.path.isfile(s):
                    shutil.copyfile(s, dst + suffix)
                    os.chmod(dst + suffix, 0o600)
            uri = "file:" + quote(dst) + "?mode=ro"
            conn = sqlite3.connect(uri, uri=True, check_same_thread=False)
            conn.row_factory = sqlite3.Row
            conn.execute("PRAGMA query_only=ON")
            self._cols = self._check_schema(conn)
        except BaseException as e:
            if conn is not None:
                conn.close()
            shutil.rmtree(tmp, ignore_errors=True)
            if isinstance(e, PermissionError):
                raise AccessDenied("cannot read the Messages database: grant Full Disk Access") from None
            if isinstance(e, sqlite3.Error):
                raise DbError("cannot open the database snapshot (%s)" % type(e).__name__) from None
            raise
        self._conn, self._dir, self._taken = conn, tmp, self._clock()
        self.snapshots_taken += 1

    @staticmethod
    def _check_schema(conn):
        cols, missing = {}, []
        for table, req in REQUIRED.items():
            have = {r[1] for r in conn.execute("PRAGMA table_info(%s)" % table)}
            cols[table] = have
            missing += ["%s.%s" % (table, c) for c in req if c not in have]
        if missing:
            raise DbError("unexpected Messages schema (macOS update?); missing: " + ", ".join(missing))
        return cols

    def conn(self):
        with self.lock:
            if self._conn is None or self._clock() - self._taken >= self.cfg.snapshot_ttl:
                self._drop()
                self._take()
            return self._conn

    def _opt(self, table, col, alias, prefix):
        return ("%s.%s AS %s" % (prefix, col, alias)) if col in self._cols.get(table, ()) else "NULL AS %s" % alias

    # ---- queries --------------------------------------------------------------------------------------------
    def chats(self, cap=2000):
        """All chats, newest activity first, with participants. (Visibility filtering happens in the service.)"""
        with self.lock:
            c = self.conn()
            sel = ("SELECT c.ROWID AS id, c.guid AS guid, c.chat_identifier AS ident, %s, %s, "
                   "(SELECT MAX(m.date) FROM chat_message_join j JOIN message m ON m.ROWID = j.message_id "
                   "WHERE j.chat_id = c.ROWID) AS last_date, "
                   "(SELECT COUNT(*) FROM chat_message_join j WHERE j.chat_id = c.ROWID) AS n "
                   "FROM chat c ORDER BY last_date IS NULL, last_date DESC LIMIT ?") % (
                self._opt("chat", "display_name", "display_name", "c"), self._opt("chat", "style", "style", "c"))
            out = []
            for r in c.execute(sel, (int(cap),)).fetchall():
                parts = [p[0] for p in c.execute(
                    "SELECT h.id FROM chat_handle_join j JOIN handle h ON h.ROWID = j.handle_id "
                    "WHERE j.chat_id = ? ORDER BY h.id", (r["id"],)).fetchall() if p[0]]
                out.append({"id": r["id"], "guid": r["guid"], "identifier": r["ident"], "display_name": r["display_name"],
                            "is_group": r["style"] == 43 or len(parts) > 1, "participants": parts,
                            "last_ts": apple_time_to_unix(r["last_date"]), "messages": r["n"]})
            return out

    def _msg_select(self):
        return ("SELECT m.ROWID AS rowid, j.chat_id AS chat_id, m.text AS text, %s, m.date AS date, "
                "m.is_from_me AS from_me, h.id AS handle, %s, %s, %s "
                "FROM message m JOIN chat_message_join j ON j.message_id = m.ROWID "
                "LEFT JOIN handle h ON h.ROWID = m.handle_id ") % (
            self._opt("message", "attributedBody", "body", "m"), self._opt("message", "service", "service", "m"),
            self._opt("message", "cache_has_attachments", "att", "m"), self._opt("message", "guid", "guid", "m"))

    def _no_reactions(self):
        return ("AND (m.associated_message_type IS NULL OR m.associated_message_type = 0) "
                if "associated_message_type" in self._cols.get("message", ()) else "")

    def _row(self, r):
        text, src = message_text(r["text"], r["body"], self.cfg.max_attr_bytes)
        return {"rowid": r["rowid"], "chat_id": r["chat_id"], "guid": r["guid"], "text": text, "text_source": src,
                "from_me": bool(r["from_me"]), "handle": None if r["from_me"] else r["handle"],
                "ts": apple_time_to_unix(r["date"]), "service": r["service"], "has_attachments": bool(r["att"])}

    def messages(self, chat_id, limit, before_rowid=None):
        with self.lock:
            c = self.conn()
            sql = self._msg_select() + "WHERE j.chat_id = ? " + self._no_reactions()
            args = [int(chat_id)]
            if before_rowid is not None:
                sql += "AND m.ROWID < ? "
                args.append(int(before_rowid))
            sql += "ORDER BY m.ROWID DESC LIMIT ?"
            args.append(int(limit))
            return [self._row(r) for r in c.execute(sql, args).fetchall()]

    def recent(self, scan_limit):
        """Most recent messages over all chats (bounded scan used by search)."""
        with self.lock:
            c = self.conn()
            sql = self._msg_select() + "WHERE 1 = 1 " + self._no_reactions() + "ORDER BY m.ROWID DESC LIMIT ?"
            return [self._row(r) for r in c.execute(sql, (int(scan_limit),)).fetchall()]
