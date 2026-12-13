import hashlib
import os
import sqlite3
import tempfile
import unittest
from unittest import mock

from tara_imessage import AccessDenied, ChatDB, DbError, RelayConfig

from .helpers import ALICE, BOB, CAROL, NOW, STRANGER, Clock, build_db, make_stack, ns


def sha(path):
    with open(path, "rb") as f:
        return hashlib.sha256(f.read()).hexdigest()


class ChatDBTests(unittest.TestCase):
    def setUp(self):
        self.s = make_stack(self)
        self.db = self.s.db

    def test_chats_with_participants(self):
        chats = {c["id"]: c for c in self.db.chats()}
        self.assertEqual(set(chats), {1, 2, 3, 4, 5})
        self.assertEqual(chats[1]["participants"], [ALICE])
        self.assertEqual(chats[3]["participants"], sorted([ALICE, BOB]))
        self.assertTrue(chats[3]["is_group"])
        self.assertFalse(chats[1]["is_group"])
        self.assertEqual(chats[3]["display_name"], "Family")
        self.assertEqual(chats[1]["messages"], 4)
        self.assertEqual(chats[1]["last_ts"], NOW - 290)

    def test_chats_newest_first(self):
        ids = [c["id"] for c in self.db.chats()]
        self.assertEqual(ids, [5, 4, 3, 2, 1])

    def test_messages_decoded_and_reactions_hidden(self):
        msgs = self.db.messages(1, 50)
        self.assertEqual([m["rowid"] for m in msgs], [3, 2, 1])          # tapback (4) excluded, newest first
        self.assertEqual(msgs[0]["text"], "secret code 1234 from attributed body")
        self.assertEqual(msgs[0]["text_source"], "attributedBody")
        self.assertEqual(msgs[1]["from_me"], True)
        self.assertIsNone(msgs[1]["handle"])
        self.assertEqual(msgs[2]["handle"], ALICE)
        self.assertEqual(msgs[2]["ts"], NOW - 500)

    def test_paging_and_limit(self):
        self.assertEqual([m["rowid"] for m in self.db.messages(1, 1)], [3])
        self.assertEqual([m["rowid"] for m in self.db.messages(1, 5, before_rowid=3)], [2, 1])

    def test_attachments_flag(self):
        self.assertTrue(self.db.messages(2, 5)[0]["has_attachments"])

    def test_recent_scan(self):
        r = self.db.recent(3)
        self.assertEqual([m["rowid"] for m in r], [8, 7, 6])

    def test_bound_parameters_only(self):
        with self.assertRaises(ValueError):
            self.db.messages("1 OR 1=1", 5)
        self.assertEqual(self.db.messages(999, 5), [])

    def test_snapshot_is_a_copy_in_a_private_dir(self):
        before = sha(self.s.db_path)
        self.db.chats()
        d = self.db._dir
        self.assertNotEqual(d, os.path.dirname(self.s.db_path))
        self.assertEqual(oct(os.stat(d).st_mode & 0o777), "0o700")
        self.assertEqual(oct(os.stat(os.path.join(d, "chat.db")).st_mode & 0o777), "0o600")
        self.assertEqual(sha(self.s.db_path), before)          # live file untouched
        self.assertEqual(sha(os.path.join(d, "chat.db")), before)

    def test_snapshot_is_read_only(self):
        c = self.db.conn()
        with self.assertRaises(sqlite3.OperationalError):
            c.execute("DELETE FROM message")
        with self.assertRaises(sqlite3.OperationalError):
            c.execute("CREATE TABLE x (a)")

    def test_ttl_refresh(self):
        self.db.chats()
        self.db.chats()
        self.assertEqual(self.db.snapshots_taken, 1)
        old = self.db._dir
        self.s.clock.advance(14)
        self.db.chats()
        self.assertEqual(self.db.snapshots_taken, 1)
        self.s.clock.advance(2)
        self.db.chats()
        self.assertEqual(self.db.snapshots_taken, 2)
        self.assertFalse(os.path.exists(old))                   # old copy deleted

    def test_new_rows_visible_after_refresh(self):
        self.db.chats()
        con = sqlite3.connect(self.s.db_path)
        con.execute("INSERT INTO message (ROWID,guid,text,handle_id,date,is_from_me) VALUES (99,'g',?,1,?,0)", ("brand new", ns(NOW)))
        con.execute("INSERT INTO chat_message_join VALUES (1,99)")
        con.commit()
        con.close()
        self.assertNotIn(99, [m["rowid"] for m in self.db.messages(1, 50)])
        self.s.clock.advance(20)
        self.assertEqual(self.db.messages(1, 1)[0]["rowid"], 99)

    def test_close_removes_copy(self):
        self.db.chats()
        d = self.db._dir
        self.db.close()
        self.assertFalse(os.path.exists(d))
        self.db.close()                                          # idempotent

    def test_wal_contents_are_copied(self):
        path = os.path.join(self.s.tmp, "wal.db")
        build_db(path)
        live = sqlite3.connect(path)
        live.execute("PRAGMA journal_mode=WAL")
        live.execute("PRAGMA wal_autocheckpoint=0")
        live.execute("INSERT INTO message (ROWID,guid,text,handle_id,date,is_from_me) VALUES (50,'g','only in the wal',1,?,0)", (ns(NOW),))
        live.execute("INSERT INTO chat_message_join VALUES (1,50)")
        live.commit()
        self.assertTrue(os.path.exists(path + "-wal") and os.path.getsize(path + "-wal") > 0)
        self.addCleanup(live.close)
        cfg = RelayConfig(enabled=True, db_path=path, snapshot_dir=self.s.tmp)
        db = ChatDB(cfg, Clock())
        self.addCleanup(db.close)
        self.assertEqual(db.messages(1, 1)[0]["text"], "only in the wal")

    def test_missing_file(self):
        db = ChatDB(RelayConfig(db_path=os.path.join(self.s.tmp, "nope.db"), snapshot_dir=self.s.tmp))
        with self.assertRaises(DbError):
            db.chats()
        with self.assertRaises(DbError):
            ChatDB(RelayConfig(db_path=None)).chats()

    def test_directory_is_not_a_database(self):
        with self.assertRaises(DbError):
            ChatDB(RelayConfig(db_path=self.s.tmp, snapshot_dir=self.s.tmp)).chats()

    def test_permission_error_mentions_full_disk_access(self):
        with mock.patch("tara_imessage.chatdb.os.stat", side_effect=PermissionError()):
            with self.assertRaises(AccessDenied) as cm:
                ChatDB(RelayConfig(db_path="/x/chat.db")).chats()
        self.assertIn("Full Disk Access", str(cm.exception))

    def test_copy_permission_error(self):
        snap = tempfile.mkdtemp(dir=self.s.tmp)
        with mock.patch("tara_imessage.chatdb.shutil.copyfile", side_effect=PermissionError()):
            db = ChatDB(RelayConfig(db_path=self.s.db_path, snapshot_dir=snap))
            with self.assertRaises(AccessDenied):
                db.chats()
        self.assertEqual(os.listdir(snap), [])                   # nothing left behind

    def test_too_large(self):
        db = ChatDB(RelayConfig(db_path=self.s.db_path, snapshot_dir=self.s.tmp, max_db_bytes=1024))
        with self.assertRaises(DbError):
            db.chats()

    def test_corrupt_file(self):
        bad = os.path.join(self.s.tmp, "bad.db")
        with open(bad, "wb") as f:
            f.write(b"this is not sqlite" * 200)
        snap = tempfile.mkdtemp(dir=self.s.tmp)
        db = ChatDB(RelayConfig(db_path=bad, snapshot_dir=snap))
        with self.assertRaises(DbError):
            db.chats()
        self.assertEqual(os.listdir(snap), [])

    def test_missing_required_column_named(self):
        p = os.path.join(self.s.tmp, "old.db")
        build_db(p, columns_missing=("handle_id INTEGER",))
        db = ChatDB(RelayConfig(db_path=p, snapshot_dir=self.s.tmp))
        with self.assertRaises(DbError) as cm:
            db.chats()
        self.assertIn("message.handle_id", str(cm.exception))

    def test_missing_table(self):
        p = os.path.join(self.s.tmp, "t.db")
        build_db(p, drop_tables=("chat_handle_join",))
        with self.assertRaises(DbError) as cm:
            ChatDB(RelayConfig(db_path=p, snapshot_dir=self.s.tmp)).chats()
        self.assertIn("chat_handle_join", str(cm.exception))

    def test_optional_columns_may_be_absent(self):
        p = os.path.join(self.s.tmp, "min.db")
        build_db(p, columns_missing=("attributedBody BLOB", "associated_message_type INTEGER", "cache_has_attachments INTEGER",
                                     "service TEXT"))
        db = ChatDB(RelayConfig(db_path=p, snapshot_dir=self.s.tmp))
        self.addCleanup(db.close)
        msgs = db.messages(1, 10)
        self.assertEqual(len(msgs), 4)                           # no reaction filter without the column
        self.assertIsNone(msgs[0]["service"])
        self.assertEqual(msgs[3]["text"], "hello from alice")
