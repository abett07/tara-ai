"""Test helpers: fake IMAP server/connection, fake SMTP server/connection, message builders. No network, no real secrets
(everything is fake)."""
import imaplib
import os
import re
import smtplib
import sys
import tempfile
from email.message import EmailMessage

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_agentmail import AgentMailConfig, ApprovalGate, create_agentmail  # noqa: E402,F401

AGENT = "agent@agent.example.test"
ALICE = "alice@example.test"
BOB = "bob@example.test"
EVIL = "evil@evil.test"
PASSWORD = "FAKE-pass-0000-not-real"
IMAP_HOST = "imap.agent.example.test"
SMTP_HOST = "smtp.agent.example.test"


class Clock:
    def __init__(self, t=1_000_000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


def mk(frm=ALICE, to=AGENT, subject="Hello", body="plain body", mid="<m1@example.test>", headers=None, html=None,
       attachments=(), cc=None, date="Tue, 01 Dec 2026 10:00:00 -0600"):
    m = EmailMessage()
    m["From"], m["To"], m["Subject"], m["Date"] = frm, to, subject, date
    if mid:
        m["Message-ID"] = mid
    if cc:
        m["Cc"] = cc
    for k, v in (headers or {}).items():
        m[k] = v
    if html is not None and body is not None:
        m.set_content(body)
        m.add_alternative(html, subtype="html")
    elif html is not None:
        m.set_content(html, subtype="html")
    else:
        m.set_content(body)
    for name, ctype, data in attachments:
        mt, st = ctype.split("/")
        m.add_attachment(data, maintype=mt, subtype=st, filename=name)
    return m.as_bytes()


class FakeImapServer:
    """Holds {uid: raw}. conns[] and log[] record everything the code did. Unknown connection methods raise."""

    def __init__(self, messages=None, uidvalidity=7, login_ok=True, fail_connects=0, connect_error=None):
        self.messages = dict(messages or {})
        self.uidvalidity, self.login_ok, self.fail_connects, self.connect_error = uidvalidity, login_ok, fail_connects, connect_error
        self.log, self.connects, self.logouts = [], [], 0

    def factory(self, host, port, timeout, ctx):
        self.connects.append({"host": host, "port": port, "timeout": timeout, "ctx": ctx})
        if self.connect_error:
            raise self.connect_error
        if self.fail_connects > 0:
            self.fail_connects -= 1
            raise OSError("connection reset (test)")
        return FakeImapConn(self)

    def commands(self):
        return [e[0] for e in self.log]


class FakeImapConn:
    def __init__(self, srv):
        self.srv = srv

    def login(self, user, password):
        self.srv.log.append(("login", user))
        if not self.srv.login_ok:
            raise imaplib.IMAP4.error("LOGIN failed for %s password %s" % (user, password))
        return "OK", [b"ok"]

    def select(self, folder="INBOX", readonly=False):
        self.srv.log.append(("select", folder, readonly))
        return "OK", [str(len(self.srv.messages)).encode()]

    def response(self, code):
        self.srv.log.append(("response", code))
        return code, [str(self.srv.uidvalidity).encode()]

    def uid(self, cmd, *args):
        self.srv.log.append(("uid", cmd) + tuple(args))
        msgs = self.srv.messages
        if cmd == "SEARCH":
            if args == ("ALL",):
                return "OK", [" ".join(str(u) for u in sorted(msgs)).encode()]
            lo = int(args[1].split(":")[0])
            hit = sorted(u for u in msgs if u >= lo) or ([max(msgs)] if msgs else [])   # IMAP quirk: N:* returns the last one
            return "OK", [" ".join(str(u) for u in hit).encode()]
        if cmd == "FETCH":
            uid = int(args[0])
            if uid not in msgs:
                return "OK", [None]
            if args[1] == "(RFC822.SIZE)":
                return "OK", [("%d (UID %d RFC822.SIZE %d)" % (uid, uid, len(msgs[uid]))).encode()]
            if args[1] == "(BODY.PEEK[])":
                return "OK", [(("%d (UID %d BODY[] {%d}" % (uid, uid, len(msgs[uid]))).encode(), msgs[uid]), b")"]
        raise AssertionError("unexpected IMAP command %r %r" % (cmd, args))

    def logout(self):
        self.srv.logouts += 1
        return "BYE", [b"bye"]

    def __getattr__(self, name):
        raise AssertionError("forbidden IMAP method used: %s" % name)


class FakeSmtpServer:
    def __init__(self, no_starttls=False, login_error=None, send_error=None, refused=None, connect_error=None):
        self.no_starttls, self.login_error, self.send_error = no_starttls, login_error, send_error
        self.refused, self.connect_error = refused or {}, connect_error
        self.events, self.sent, self.connects, self.quits = [], [], [], 0

    def factory(self, security, host, port, timeout, ctx):
        self.connects.append({"security": security, "host": host, "port": port, "timeout": timeout, "ctx": ctx})
        if self.connect_error:
            raise self.connect_error
        return FakeSmtpConn(self, security)


class FakeSmtpConn:
    def __init__(self, srv, security):
        self.srv, self.tls = srv, security == "ssl"

    def ehlo(self):
        self.srv.events.append("ehlo")
        return 250, b"ok"

    def starttls(self, context=None):
        self.srv.events.append("starttls")
        if self.srv.no_starttls:
            raise smtplib.SMTPNotSupportedError("STARTTLS extension not supported by server.")
        self.tls = True
        return 220, b"go"

    def login(self, user, password):
        self.srv.events.append("login:tls=%s" % self.tls)
        if self.srv.login_error:
            raise self.srv.login_error
        return 235, b"ok"

    def send_message(self, msg, from_addr=None, to_addrs=None):
        self.srv.events.append("send")
        if self.srv.send_error:
            raise self.srv.send_error
        self.srv.sent.append({"msg": msg, "from": from_addr, "to": list(to_addrs)})
        return dict(self.srv.refused)

    def quit(self):
        self.srv.quits += 1
        return 221, b"bye"

    def __getattr__(self, name):
        raise AssertionError("unexpected SMTP method used: %s" % name)


def creds(user=AGENT, password=PASSWORD):
    return lambda: (user, password)


def make(messages=None, enabled=True, writes=False, allowed=(ALICE, BOB), approver=None, smtp=None, imap=None,
         clock=None, tmpdir=None, **kw):
    """-> (agentmail, imap_server, smtp_server, clock, sleeps). Sleeps are recorded, never performed."""
    clock = clock or Clock()
    imap = imap or FakeImapServer(messages)
    smtp = smtp or FakeSmtpServer()
    sleeps = []
    kw.setdefault("min_poll_interval", 0)
    kw.setdefault("initial_backfill", 25)
    cfg = AgentMailConfig(enabled=enabled, writes_enabled=writes, address=AGENT, imap_host=IMAP_HOST, smtp_host=SMTP_HOST,
                          credential_provider=creds(), approver=approver, allowed_recipients=allowed, **kw)
    am = create_agentmail(cfg, imap_factory=imap.factory, smtp_factory=smtp.factory, clock=clock, sleep=sleeps.append)
    return am, imap, smtp, clock, sleeps


class Base:
    """Mixin: tmp dirs and closing the store so -W error sees no ResourceWarning."""

    def tmp(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        return d.name

    def mkam(self, *a, **kw):
        r = make(*a, **kw)
        self.addCleanup(r[0].close)
        return r


def grant(gate, d):
    return gate.grant(d["draft_id"], d["payload_sha256"], d["action"])
