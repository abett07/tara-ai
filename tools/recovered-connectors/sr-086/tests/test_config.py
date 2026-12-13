import os
import stat
import tempfile
import unittest

from tara_push import PushConfig
from tara_push.config import is_cloud_host, is_private_host, parse_hhmm
from tara_push.errors import SecretError
from tara_push.tokens import load_token
from tests.helpers import HOST, SERVER, TOPIC, cfg_kwargs


class ConfigTests(unittest.TestCase):
    def test_off_by_default(self):
        c = PushConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)

    def test_enabled_must_be_literal_true(self):
        for v in (1, "1", "true", None, [1]):
            self.assertFalse(PushConfig(enabled=v, writes_enabled=v).enabled)
            self.assertFalse(PushConfig(enabled=v, writes_enabled=v).writes_enabled)

    def test_valid_config(self):
        c = PushConfig(**cfg_kwargs())
        self.assertEqual(c.server_host, HOST)
        self.assertEqual(c.topic, TOPIC)

    def test_server_host_must_be_allowed(self):
        with self.assertRaises(ValueError):
            PushConfig(**cfg_kwargs(allowed_hosts=["other.ts.net"]))
        with self.assertRaises(ValueError):
            PushConfig(**cfg_kwargs(allowed_hosts=[]))

    def test_http_needs_flag_and_private_host(self):
        with self.assertRaises(ValueError):
            PushConfig(**cfg_kwargs(server_url="http://" + HOST))
        c = PushConfig(**cfg_kwargs(server_url="http://" + HOST, allow_insecure_http=True))
        self.assertEqual(c.server_host, HOST)
        with self.assertRaises(ValueError):
            PushConfig(**cfg_kwargs(server_url="http://example.org", allowed_hosts=["example.org"],
                                    allow_insecure_http=True, allow_cloud=True))

    def test_public_host_needs_allow_cloud(self):
        kw = cfg_kwargs(server_url="https://push.example.org", allowed_hosts=["push.example.org"])
        with self.assertRaises(ValueError):
            PushConfig(**kw)
        self.assertEqual(PushConfig(**dict(kw, allow_cloud=True)).server_host, "push.example.org")

    def test_ntfy_sh_is_cloud(self):
        kw = cfg_kwargs(server_url="https://ntfy.sh", allowed_hosts=["ntfy.sh"])
        with self.assertRaises(ValueError):
            PushConfig(**kw)
        self.assertTrue(is_cloud_host("ntfy.sh"))
        self.assertTrue(is_cloud_host("fcm.googleapis.com"))
        self.assertFalse(is_cloud_host("pi.ts.net"))

    def test_fcm_needs_allow_cloud(self):
        with self.assertRaises(ValueError):
            PushConfig(backend="fcm")
        self.assertEqual(PushConfig(backend="fcm", allow_cloud=True).backend, "fcm")

    def test_private_host_detection(self):
        for h in ("100.74.148.40", "192.168.1.5", "127.0.0.1", "raspberrypi", "x.tail1.ts.net", "nas.lan", "localhost"):
            self.assertTrue(is_private_host(h), h)
        for h in ("8.8.8.8", "example.org", "ntfy.sh"):
            self.assertFalse(is_private_host(h), h)

    def test_url_rejects_userinfo_query_fragment(self):
        for url in ("https://u:p@" + HOST, SERVER + "?x=1", SERVER + "#f", "ftp://" + HOST, "https://", SERVER + ":99999"):
            with self.assertRaises(ValueError, msg=url):
                PushConfig(**cfg_kwargs(server_url=url))

    def test_ntfy_server_url_no_path(self):
        with self.assertRaises(ValueError):
            PushConfig(**cfg_kwargs(server_url=SERVER + "/sub"))

    def test_topic_validation(self):
        for t in ("has space", "a/b", "", "x" * 65, 5):
            with self.assertRaises(ValueError, msg=repr(t)):
                PushConfig(**cfg_kwargs(topic=t))

    def test_quiet_hours_validation(self):
        self.assertEqual(PushConfig(quiet_hours=("22:00", "07:00")).quiet_minutes, (1320, 420))
        for q in (("22:00", "22:00"), ("25:00", "07:00"), ("7:00", "8:00"), ("aa", "bb")):
            with self.assertRaises(ValueError, msg=str(q)):
                PushConfig(quiet_hours=q)
        self.assertEqual(parse_hhmm("00:00"), 0)

    def test_offset_and_timezone_validation(self):
        with self.assertRaises(ValueError):
            PushConfig(utc_offset_minutes=2000)
        with self.assertRaises(ValueError):
            PushConfig(timezone="Not/AZone")

    def test_limits_are_clamped(self):
        c = PushConfig(max_retries=99, timeout=999, approval_ttl=99999, max_per_hour=0)
        self.assertEqual((c.max_retries, c.timeout, c.approval_ttl, c.max_per_hour), (5, 60, 600, 1))

    def test_ui_base_validation(self):
        self.assertEqual(PushConfig(approval_ui_base="https://pi.ts.net/approvals/").click_url("r1"),
                         "https://pi.ts.net/approvals/r1")
        self.assertIsNone(PushConfig().click_url("r1"))
        with self.assertRaises(ValueError):
            PushConfig(approval_ui_base="http://pi.ts.net/a")
        with self.assertRaises(ValueError):
            PushConfig(approval_ui_base="https://pi.ts.net/a?x=1")

    def test_category_labels(self):
        c = PushConfig(category_labels={"billing": "bill due"}, allowed_categories=["billing"])
        self.assertEqual(c.category_labels["billing"], "bill due")
        with self.assertRaises(ValueError):
            PushConfig(category_labels={"BAD": "x"})
        with self.assertRaises(ValueError):
            PushConfig(category_labels={"ok": "http://evil"})
        with self.assertRaises(ValueError):
            PushConfig(allowed_categories=["nolabel"])

    def test_invalid_backend_and_host(self):
        with self.assertRaises(ValueError):
            PushConfig(backend="smoke")
        with self.assertRaises(ValueError):
            PushConfig(allowed_hosts=["bad host"])

    def test_from_env(self):
        env = {"TARA_PUSH_ENABLED": "1", "TARA_PUSH_WRITES": "1", "TARA_PUSH_SERVER": SERVER, "TARA_PUSH_TOPIC": TOPIC,
               "TARA_PUSH_HOSTS": HOST + ", other.ts.net", "TARA_PUSH_LOG": ":memory:"}
        c = PushConfig.from_env(env)
        self.assertTrue(c.enabled and c.writes_enabled)
        self.assertEqual(c.server_host, HOST)
        self.assertFalse(PushConfig.from_env({}).enabled)

    def test_secrets_list(self):
        self.assertIn(TOPIC, PushConfig(**cfg_kwargs()).secrets())
        up = PushConfig(backend="unifiedpush", server_url=SERVER + "/UPabcdef123", allowed_hosts=[HOST])
        self.assertIn(SERVER + "/UPabcdef123", up.secrets())
        self.assertIn("UPabcdef123", up.secrets())


