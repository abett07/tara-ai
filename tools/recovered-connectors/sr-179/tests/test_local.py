import os
import sqlite3
import tempfile
import unittest

from tara_crm import BadRequest, NotFound, SqliteProvider, Unsupported

SCHEMA = """
CREATE TABLE companies (id TEXT PRIMARY KEY, name TEXT, domain TEXT, industry TEXT, phone TEXT, created TEXT, updated TEXT);
CREATE TABLE contacts (id TEXT PRIMARY KEY, firstname TEXT, lastname TEXT, jobtitle TEXT, email TEXT, phone TEXT,
                       company TEXT, company_id TEXT, created TEXT, updated TEXT);
CREATE TABLE deals (id TEXT PRIMARY KEY, dealname TEXT, amount TEXT, dealstage TEXT, company_id TEXT, contact_id TEXT);
CREATE TABLE notes (id TEXT PRIMARY KEY, object_type TEXT, object_id TEXT, body TEXT, timestamp TEXT);
INSERT INTO companies VALUES ('c1','Acme Corp','acme.test','Tools','+1 555 000 1111','2026-01-01','2026-01-02');
INSERT INTO companies VALUES ('c2','Globex','globex.test','Energy',NULL,NULL,NULL);
INSERT INTO contacts VALUES ('p1','Ada','Lovelace','Engineer','ada@acme.test','555-123-4567','Acme Corp','c1','2026-01-01','2026-01-03');
INSERT INTO contacts VALUES ('p2','Alan','Turing','Analyst','alan@acme.test',NULL,'Acme Corp','c1',NULL,NULL);
INSERT INTO contacts VALUES ('p3','Grace','Hopper','Admiral','grace@globex.test',NULL,'Globex','c2',NULL,NULL);
INSERT INTO deals VALUES ('d1','Acme renewal','5000','open','c1','p1');
INSERT INTO deals VALUES ('d2','Acme upsell','9000','open','c1','p2');
INSERT INTO notes VALUES ('n1','contact','p1','called her','2026-01-05');
INSERT INTO notes VALUES ('n2','contact','p1','sent quote','2026-01-06');
INSERT INTO notes VALUES ('n3','deal','d1','pricing agreed','2026-01-07');
"""
CF = ["firstname", "lastname", "jobtitle"]


def mem():
    c = sqlite3.connect(":memory:", check_same_thread=False)
    c.executescript(SCHEMA)
    return SqliteProvider(conn=c)


class TestLocal(unittest.TestCase):
    def setUp(self):
        self.p = mem()

    def test_search_by_name_case_insensitive(self):
        recs, nxt = self.p.search("contact", "LOVE", CF, 10, None)
        self.assertEqual([r["id"] for r in recs], ["p1"])
        self.assertIsNone(nxt)

    def test_search_multiple_terms_are_anded(self):
        self.assertEqual([r["id"] for r in self.p.search("contact", "ada acme", CF, 10, None)[0]], ["p1"])
        self.assertEqual(self.p.search("contact", "ada globex", CF, 10, None)[0], [])

    def test_search_does_not_match_email_or_phone(self):
        self.assertEqual(self.p.search("contact", "ada@acme.test", CF, 10, None)[0], [])
        self.assertEqual(self.p.search("contact", "555-123", CF, 10, None)[0], [])

    def test_like_wildcards_are_escaped(self):
        self.assertEqual(self.p.search("contact", "%", CF, 10, None)[0], [])
        self.assertEqual(self.p.search("contact", "_da", CF, 10, None)[0], [])
        self.assertEqual(self.p.search("company", "a%", ["name"], 10, None)[0], [])

    def test_sql_injection_in_query_is_inert(self):
        self.assertEqual(self.p.search("contact", "x' OR '1'='1", CF, 10, None)[0], [])
        self.assertEqual(self.p.search("contact", "'; DROP TABLE contacts;--", CF, 10, None)[0], [])
        self.assertEqual(len(self.p.list("contact", CF, 10, None)[0]), 3)

    def test_only_requested_fields_selected(self):
        recs, _ = self.p.search("contact", "ada", ["firstname"], 10, None)
        self.assertEqual(recs[0]["properties"], {"firstname": "Ada"})
        self.assertEqual(recs[0]["created"], "2026-01-01")

    def test_unknown_columns_are_ignored(self):
        recs, _ = self.p.get("contact", "p1", ["firstname", "nope", "x;y"]), None
        self.assertEqual(recs[0]["properties"] if isinstance(recs, tuple) else recs["properties"], {"firstname": "Ada"})

    def test_get_and_missing(self):
        self.assertEqual(self.p.get("deal", "d1", ["dealname"])["properties"], {"dealname": "Acme renewal"})
        with self.assertRaises(NotFound):
            self.p.get("deal", "zzz", ["dealname"])

    def test_bad_ids_and_cursors(self):
        for bad in ("p1'; --", "", "a b", None):
            with self.assertRaises(ValueError, msg=repr(bad)):
                self.p.get("contact", bad, CF)
        with self.assertRaises(ValueError):
            self.p.list("contact", CF, 5, "1; DROP")

    def test_list_paging(self):
        a, c1 = self.p.list("contact", CF, 2, None)
        b, c2 = self.p.list("contact", CF, 2, c1)
        self.assertEqual([r["id"] for r in a], ["p1", "p2"])
        self.assertEqual([r["id"] for r in b], ["p3"])
        self.assertIsNotNone(c1)
        self.assertIsNone(c2)

    def test_related(self):
        ids = lambda *a: sorted(r["id"] for r in self.p.related(*a)[0])
        self.assertEqual(ids("contact", "p1", "company", ["name"], 10, None), ["c1"])
        self.assertEqual(ids("company", "c1", "contact", CF, 10, None), ["p1", "p2"])
        self.assertEqual(ids("deal", "d2", "contact", CF, 10, None), ["p2"])
        self.assertEqual(ids("deal", "d1", "company", ["name"], 10, None), ["c1"])
        self.assertEqual(ids("contact", "p1", "deal", ["dealname"], 10, None), ["d1"])
        self.assertEqual(ids("company", "c1", "deal", ["dealname"], 10, None), ["d1", "d2"])
        self.assertEqual(ids("contact", "p1", "note", ["body"], 10, None), ["n1", "n2"])
        self.assertEqual(ids("deal", "d1", "note", ["body", "timestamp"], 10, None), ["n3"])
        self.assertEqual(ids("contact", "p3", "note", ["body"], 10, None), [])

    def test_related_unsupported(self):
        with self.assertRaises(Unsupported):
            self.p.related("note", "n1", "contact", CF, 5, None)
        with self.assertRaises(Unsupported):
            self.p.related("contact", "p1", "contact", CF, 5, None)

    def test_notes_not_listable_or_searchable(self):
        with self.assertRaises(Unsupported):
            self.p.list("note", ["body"], 5, None)
        with self.assertRaises(Unsupported):
            self.p.search("note", "x", ["body"], 5, None)

    def test_read_only_and_no_writes(self):
        self.assertFalse(self.p.supports_writes)
        with self.assertRaises(sqlite3.Error):
            self.p.conn.execute("DELETE FROM contacts")
        with self.assertRaises(Unsupported):
            self.p.apply("add_note", {})

    def test_missing_table(self):
        p = SqliteProvider(conn=sqlite3.connect(":memory:"))
        with self.assertRaises(NotFound):
            p.list("contact", CF, 5, None)


