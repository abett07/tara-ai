"""Local, offline, read-only CRM adapter over SQLite or CSV files (privacy-first: no network, no token).

Tables (TEXT columns; only columns that exist are used):
  contacts(id, firstname, lastname, jobtitle, email, phone, company, company_id, created, updated, ...)
  companies(id, name, domain, industry, ..., created, updated)
  deals(id, dealname, amount, dealstage, pipeline, closedate, company_id, contact_id, created, updated)
  notes(id, object_type, object_id, body, timestamp)
Search never looks at e-mail/phone columns (no lookup-by-PII oracle). Writes are not supported.
"""
import csv
import os
import re
import sqlite3
from urllib.parse import quote

from .errors import BadRequest, NotFound, Unsupported
from .provider import CrmProvider

TABLES = {"contact": "contacts", "company": "companies", "deal": "deals", "note": "notes"}
SEARCH_COLS = {"contact": ("firstname", "lastname", "jobtitle", "company"),
               "company": ("name", "domain", "industry"), "deal": ("dealname",)}
_COL = re.compile(r"^[a-z][a-z0-9_]{0,63}$")
_ID = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")
_CURSOR = re.compile(r"^\d{1,18}$")
MAX_ROWS, MAX_FILE_BYTES = 50000, 20 * 1024 * 1024
# (from, to) -> (where clause on the target table, how the ? is bound)
_REL = {
    ("contact", "company"): ("id = (SELECT company_id FROM contacts WHERE id = ?)", "id"),
    ("company", "contact"): ("company_id = ?", "id"),
    ("deal", "company"): ("id = (SELECT company_id FROM deals WHERE id = ?)", "id"),
    ("deal", "contact"): ("id = (SELECT contact_id FROM deals WHERE id = ?)", "id"),
    ("company", "deal"): ("company_id = ?", "id"),
    ("contact", "deal"): ("contact_id = ?", "id"),
}


class SqliteProvider(CrmProvider):
    name = "local"
    supports_writes = False

    def __init__(self, path=None, conn=None):
        if conn is None:
            if not path or not os.path.isfile(path):
                raise ValueError("database file not found")
            conn = sqlite3.connect("file:%s?mode=ro" % quote(os.path.abspath(path)), uri=True,
                                   check_same_thread=False)
        conn.execute("PRAGMA query_only = ON")
        conn.row_factory = sqlite3.Row
        self.conn, self._cols = conn, {}

    @classmethod
    def from_csv(cls, directory, max_rows=MAX_ROWS):
        """Load contacts.csv, companies.csv, deals.csv, notes.csv (any subset) into memory."""
        conn = sqlite3.connect(":memory:", check_same_thread=False)
        for table in TABLES.values():
            p = os.path.join(directory, table + ".csv")
            if not os.path.isfile(p):
                continue
            if os.path.getsize(p) > MAX_FILE_BYTES:
                raise ValueError("%s.csv is too large" % table)
            with open(p, "r", encoding="utf-8-sig", newline="") as f:
                rd = csv.reader(f)
                head = next(rd, None)
                if not head or any(not _COL.match(h or "") for h in head) or len(set(head)) != len(head) \
                        or "id" not in head:
                    raise ValueError("%s.csv needs a header of lowercase column names including id" % table)
                conn.execute("CREATE TABLE %s (%s)" % (table, ", ".join('"%s" TEXT' % h for h in head)))
                for n, row in enumerate(rd):
                    if n >= max_rows:
                        raise ValueError("%s.csv has too many rows" % table)
                    row = (row + [""] * len(head))[:len(head)]
                    conn.execute("INSERT INTO %s VALUES (%s)" % (table, ",".join("?" * len(head))), row)
        conn.commit()
        return cls(conn=conn)

    def close(self):
        try:
            self.conn.close()
        except Exception:
            pass

    def __del__(self):
        self.close()

    # ---- helpers ----
    def _columns(self, table):
        if table not in self._cols:
            try:
                self._cols[table] = [r["name"] for r in self.conn.execute('PRAGMA table_info("%s")' % table)]
            except sqlite3.Error:
                self._cols[table] = []
        return self._cols[table]

    def _select(self, otype, fields):
        table = TABLES[otype]
        have = self._columns(table)
        if not have:
            raise NotFound("no %s table in this database" % table)
        pick = [f for f in fields if f in have and _COL.match(f)]
        extra = [c for c in ("created", "updated") if c in have and c not in pick]
        cols = ["id"] + [c for c in pick if c != "id"] + extra
        return table, "SELECT rowid AS _rid, %s FROM %s" % (", ".join('"%s"' % c for c in cols), table), pick

    def _run(self, otype, fields, where, params, limit, cursor):
        table, sql, pick = self._select(otype, fields)
        clauses, args = list(where), list(params)
        if cursor is not None:
            if not _CURSOR.match(str(cursor)):
                raise ValueError("invalid cursor")
            clauses.append("rowid > ?")
            args.append(int(cursor))
        if clauses:
            sql += " WHERE " + " AND ".join(clauses)
        sql += " ORDER BY rowid LIMIT ?"
        args.append(int(limit) + 1)
        try:
            rows = self.conn.execute(sql, args).fetchall()
        except sqlite3.Error:
            raise BadRequest("local query failed") from None
        more = len(rows) > limit
        rows = rows[:limit]
        recs = [{"id": str(r["id"]), "properties": {f: r[f] for f in pick if f != "id"},
                 "created": r["created"] if "created" in r.keys() else None,
                 "updated": r["updated"] if "updated" in r.keys() else None} for r in rows]
        return recs, (str(rows[-1]["_rid"]) if more and rows else None)

    # ---- reads ----
    def search(self, otype, query, fields, limit, cursor):
        if otype not in SEARCH_COLS:
            raise Unsupported("notes cannot be searched; read them via related()")
        have = set(self._columns(TABLES[otype]))
        cols = [c for c in SEARCH_COLS[otype] if c in have]
        terms = [t for t in re.split(r"\s+", query.strip()) if t][:5]
        if not cols or not terms:
            return [], None
        where, params = [], []
        for t in terms:
            like = "%" + t.replace("\\", "\\\\").replace("%", "\\%").replace("_", "\\_") + "%"
            where.append("(" + " OR ".join('"%s" LIKE ? ESCAPE \'\\\'' % c for c in cols) + ")")
            params += [like] * len(cols)
        return self._run(otype, fields, where, params, limit, cursor)

    def get(self, otype, oid, fields):
        if not isinstance(oid, str) or not _ID.match(oid):
            raise ValueError("invalid id")
        recs, _ = self._run(otype, fields, ["id = ?"], [oid], 1, None)
        if not recs:
            raise NotFound("record not found")
        return recs[0]

    def list(self, otype, fields, limit, cursor):
        if otype == "note":
            raise Unsupported("notes cannot be listed; read them via related()")
        return self._run(otype, fields, [], [], limit, cursor)

    def related(self, otype, oid, to_type, fields, limit, cursor):
        if not isinstance(oid, str) or not _ID.match(oid):
            raise ValueError("invalid id")
        if otype == "note":
            raise Unsupported("notes have no associations here")
        if to_type == "note":
            return self._run("note", fields, ["object_type = ?", "object_id = ?"], [otype, oid], limit, cursor)
        rule = _REL.get((otype, to_type))
        if rule is None:
            raise Unsupported("unsupported association")
        return self._run(to_type, fields, [rule[0]], [oid], limit, cursor)
