import smtplib
import socket
import ssl
import unittest
from email import message_from_bytes, policy

from tests.helpers import AGENT, ALICE, BOB, EVIL, PASSWORD, SMTP_HOST, Base, FakeSmtpServer, make
from tara_agentmail import (AgentMailConfig, AuthRequired, ConfigError, SendRefused, SmtpSender, TlsRequired, TransportError,
                            UnknownOutcome)
from tara_agentmail.errors import BadRequest
from tara_agentmail.outgoing import build_message, validate_outgoing

CFG = AgentMailConfig(address=AGENT, smtp_host=SMTP_HOST, credential_provider=lambda: (AGENT, PASSWORD), allowed_recipients=[ALICE])


def payload(**kw):
    p = dict(to=[ALICE], subject="Hi", body="Body text", cc=())
    p.update(kw)
    return validate_outgoing(CFG, **p)


class Transport(unittest.TestCase):
    def sender(self, security="ssl", **srvkw):
        cfg = AgentMailConfig(address=AGENT, smtp_host=SMTP_HOST, smtp_security=security,
                              credential_provider=lambda: (AGENT, PASSWORD))
        srv = FakeSmtpServer(**srvkw)
        return SmtpSender(cfg, factory=srv.factory), srv

    def send(self, s):
        return s.send(build_message(payload(), 1.0), AGENT, [ALICE])

    def test_ssl_mode_logs_in_then_sends(self):
        s, srv = self.sender("ssl")
        r = self.send(s)
        self.assertEqual(r, {"accepted": 1, "refused": 0})
        self.assertEqual(srv.events, ["login:tls=True", "send"])
        self.assertEqual((srv.connects[0]["security"], srv.connects[0]["port"]), ("ssl", 465))
        self.assertEqual(srv.quits, 1)

    def test_starttls_order_login_only_after_tls(self):
        s, srv = self.sender("starttls")
        self.send(s)
        self.assertEqual(srv.events, ["ehlo", "starttls", "ehlo", "login:tls=True", "send"])
        self.assertEqual(srv.connects[0]["port"], 587)

    def test_starttls_unsupported_is_refused_without_login(self):
        s, srv = self.sender("starttls", no_starttls=True)
        with self.assertRaises(TlsRequired):
            self.send(s)
        self.assertNotIn("send", srv.events)
        self.assertFalse([e for e in srv.events if e.startswith("login")])
        self.assertEqual(srv.quits, 1)

    def test_verifying_context_passed(self):
        s, srv = self.sender("starttls")
        self.send(s)
        ctx = srv.connects[0]["ctx"]
        self.assertEqual((ctx.verify_mode, ctx.check_hostname), (ssl.CERT_REQUIRED, True))

    def test_login_rejected(self):
        s, srv = self.sender(login_error=smtplib.SMTPAuthenticationError(535, b"bad password " + PASSWORD.encode()))
        with self.assertRaises(AuthRequired) as cm:
            self.send(s)
        self.assertNotIn(PASSWORD, str(cm.exception))
        self.assertNotIn("send", srv.events)

    def test_recipient_refused_is_certain_failure(self):
        s, srv = self.sender(send_error=smtplib.SMTPRecipientsRefused({ALICE: (550, b"no")}))
        with self.assertRaises(SendRefused) as cm:
            self.send(s)
        self.assertFalse(cm.exception.uncertain)

    def test_4xx_is_retryable_flag_but_not_retried(self):
        s, srv = self.sender(send_error=smtplib.SMTPSenderRefused(451, b"try later", AGENT))
        with self.assertRaises(SendRefused) as cm:
            self.send(s)
        self.assertTrue(cm.exception.retryable)
        self.assertEqual(len(srv.connects), 1)

    def test_5xx_not_retryable(self):
        s, srv = self.sender(send_error=smtplib.SMTPDataError(554, b"rejected"))
        with self.assertRaises(SendRefused) as cm:
            self.send(s)
        self.assertFalse(cm.exception.retryable)

    def test_disconnect_during_send_is_unknown(self):
        s, srv = self.sender(send_error=smtplib.SMTPServerDisconnected("gone"))
        with self.assertRaises(UnknownOutcome) as cm:
            self.send(s)
        self.assertTrue(cm.exception.uncertain)

    def test_timeout_during_send_is_unknown(self):
        s, srv = self.sender(send_error=socket.timeout("t"))
        with self.assertRaises(UnknownOutcome):
            self.send(s)

    def test_connect_failure_is_certain_not_sent(self):
        s, srv = self.sender(connect_error=OSError("refused"))
        with self.assertRaises(TransportError) as cm:
            self.send(s)
        self.assertFalse(cm.exception.uncertain)

    def test_ssl_failure_is_tls_required(self):
        s, srv = self.sender(connect_error=ssl.SSLError("handshake"))
        with self.assertRaises(TlsRequired):
            self.send(s)

    def test_partial_refusal_reported(self):
        s, srv = self.sender(refused={BOB: (550, b"no")})
        r = s.send(build_message(payload(), 1.0), AGENT, [ALICE, BOB])
        self.assertEqual(r, {"accepted": 1, "refused": 1})

    def test_missing_host_or_credentials(self):
        with self.assertRaises(ConfigError):
            SmtpSender(AgentMailConfig(credential_provider=lambda: ("u", "p"))).send(None, AGENT, [ALICE])
        with self.assertRaises(AuthRequired):
            SmtpSender(AgentMailConfig(smtp_host=SMTP_HOST)).send(None, AGENT, [ALICE])


