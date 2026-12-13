import logging
import os
import ssl
import stat
import unittest

from tests.helpers import AGENT, ALICE, BOB, IMAP_HOST, PASSWORD, SMTP_HOST, Base, creds
from tara_agentmail import (AgentMailConfig, AuthRequired, ConfigError, RedactingFilter, TlsRequired, env_credential_provider,
                            file_credential_provider, install_log_redaction, redact)
from tara_agentmail.errors import BadRequest


class Defaults(unittest.TestCase):
    def test_everything_off_by_default(self):
        c = AgentMailConfig()
        self.assertEqual((c.enabled, c.writes_enabled), (False, False))
        self.assertEqual(len(c.allowed_recipients), 0)
        self.assertEqual(len(c.trusted_senders), 0)
        self.assertIsNone(c.credential_provider)
        self.assertIsNone(c.approver)
        self.assertIsNone(c.download_dir)

    def test_switches_need_literal_true(self):
        for v in (1, "1", "true", "yes", [1]):
            with self.subTest(v=v):
                c = AgentMailConfig(enabled=v, writes_enabled=v)
                self.assertEqual((c.enabled, c.writes_enabled), (False, False))

    def test_allow_list_empty_means_nobody(self):
        self.assertFalse(AgentMailConfig().recipient_ok(ALICE))

    def test_allow_list_exact_and_domain(self):
        c = AgentMailConfig(allowed_recipients=[ALICE, "@corp.example.test"])
        self.assertTrue(c.recipient_ok("ALICE@example.test"))
        self.assertTrue(c.recipient_ok("x@corp.example.test"))
        self.assertFalse(c.recipient_ok(BOB))
        self.assertFalse(c.recipient_ok("x@sub.corp.example.test"))

    def test_bad_allow_list_entries_rejected(self):
        for bad in ("@", "@a b", "not-an-address", "a@b.test\nX"):
            with self.subTest(bad=bad):
                with self.assertRaises(BadRequest):
                    AgentMailConfig(allowed_recipients=[bad])

    def test_trusted_senders_label_only(self):
        c = AgentMailConfig(trusted_senders=[ALICE])
        self.assertTrue(c.sender_known(ALICE))
        self.assertFalse(c.sender_known(BOB))
        self.assertFalse(c.sender_known(None))

    def test_repr_hides_credentials(self):
        c = AgentMailConfig(credential_provider=creds(), address=AGENT)
        self.assertNotIn(PASSWORD, repr(c))
        self.assertNotIn(AGENT, repr(c))
        self.assertIn("[HIDDEN]", repr(c))


class Tls(unittest.TestCase):
    def test_plain_smtp_refused(self):
        for bad in ("plain", "none", "", None, "SSL"):
            with self.subTest(bad=bad):
                with self.assertRaises(TlsRequired):
                    AgentMailConfig(smtp_security=bad)

    def test_default_ports(self):
        self.assertEqual(AgentMailConfig(smtp_security="ssl").smtp_port, 465)
        self.assertEqual(AgentMailConfig(smtp_security="starttls").smtp_port, 587)
        self.assertEqual(AgentMailConfig().imap_port, 993)

    def test_default_context_verifies(self):
        ctx = AgentMailConfig().context()
        self.assertEqual(ctx.verify_mode, ssl.CERT_REQUIRED)
        self.assertTrue(ctx.check_hostname)

    def test_unverified_context_refused(self):
        ctx = ssl.create_default_context()
        ctx.check_hostname = False
        with self.assertRaises(TlsRequired):
            AgentMailConfig(tls_context=ctx)
        ctx2 = ssl.create_default_context()
        ctx2.check_hostname = False
        ctx2.verify_mode = ssl.CERT_NONE
        with self.assertRaises(TlsRequired):
            AgentMailConfig(tls_context=ctx2)
        with self.assertRaises(TlsRequired):
            AgentMailConfig(tls_context="nope")

    def test_bad_hosts_ports_rejected(self):
        for kw in ({"imap_host": "http://x.test"}, {"smtp_host": "x.test:25"}, {"imap_host": "a b"}):
            with self.subTest(kw=kw):
                with self.assertRaises(BadRequest):
                    AgentMailConfig(**kw)
        for p in (0, 70000, "x", None):
            with self.subTest(p=p):
                with self.assertRaises(ConfigError):
                    AgentMailConfig(imap_port=p)

    def test_bad_folder_names_rejected(self):
        for f in ("", "has space", "a" + chr(34) + "b", "a" + chr(13) + chr(10) + "b", "x" * 200, 5):
            with self.subTest(f=f):
                with self.assertRaises(ConfigError):
                    AgentMailConfig(folder=f)

    def test_limits_clamped(self):
        c = AgentMailConfig(max_message_bytes=10 ** 12, max_polled=10 ** 6, max_recipients=1000, max_retries=99)
        self.assertEqual((c.max_message_bytes, c.max_polled, c.max_recipients, c.max_retries), (25 * 1024 * 1024, 100, 20, 5))


