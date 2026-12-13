import imaplib
import socket
import ssl
import unittest

from tests.helpers import AGENT, ALICE, IMAP_HOST, PASSWORD, Base, FakeImapServer, make, mk
from tara_agentmail import (AuthRequired, ConfigError, DisallowedRequest, ImapReader, MessageTooLarge, NotFound, ProtocolError,
                            RateLimited, TlsRequired, TransportError, AgentMailConfig)
from tara_agentmail.imapclient import _Session


def msgs(n, start=1):
    return {u: mk(mid="<m%d@example.test>" % u, subject="S%d" % u) for u in range(start, start + n)}


class Poll(Base, unittest.TestCase):
    def test_read_only_commands_only(self):
        am, imap, _, _, _ = self.mkam(msgs(2))
        am.poll()
        cmds = imap.commands()
        self.assertEqual(set(cmds), {"login", "select", "response", "uid"})
        self.assertIn(("select", "INBOX", True), imap.log)
        fetches = [e for e in imap.log if e[:2] == ("uid", "FETCH")]
        self.assertTrue(fetches)
        self.assertEqual({e[3] for e in fetches}, {"(RFC822.SIZE)", "(BODY.PEEK[])"})
        self.assertEqual(imap.logouts, 1)

    def test_tls_context_and_endpoint_from_config_only(self):
        am, imap, _, _, _ = self.mkam(msgs(1))
        am.poll()
        c = imap.connects[0]
        self.assertEqual((c["host"], c["port"]), (IMAP_HOST, 993))
        self.assertEqual(c["ctx"].verify_mode, ssl.CERT_REQUIRED)
        self.assertTrue(c["ctx"].check_hostname)

    def test_first_run_backfill_window(self):
        am, imap, _, _, _ = self.mkam(msgs(10), initial_backfill=3)
        r = am.poll()
        self.assertEqual([m["subject"] for m in r["messages"]], ["S8", "S9", "S10"])

    def test_first_run_without_backfill_sets_baseline_only(self):
        am, imap, _, _, _ = self.mkam(msgs(5), initial_backfill=0)
        self.assertEqual(am.poll()["new_count"], 0)
        imap.messages[6] = mk(mid="<m6@example.test>", subject="S6")
        r = am.poll()
        self.assertEqual([m["subject"] for m in r["messages"]], ["S6"])

    def test_second_poll_fetches_nothing_new(self):
        am, imap, _, _, _ = self.mkam(msgs(3))
        am.poll()
        n = len(imap.log)
        r = am.poll()
        self.assertEqual((r["new_count"], r["duplicates"]), (0, 0))
        self.assertFalse([e for e in imap.log[n:] if e[:2] == ("uid", "FETCH")])     # the N:* quirk row is filtered, never fetched

    def test_new_message_is_picked_up(self):
        am, imap, _, _, _ = self.mkam(msgs(2))
        am.poll()
        imap.messages[3] = mk(mid="<m3@example.test>", subject="third")
        self.assertEqual([m["subject"] for m in am.poll()["messages"]], ["third"])

    def test_limit_and_more_flag(self):
        am, imap, _, _, _ = self.mkam(msgs(5), max_polled=2)
        r = am.poll()
        self.assertEqual((r["new_count"], r["more"]), (2, True))
        self.assertEqual([m["subject"] for m in am.poll()["messages"]], ["S3", "S4"])
        self.assertEqual([m["subject"] for m in am.poll()["messages"]], ["S5"])

    def test_uidvalidity_change_rescans_but_dedupes_by_message_id(self):
        am, imap, _, _, _ = self.mkam(msgs(3))
        am.poll()
        imap.uidvalidity = 99
        imap.messages = {u + 100: m for u, m in imap.messages.items()}
        r = am.poll()
        self.assertEqual((r["new_count"], r["duplicates"], r["uidvalidity"]), (0, 3, 99))

    def test_oversized_message_not_downloaded(self):
        big = mk(body="x" * 5000, mid="<big@example.test>")
        am, imap, _, _, _ = self.mkam({1: big, 2: mk(mid="<s@example.test>")}, max_message_bytes=2048)
        r = am.poll()
        self.assertEqual([s["reason"] for s in r["skipped"]], ["message_too_large"])
        self.assertEqual(r["new_count"], 1)
        self.assertFalse([e for e in imap.log if e[:3] == ("uid", "FETCH", "1") and e[3] == "(BODY.PEEK[])"])

    def test_unparseable_message_skipped_and_not_retried(self):
        am, imap, _, _, _ = self.mkam({1: mk(mid="<a@example.test>")}, max_message_bytes=1024 * 1024)
        imap.messages[2] = b"From: a@e.test\r\n" + b"".join(b"Content-Type: multipart/mixed; boundary=b%d\r\n\r\n--b%d\r\n" % (i, i) for i in range(30)) + b"\r\n"
        r = am.poll()
        self.assertEqual(r["new_count"], 1)
        self.assertEqual(r["skipped"][0]["reason"], "parse_error")
        self.assertEqual(am.poll()["skipped"], [])

    def test_duplicate_message_id_on_new_uid_is_deduped(self):
        am, imap, _, _, _ = self.mkam({1: mk(mid="<same@example.test>")})
        am.poll()
        imap.messages[2] = mk(mid="<same@example.test>", body="copy")
        r = am.poll()
        self.assertEqual((r["new_count"], r["duplicates"]), (0, 1))

    def test_min_poll_interval(self):
        am, imap, _, clock, _ = self.mkam(msgs(1), min_poll_interval=60)
        am.poll()
        clock.advance(10)
        with self.assertRaises(RateLimited) as cm:
            am.poll()
        self.assertEqual(cm.exception.retry_after, 50.0)
        clock.advance(51)
        am.poll()

    def test_poll_limit_validated(self):
        am, *_ = self.mkam(msgs(1))
        for bad in (0, -1, 1000, "5", True, 2.5):
            with self.subTest(bad=bad):
                with self.assertRaises(Exception):
                    am.poll(bad)