class TestFiles(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)

    def test_open_db_file_read_only(self):
        path = os.path.join(self.dir.name, "crm.db")
        c = sqlite3.connect(path)
        c.executescript(SCHEMA)
        c.commit()
        c.close()
        p = SqliteProvider(path)
        self.assertEqual(len(p.list("company", ["name"], 10, None)[0]), 2)
        with self.assertRaises(sqlite3.Error):
            p.conn.execute("DELETE FROM companies")

    def test_missing_file(self):
        with self.assertRaises(ValueError):
            SqliteProvider(os.path.join(self.dir.name, "nope.db"))
        with self.assertRaises(ValueError):
            SqliteProvider()

    def _csv(self, name, text):
        with open(os.path.join(self.dir.name, name), "w", encoding="utf-8") as f:
            f.write(text)

    def test_from_csv(self):
        self._csv("contacts.csv", "id,firstname,lastname,email\n1,Ada,Lovelace,ada@x.test\n2,Alan,Turing\n")
        self._csv("notes.csv", "id,object_type,object_id,body,timestamp\nn1,contact,1,hello,2026-01-01\n")
        p = SqliteProvider.from_csv(self.dir.name)
        self.assertEqual([r["id"] for r in p.search("contact", "turing", ["firstname"], 5, None)[0]], ["2"])
        self.assertEqual(p.related("contact", "1", "note", ["body"], 5, None)[0][0]["properties"]["body"], "hello")
        with self.assertRaises(NotFound):
            p.list("deal", ["dealname"], 5, None)

    def test_csv_bad_headers(self):
        for head in ("id,First Name", "id,id", "firstname", "id,x;y", ""):
            self._csv("contacts.csv", head + "\n1,a\n")
            with self.assertRaises(ValueError, msg=head):
                SqliteProvider.from_csv(self.dir.name)

    def test_csv_row_cap(self):
        self._csv("contacts.csv", "id,firstname\n" + "".join("%d,a\n" % i for i in range(10)))
        with self.assertRaises(ValueError):
            SqliteProvider.from_csv(self.dir.name, max_rows=5)

    def test_csv_values_are_not_executed(self):
        self._csv("contacts.csv", "id,firstname\n1,\"'); DROP TABLE contacts;--\"\n")
        p = SqliteProvider.from_csv(self.dir.name)
        self.assertEqual(p.get("contact", "1", ["firstname"])["properties"]["firstname"], "'); DROP TABLE contacts;--")
