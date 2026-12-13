"""Shared test helpers: fake transport, fake token, factory. No network, no real secrets (everything is fake)."""
import json
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_outlook import ApprovalGate, OutlookConfig, TransportError, create_outlook  # noqa: E402,F401

TOKEN = "eyJFAKEHEADER123.FAKEPAYLOAD456.FAKESIGNATURE789"     # JWT-shaped, fake
TOKEN2 = "eyJFAKEREFRESHED1.FAKEPAYLOAD222.FAKESIGNATURE333"
B = "https://graph.microsoft.com/v1.0"
MID = "AAMkAGFAKEmessageId0001="
MID2 = "AAMkAGFAKEmessageId0002="
CONV = "AAQkAGFAKEconversationId01="
EID = "AAMkAGFAKEeventId0001="
ATT = "AAMkAGFAKEattachId0001="
ME = "me@example.test"
ALICE = "alice@example.test"
BOB = "bob@example.test"
READ_SCOPES = ["Mail.Read", "Calendars.Read", "Mail.ReadBasic"]
WRITE_SCOPES = ["Mail.ReadWrite", "Calendars.ReadWrite"]
SEND_SCOPES = ["Mail.Send"]
ALL_SCOPES = READ_SCOPES + WRITE_SCOPES + SEND_SCOPES


def jr(obj, status=200, headers=None):
    return (status, headers or {}, json.dumps(obj).encode())


def empty(status=202, headers=None):
    return (status, headers or {}, b"")


def gerr(status, message="boom", code=None, rid=None, headers=None):
    e = {"code": code or "Error", "message": message}
    if rid:
        e["innerError"] = {"request-id": rid, "date": "2026-12-13T00:00:00"}
    return jr({"error": e}, status, headers)


def msg(i="1", html=None, text="hello", frm=ALICE, **kw):
    m = {"id": "msg" + i, "conversationId": CONV, "subject": "Subject " + i, "receivedDateTime": "2026-12-01T10:0%sZ" % i[-1],
         "from": {"emailAddress": {"name": "Alice", "address": frm}},
         "toRecipients": [{"emailAddress": {"name": "Me", "address": ME}}], "ccRecipients": [], "replyTo": [],
         "hasAttachments": False, "isRead": False, "isDraft": False, "importance": "normal", "bodyPreview": text[:100],
         "parentFolderId": "folder1", "categories": [], "sentDateTime": "2026-12-01T09:59:00Z",
         "body": {"contentType": "html" if html is not None else "text", "content": html if html is not None else text}}
    m.update(kw)
    return m


def event(i="1", organizer=True, attendees=(), **kw):
    e = {"id": "evt" + i, "subject": "Standup " + i, "start": {"dateTime": "2026-12-14T09:00:00.0000000", "timeZone": "Central Standard Time"},
         "end": {"dateTime": "2026-12-14T09:30:00.0000000", "timeZone": "Central Standard Time"},
         "location": {"displayName": "Room 1"}, "organizer": {"emailAddress": {"name": "Org", "address": ALICE}},
         "attendees": [{"emailAddress": {"name": a, "address": a}, "type": "required", "status": {"response": "none"}} for a in attendees],
         "isAllDay": False, "isCancelled": False, "isOrganizer": organizer, "responseStatus": {"response": "organizer"},
         "showAs": "busy", "type": "singleInstance", "bodyPreview": "agenda", "isOnlineMeeting": False,
         "body": {"contentType": "text", "content": "agenda"}}
    e.update(kw)
    return e


class Clock:
    def __init__(self, t=1_000_000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeTransport:
    """Pops queued responses (tuples or Exceptions). calls[] records method, url, headers, parsed body, max_bytes."""

    def __init__(self, responses=()):
        self.responses, self.calls = list(responses), []

    def __call__(self, method, url, headers, timeout, max_bytes, body=None):
        self.calls.append({"method": method, "url": url, "headers": dict(headers),
                           "body": json.loads(body.decode()) if body else None, "max_bytes": max_bytes})
        if not self.responses:
            raise AssertionError("unexpected extra request: %s %s" % (method, url))
        r = self.responses.pop(0)
        if isinstance(r, Exception):
            raise r
        return r

    @property
    def last(self):
        return self.calls[-1]


def make(responses=(), enabled=True, writes=False, sending=False, scopes=None, clock=None, token=TOKEN, approver=None,
         **kw):
    """-> (outlook, transport, sleeps). Sleeps are recorded, never performed."""
    clock = clock or Clock()
    tr = FakeTransport(responses)
    sleeps = []
    prov = token if callable(token) else (lambda refresh=False: token)
    cfg = OutlookConfig(enabled=enabled, writes_enabled=writes, sending_enabled=sending, token_provider=prov,
                        granted_scopes=ALL_SCOPES if scopes is None else scopes, approver=approver, **kw)
    o = create_outlook(cfg, transport=tr, sleep=sleeps.append, rand=lambda: 0.0, clock=clock)
    return o, tr, sleeps