class Errors(Base, unittest.TestCase):
    def test_login_rejected_hides_secret(self):
        am, imap, _, _, sleeps = self.mkam(msgs(1), imap=FakeImapServer(msgs(1), login_ok=False))
        with self.assertRaises(AuthRequired) as cm:
            am.poll()
        self.assertNotIn(PASSWORD, str(cm.exception))
        self.assertNotIn(AGENT, str(cm.exception))
        self.assertEqual(sleeps, [])

    def test_ssl_error_is_tls_required_and_not_retried(self):
        srv = FakeImapServer(msgs(1), connect_error=ssl.SSLCertVerificationError("bad cert for imap.agent.example.test"))
        am, _, _, _, sleeps = self.mkam(imap=srv)
        with self.assertRaises(TlsRequired):
            am.poll()
        self.assertEqual((len(srv.connects), sleeps), (1, []))

    def test_transient_error_retried_with_backoff(self):
        srv = FakeImapServer(msgs(1), fail_connects=2)
        am, _, _, _, sleeps = self.mkam(imap=srv, base_delay=0.5)
        self.assertEqual(am.poll()["new_count"], 1)
        self.assertEqual(sleeps, [0.5, 1.0])

    def test_retries_exhausted(self):
        srv = FakeImapServer(msgs(1), fail_connects=10)
        am, _, _, _, sleeps = self.mkam(imap=srv, max_retries=2)
        with self.assertRaises(TransportError) as cm:
            am.poll()
        self.assertTrue(cm.exception.retryable)
        self.assertEqual(len(srv.connects), 3)

    def test_timeout_is_transient(self):
        srv = FakeImapServer(msgs(1), connect_error=socket.timeout("timed out"))
        am, _, _, _, _ = self.mkam(imap=srv, max_retries=1)
        with self.assertRaises(TransportError):
            am.poll()
        self.assertEqual(len(srv.connects), 2)

    def test_missing_provider_or_host(self):
        cfg = AgentMailConfig(enabled=True, imap_host=IMAP_HOST)
        with self.assertRaises(AuthRequired):
            ImapReader(cfg, factory=FakeImapServer().factory).fetch_one(1)
        cfg2 = AgentMailConfig(enabled=True, credential_provider=lambda: ("u", "p"))
        with self.assertRaises(ConfigError):
            ImapReader(cfg2, factory=FakeImapServer().factory).fetch_one(1)

    def test_imap_error_mapped_without_detail(self):
        class Boom(FakeImapServer):
            def factory(self, *a):
                c = super().factory(*a)
                c.uid = lambda *x: (_ for _ in ()).throw(imaplib.IMAP4.error("secret detail " + PASSWORD))
                return c
        am, _, _, _, _ = self.mkam(imap=Boom(msgs(1)))
        with self.assertRaises(ProtocolError) as cm:
            am.poll()
        self.assertNotIn(PASSWORD, str(cm.exception))

    def test_failed_select_closes_session(self):
        class NoSelect(FakeImapServer):
            def factory(self, *a):
                c = super().factory(*a)
                c.select = lambda *x, **k: ("NO", [b"nope"])
                return c
        srv = NoSelect(msgs(1))
        am, _, _, _, _ = self.mkam(imap=srv)
        with self.assertRaises(NotFound):
            am.poll()
        self.assertEqual(srv.logouts, 1)

    def test_no_uidvalidity_is_protocol_error(self):
        class NoUv(FakeImapServer):
            def factory(self, *a):
                c = super().factory(*a)
                c.response = lambda code: (code, [None])
                return c
        am, _, _, _, _ = self.mkam(imap=NoUv(msgs(1)))
        with self.assertRaises(ProtocolError):
            am.poll()