class Build(unittest.TestCase):
    def parse(self, p, ts=1_000_000.0):
        return message_from_bytes(build_message(p, ts).as_bytes(), policy=policy.default)

    def test_exact_headers_and_body(self):
        m = self.parse(payload(cc=[BOB], subject="Plan", body="Line1\nLine2"))
        self.assertEqual((m["From"], m["To"], m["Cc"], m["Subject"]), (AGENT, ALICE, BOB, "Plan"))
        self.assertEqual(m.get_content().replace("\r\n", "\n").strip(), "Line1\nLine2")
        self.assertIsNone(m["Bcc"])
        self.assertFalse(m.is_multipart())

    def test_only_expected_headers(self):
        names = {k.lower() for k in self.parse(payload()).keys()}
        self.assertEqual(names - {"content-type", "content-transfer-encoding", "mime-version"},
                         {"from", "to", "subject", "date", "message-id"})

    def test_message_id_uses_agent_domain_and_is_unique(self):
        a, b = self.parse(payload()), self.parse(payload())
        self.assertTrue(a["Message-ID"].endswith("@agent.example.test>"))
        self.assertNotEqual(a["Message-ID"], b["Message-ID"])

    def test_date_from_clock(self):
        self.assertIn("12 Jan 1970", self.parse(payload(), 1_000_000.0)["Date"])

    def test_reply_headers(self):
        m = self.parse(payload(in_reply_to="<x@example.test>", references=["<w@example.test>"]))
        self.assertEqual((m["In-Reply-To"], m["References"]), ("<x@example.test>", "<w@example.test> <x@example.test>"))

    def test_references_capped(self):
        refs = ["<%s@example.test>" % ("r" * 60 + str(i)) for i in range(20)]
        m = self.parse(payload(in_reply_to="<x@example.test>", references=refs))
        self.assertLessEqual(len(m["References"]), 900)
        self.assertTrue(m["References"].endswith("<x@example.test>"))

    def test_unicode_subject_and_body_encoded(self):
        raw = build_message(payload(subject="Caf\u00e9", body="na\u00efve"), 1.0).as_bytes()
        self.assertTrue(raw.isascii())
        m = message_from_bytes(raw, policy=policy.default)
        self.assertEqual((m["Subject"], m.get_content().strip()), ("Caf\u00e9", "na\u00efve"))


class Validation(unittest.TestCase):
    def bad(self, **kw):
        with self.assertRaises(BadRequest):
            payload(**kw)

    def test_subject_newline_refused(self):
        self.bad(subject="Hi\r\nBcc: " + EVIL)
        self.bad(subject="Hi\nX: y")

    def test_subject_empty_or_long(self):
        self.bad(subject="  ")
        self.bad(subject="x" * 300)

    def test_body_empty_long_or_hidden_chars(self):
        self.bad(body="")
        self.bad(body="x" * 100000)
        self.bad(body="hello\u202eworld")
        self.bad(body="hel\u200blo")
        self.bad(body="a\x00b")

    def test_recipient_injection_refused(self):
        self.bad(to=[ALICE + "\r\nBcc: " + EVIL])
        self.bad(to=["Alice <%s>" % ALICE])

    def test_no_recipients(self):
        self.bad(to=[])

    def test_cap_on_recipients(self):
        self.bad(to=["a%d@example.test" % i for i in range(6)])
        self.bad(to=["a@example.test"], cc=["b%d@example.test" % i for i in range(5)])

    def test_self_recipient_refused(self):
        self.bad(to=[AGENT])
        self.bad(to=[ALICE], cc=[AGENT.upper()])

    def test_cc_deduped_against_to(self):
        self.assertEqual(payload(cc=[ALICE, BOB])["cc"], [BOB])

    def test_reply_ids_validated(self):
        self.bad(in_reply_to="x@y")
        self.bad(in_reply_to="<x@example.test>", references=["bad"])
        self.bad(in_reply_to="<x@example.test>\r\nX: y")

    def test_crlf_in_body_normalized(self):
        self.assertEqual(payload(body="a\r\nb\rc")["body"], "a\nb\nc")


if __name__ == "__main__":
    unittest.main()