class Credentials(Base, unittest.TestCase):
    def test_env_provider(self):
        env = {"TARA_AGENTMAIL_USER": AGENT, "TARA_AGENTMAIL_PASSWORD": PASSWORD}
        self.assertEqual(env_credential_provider(env)(), (AGENT, PASSWORD))

    def test_env_provider_missing(self):
        with self.assertRaises(AuthRequired):
            env_credential_provider({})()
        with self.assertRaises(AuthRequired):
            env_credential_provider({"TARA_AGENTMAIL_USER": AGENT, "TARA_AGENTMAIL_PASSWORD": "  "})()

    def test_env_provider_rereads_environment(self):
        env = {"TARA_AGENTMAIL_USER": AGENT, "TARA_AGENTMAIL_PASSWORD": "one-FAKE-1"}
        p = env_credential_provider(env)
        env["TARA_AGENTMAIL_PASSWORD"] = "two-FAKE-2"
        self.assertEqual(p()[1], "two-FAKE-2")

    def _file(self, text, mode):
        path = os.path.join(self.tmp(), "cred")
        with open(path, "w") as fh:
            fh.write(text)
        os.chmod(path, mode)
        return path

    def test_file_provider_ok_with_600(self):
        p = self._file("# c\nuser=%s\npassword=%s\n" % (AGENT, PASSWORD), 0o600)
        self.assertEqual(file_credential_provider(p)(), (AGENT, PASSWORD))

    def test_file_provider_refuses_open_permissions(self):
        for mode in (0o644, 0o640, 0o604, 0o660):
            with self.subTest(mode=oct(mode)):
                p = self._file("user=a\npassword=b\n", mode)
                with self.assertRaises(AuthRequired):
                    file_credential_provider(p)()

    def test_file_provider_missing_or_incomplete(self):
        with self.assertRaises(AuthRequired):
            file_credential_provider("/nonexistent/path/x")()
        with self.assertRaises(AuthRequired):
            file_credential_provider(self._file("user=a\n", 0o600))()
        with self.assertRaises(AuthRequired):
            file_credential_provider(self._file("", 0o600))()

    def test_file_error_never_contains_secret(self):
        p = self._file("user=a\npassword=%s\n" % PASSWORD, 0o644)
        try:
            file_credential_provider(p)()
        except AuthRequired as e:
            self.assertNotIn(PASSWORD, str(e))

    def test_from_env_builds_config(self):
        env = {"TARA_AGENTMAIL_ENABLED": "1", "TARA_AGENTMAIL_WRITES": "1", "TARA_AGENTMAIL_ADDRESS": AGENT,
               "TARA_AGENTMAIL_IMAP_HOST": IMAP_HOST, "TARA_AGENTMAIL_SMTP_HOST": SMTP_HOST,
               "TARA_AGENTMAIL_SMTP_SECURITY": "starttls", "TARA_AGENTMAIL_ALLOWED_RECIPIENTS": "%s, @example.test" % ALICE,
               "TARA_AGENTMAIL_TRUSTED_SENDERS": BOB, "TARA_AGENTMAIL_USER": AGENT, "TARA_AGENTMAIL_PASSWORD": PASSWORD}
        c = AgentMailConfig.from_env(env)
        self.assertEqual((c.enabled, c.writes_enabled, c.smtp_port, c.smtp_security), (True, True, 587, "starttls"))
        self.assertEqual(len(c.allowed_recipients), 2)
        self.assertEqual(c.credential_provider(), (AGENT, PASSWORD))

    def test_from_env_defaults_off_and_prefers_file(self):
        c = AgentMailConfig.from_env({})
        self.assertEqual((c.enabled, c.writes_enabled), (False, False))
        p = self._file("user=u1@example.test\npassword=FILE-FAKE-9\n", 0o600)
        c2 = AgentMailConfig.from_env({"TARA_AGENTMAIL_CREDENTIALS_FILE": p, "TARA_AGENTMAIL_USER": AGENT,
                                       "TARA_AGENTMAIL_PASSWORD": PASSWORD})
        self.assertEqual(c2.credential_provider(), ("u1@example.test", "FILE-FAKE-9"))


class Redaction(unittest.TestCase):
    def test_secret_value_removed(self):
        self.assertNotIn(PASSWORD, redact("failure with " + PASSWORD, secrets=[PASSWORD]))

    def test_password_assignments(self):
        for s in ("password=hunter2222", "PASSWORD: hunter2222", "pass=hunter2222", "token=abc12345", "secret=abc12345"):
            with self.subTest(s=s):
                self.assertNotIn("hunter2222" if "hunter" in s else "abc12345", redact(s))

    def test_imap_login_line(self):
        out = redact("A001 LOGIN agent@example.test " + PASSWORD)
        self.assertNotIn(PASSWORD, out)
        self.assertNotIn("agent@", out)

    def test_bearer_and_jwt_and_approval_tokens(self):
        out = redact("Authorization: Bearer abc.def.ghi eyJabcdef.ghijklm.nopqrs appr_ABC-123_x")
        for s in ("abc.def.ghi", "eyJabcdef", "appr_ABC"):
            self.assertNotIn(s, out)

    def test_emails_masked(self):
        self.assertEqual(redact("mail alice@example.test now"), "mail [EMAIL] now")
        self.assertIn("alice@", redact("alice@example.test", emails=False))

    def test_none_safe(self):
        self.assertEqual(redact(None), "")

    def test_logging_filter_redacts_records(self):
        lg = install_log_redaction("tara_agentmail.testlogger")
        install_log_redaction("tara_agentmail.testlogger")     # idempotent
        self.assertEqual(len([f for f in lg.filters if isinstance(f, RedactingFilter)]), 1)
        with self.assertLogs("tara_agentmail.testlogger", level="INFO") as cm:
            lg.info("sent to %s password=%s", ALICE, PASSWORD)
        self.assertNotIn(ALICE, cm.output[0])
        self.assertNotIn(PASSWORD, cm.output[0])


if __name__ == "__main__":
    unittest.main()
