"""Offline reference adapter; never imports network/OAuth or reads credentials."""
from dataclasses import dataclass
from datetime import date, datetime, timezone
import json
import re
import sqlite3
import os
import stat
from pathlib import Path
from contextlib import closing
from threading import Lock

SCOPE = "https://www.googleapis.com/auth/calendar.events.readonly"
ENDPOINT = "https://www.googleapis.com/calendar/v3/calendars/primary/events"
FIELDS = "timeZone,nextPageToken,items(id,status,summary,start(date,dateTime,timeZone),end(date,dateTime,timeZone))"
class Denied(Exception): pass
@dataclass(frozen=True)
class Review:
    owner: int
    chat: int
    grant: int
    revision: int
    pause_revision: int
    review_id: int
    start: str
    end: str
    issued: int
    expires: int
    approved: bool
@dataclass(frozen=True)
class Context:
    owner: int
    chat: int
    grant: int
    revision: int
    pause_revision: int
    active: bool
    paused: bool
    scopes: tuple
    now: int
@dataclass(frozen=True)
class Response:
    status: int
    body: bytes
    redirected: bool = False
class Adapter:
    def __init__(self, transport, approved_reviews, *, ledger_path=None, ledger_create=True):
        self.transport=transport
        self.approved_reviews={}
        for review in approved_reviews:
            key=(review.owner,review.grant,review.review_id)
            if key in self.approved_reviews:raise Denied("duplicate review identity")
            self.approved_reviews[key]=review
        self.used=set()
        self.lock=Lock()
        # Optional disposable SQLite fixture ledger. Not a trusted external
        # checkpoint or a production authority, and not rollback-resistant.
        self.ledger_path=ledger_path
        if ledger_path is not None:
            try:
                self.ledger_path=Path(ledger_path).absolute()
                if type(ledger_create) is not bool:
                    raise Denied("invalid fixture ledger mode")
                created=False
                if ledger_create:
                    try:
                        fd=os.open(self.ledger_path,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
                    except FileExistsError:
                        pass
                    else:
                        os.close(fd)
                        created=True
                self.ledger_identity=self._ledger_identity()
                with closing(self._connect()) as db:
                    if created:
                        db.execute("CREATE TABLE consumed (owner TEXT NOT NULL, grant_id TEXT NOT NULL, review_id TEXT NOT NULL, PRIMARY KEY(owner,grant_id,review_id))")
                        db.commit()
                    self._validate_schema(db)
            except (sqlite3.Error,OSError,ValueError,TypeError) as ex:
                raise Denied("fixture ledger unavailable") from ex
    @staticmethod
    def _validate_schema(db):
        schema=db.execute("PRAGMA table_info(consumed)").fetchall()
        expected=[("owner","TEXT",1,1),("grant_id","TEXT",1,2),("review_id","TEXT",1,3)]
        objects=db.execute("SELECT type,name,tbl_name,sql FROM sqlite_master ORDER BY type,name").fetchall()
        expected_objects=[
            ("index","sqlite_autoindex_consumed_1","consumed",None),
            ("table","consumed","consumed","CREATE TABLE consumed (owner TEXT NOT NULL, grant_id TEXT NOT NULL, review_id TEXT NOT NULL, PRIMARY KEY(owner,grant_id,review_id))")]
        if [(x[1],x[2],x[3],x[5]) for x in schema]!=expected or objects!=expected_objects:
            raise Denied("missing or incompatible fixture ledger schema")
    def _ledger_identity(self):
        s=self.ledger_path.lstat()
        if not stat.S_ISREG(s.st_mode) or s.st_uid!=os.getuid() or s.st_nlink!=1 or stat.S_IMODE(s.st_mode)!=0o600:
            raise Denied("unsafe fixture ledger metadata")
        return s.st_dev,s.st_ino
    def _connect(self):
        if self._ledger_identity()!=self.ledger_identity:
            raise Denied("fixture ledger identity changed")
        # mode=rw refuses implicit recreation. This is a fixture precheck,
        # not race-resistant path resolution or rollback protection.
        return sqlite3.connect(self.ledger_path.as_uri()+"?mode=rw",uri=True,timeout=2)
    def _consume(self,key):
        if self.ledger_path is None:
            if key in self.used:raise Denied("replayed review")
            self.used.add(key)
            return
        try:
            with closing(self._connect()) as db:
                db.execute("BEGIN IMMEDIATE")
                self._validate_schema(db)
                db.execute("INSERT INTO consumed VALUES (?,?,?)",tuple(str(v) for v in key))
                db.commit()
        except (sqlite3.Error,OSError,ValueError,TypeError) as ex:
            raise Denied("fixture ledger rejected review") from ex
    def read(self, review, current):
        # The fixture ledger is not a trusted authority or an atomic effect boundary.
        r=review
        def valid(c):
            try:
                a,b=date.fromisoformat(r.start),date.fromisoformat(r.end)
                return (all(type(v) is int for v in
                        (r.owner,r.chat,r.grant,r.revision,r.pause_revision,
                         r.review_id,r.issued,r.expires,c.owner,c.chat,c.grant,
                         c.revision,c.pause_revision,c.now))
                    and a.isoformat()==r.start and b.isoformat()==r.end
                    and a>=date(1970,1,1) and 0<(b-a).days<=14 and r.owner>=0 and r.chat>0
                    and r.grant>0 and r.revision>0 and r.review_id>0
                    and r.pause_revision>=0 and r.approved is True
                    and 0<=r.issued<=c.now<r.expires<=r.issued+300
                    and (c.owner,c.chat,c.grant,c.revision,c.pause_revision)==
                        (r.owner,r.chat,r.grant,r.revision,r.pause_revision)
                    and c.active is True and c.paused is False and c.scopes==(SCOPE,))
            except (ValueError,TypeError,AttributeError):
                return False
        def observe():
            try:
                c=current()
            except Exception as ex:
                raise Denied("fixture policy unavailable") from ex
            if type(c) is not Context:
                raise Denied("invalid fixture policy context")
            return c
        key=(r.owner,r.grant,r.review_id)
        with self.lock:
            admitted=observe()
            if self.approved_reviews.get(key)!=r or not valid(admitted):
                raise Denied("stale or unapproved review")
            self._consume(key)
        params={"timeMin":r.start+"T00:00:00Z","timeMax":r.end+"T00:00:00Z",
                "singleEvents":"true","showDeleted":"false","orderBy":"startTime",
                "maxResults":"20","timeZone":"UTC","fields":FIELDS}
        try:
            reply=self.transport.send("GET",ENDPOINT,params)
        except Exception as ex:
            raise Denied("transport failed; review consumed") from ex
        observed=observe()
        if (type(reply) is not Response or type(reply.status) is not int or reply.status!=200
                or reply.redirected is not False or not valid(observed)
                or observed.now<admitted.now):
            raise Denied("response rejected")
        return project(r,reply.body)

def project(r,raw):
    def unique(pairs):
        d={}
        for k,v in pairs:
            if k in d:raise Denied("duplicate JSON key")
            d[k]=v
        return d
    def safe(v,n):
        return isinstance(v,str) and not any(ord(x)<32 or 127<=ord(x)<=159 or 0xd800<=ord(x)<=0xdfff for x in v) and 0<len(v.encode("utf-8"))<=n
    def moment(v):
        if not isinstance(v,dict) or set(v)-{"date","dateTime","timeZone"}:
            raise Denied("event time schema")
        if "timeZone" in v and not safe(v["timeZone"],100):raise Denied("timezone")
        if ("date" in v)==("dateTime" in v):raise Denied("event time ambiguity")
        if "date" in v:
            d=date.fromisoformat(v["date"])
            if d.isoformat()!=v["date"]:raise Denied("noncanonical date")
            return datetime(d.year,d.month,d.day,tzinfo=timezone.utc)
        raw=v["dateTime"]
        if not isinstance(raw,str) or not re.fullmatch(r"[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}(?:[.][0-9]{1,6})?(?:Z|[+-][0-9]{2}:[0-9]{2})",raw):
            raise Denied("unsupported RFC3339 fixture timestamp")
        d=datetime.fromisoformat(raw.replace("Z","+00:00"))
        if d.tzinfo is None:raise Denied("missing offset")
        return d.astimezone(timezone.utc)
    if not isinstance(raw,bytes) or len(raw)>65536:raise Denied("response size")
    try:
        page=json.loads(raw.decode("utf-8",errors="strict"),object_pairs_hook=unique)
        if not isinstance(page,dict) or set(page)-{"items","timeZone","nextPageToken"}:
            raise Denied("page schema")
        for k,n in (("timeZone",100),("nextPageToken",2048)):
            if k in page and not safe(page[k],n):raise Denied("page metadata")
        items=page.get("items",[])
        if not isinstance(items,list) or len(items)>20:raise Denied("page limit")
        seen=set();lo=moment({"date":r.start});hi=moment({"date":r.end})
        for x in items:
            if not isinstance(x,dict) or set(x)-{"id","status","summary","start","end"}:
                raise Denied("event projection")
            if not safe(x.get("id"),256) or x["id"] in seen:raise Denied("event id")
            seen.add(x["id"])
            for k,n in (("summary",512),("status",32)):
                if k in x and not safe(x[k],n):raise Denied("event field")
            if "status" in x and x["status"] not in ("confirmed","tentative"):raise Denied("unsupported event status")
            a,b=moment(x["start"]),moment(x["end"])
            if ("date" in x["start"])!=("date" in x["end"]):raise Denied("mixed event time kinds")
            if not lo<=a<b<=hi:raise Denied("event outside reviewed window")
        return items
    except (ValueError,TypeError,KeyError,AttributeError,UnicodeError,OverflowError) as ex:
        raise Denied("invalid projection") from ex