class Allowlist(unittest.TestCase):
    def sess(self):
        srv = FakeImapServer(msgs(1))
        return _Session(srv.factory("h", 993, 1, None), "INBOX"), srv

    def test_disallowed_uid_commands(self):
        s, _ = self.sess()
        for cmd in ("STORE", "COPY", "EXPUNGE", "MOVE", "store"):
            with self.subTest(cmd=cmd):
                with self.assertRaises(DisallowedRequest):
                    s._uid(cmd, "1", "+FLAGS", "(\\Deleted)")

    def test_disallowed_fetch_specs(self):
        s, _ = self.sess()
        for spec in ("(BODY[])", "(FLAGS)", "(RFC822)", "(BODY.PEEK[1])", "BODY.PEEK[]"):
            with self.subTest(spec=spec):
                with self.assertRaises(DisallowedRequest):
                    s._uid("FETCH", "1", spec)

    def test_disallowed_search(self):
        s, _ = self.sess()
        for spec in (("DELETED",), ("UID", "1:*", "DELETED"), ("ALL", "x")):
            with self.subTest(spec=spec):
                with self.assertRaises(DisallowedRequest):
                    s._uid("SEARCH", *spec)

    def test_fake_connection_rejects_forbidden_methods(self):
        _, srv = self.sess()
        c = srv.factory("h", 993, 1, None)
        for name in ("store", "expunge", "delete", "copy", "append", "create", "rename", "move"):
            with self.subTest(name=name):
                with self.assertRaises(AssertionError):
                    getattr(c, name)


class FetchOne(Base, unittest.TestCase):
    def test_roundtrip(self):
        am, imap, *_ = self.mkam(msgs(2))
        r = am.mail.mail_get_message(2, 7)
        self.assertEqual(r["message"]["subject"], "S2")
        self.assertTrue(r["untrusted"])

    def test_uidvalidity_mismatch(self):
        am, imap, *_ = self.mkam(msgs(2))
        with self.assertRaises(NotFound):
            am.mail.mail_get_message(2, 8)

    def test_missing_message(self):
        am, imap, *_ = self.mkam(msgs(1))
        with self.assertRaises(NotFound):
            am.mail.mail_get_message(5, 7)

    def test_too_large(self):
        am, imap, *_ = self.mkam({1: mk(body="x" * 5000)}, max_message_bytes=2048)
        with self.assertRaises(MessageTooLarge):
            am.mail.mail_get_message(1, 7)

    def test_get_does_not_mark_processed(self):
        am, imap, *_ = self.mkam(msgs(1))
        am.mail.mail_get_message(1, 7)
        self.assertEqual(am.core.store.count_processed(), 0)

    def test_get_is_read_only_on_server(self):
        am, imap, *_ = self.mkam(msgs(1))
        am.mail.mail_get_message(1, 7)
        self.assertIn(("select", "INBOX", True), imap.log)


if __name__ == "__main__":
    unittest.main()