class TokenTests(unittest.TestCase):
    def setUp(self):
        self.cfg = PushConfig()

    def test_env_token(self):
        self.assertEqual(load_token(self.cfg, {"TARA_PUSH_TOKEN": " tk_fake_1 "}), "tk_fake_1")

    def test_no_token_optional_or_required(self):
        self.assertIsNone(load_token(self.cfg, {}))
        with self.assertRaises(SecretError):
            load_token(self.cfg, {}, required=True)

    def test_file_token_ok_and_perms(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "tok")
            with open(p, "w") as fh:
                fh.write("tk_fake_file\n")
            os.chmod(p, 0o600)
            cfg = PushConfig(token_file=p)
            self.assertEqual(load_token(cfg, {}), "tk_fake_file")
            os.chmod(p, 0o644)
            with self.assertRaises(SecretError):
                load_token(cfg, {})

    def test_file_symlink_and_missing_rejected(self):
        with tempfile.TemporaryDirectory() as d:
            real, link = os.path.join(d, "real"), os.path.join(d, "link")
            with open(real, "w") as fh:
                fh.write("tk_fake")
            os.chmod(real, 0o600)
            os.symlink(real, link)
            with self.assertRaises(SecretError):
                load_token(PushConfig(token_file=link), {})
            with self.assertRaises(SecretError):
                load_token(PushConfig(token_file=os.path.join(d, "nope")), {})

    def test_bad_token_format(self):
        with self.assertRaises(SecretError):
            load_token(self.cfg, {"TARA_PUSH_TOKEN": "has space inside"})

    def test_error_messages_do_not_contain_token(self):
        try:
            load_token(self.cfg, {"TARA_PUSH_TOKEN": "tk bad value"})
        except SecretError as e:
            self.assertNotIn("tk bad", str(e))


if __name__ == "__main__":
    unittest.main()
