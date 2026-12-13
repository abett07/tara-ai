import unittest

from tara_cloud import CloudConfig
from tara_cloud.config import is_private_host, is_public_cloud_host, valid_host, valid_name
from tara_cloud.index import is_excluded


class TestConfig(unittest.TestCase):
    def test_off_by_default_and_literal_true(self):
        c = CloudConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual(c.sync_paths, ())
        self.assertFalse(c.allow_public_cloud)
        for v in (1, "yes", "true", [1]):
            self.assertFalse(CloudConfig(enabled=v, writes_enabled=v).enabled)
            self.assertFalse(CloudConfig(enabled=v, writes_enabled=v).writes_enabled)
        self.assertTrue(CloudConfig(enabled=True, writes_enabled=True).writes_enabled)

    def test_name_validation(self):
        for bad in ("", "A", "-x", "x" * 33, "a b", "a/b", "../x", None, 5):
            with self.assertRaises(ValueError):
                CloudConfig(namespace=bad)
            with self.assertRaises(ValueError):
                CloudConfig(device_id=bad)
        self.assertTrue(valid_name("pi-4_main"))

    def test_path_validation(self):
        for bad in ("/etc", "../x", "a/../../b", "", "a\x00b"):
            with self.assertRaises(ValueError):
                CloudConfig(sync_paths=[bad])
        for bad in ("relative", "/"):
            with self.assertRaises(ValueError):
                CloudConfig(restore_targets=[bad])
        with self.assertRaises(ValueError):
            CloudConfig(sync_root="relative/dir")
        self.assertEqual(CloudConfig(sync_paths=["a//b/", "./c"]).sync_paths, ("a/b", "c"))

    def test_hosts(self):
        for bad in ("http://x.com", "x.com/path", "user@x.com", "x.com:80", "", "-x.com", None):
            with self.assertRaises(ValueError):
                CloudConfig(allowed_hosts=[bad])
        c = CloudConfig(allowed_hosts=["Pi.TS.net.", "100.74.148.40"])
        self.assertTrue(c.host_allowed("pi.ts.net"))
        self.assertTrue(c.host_allowed("100.74.148.40"))
        self.assertFalse(c.host_allowed("evil-pi.ts.net"))
        self.assertTrue(valid_host("minio.local"))

    def test_private_and_public_hosts(self):
        for h in ("localhost", "127.0.0.1", "192.168.1.5", "100.74.148.40", "pi.tail1234.ts.net", "nas.lan", "::1"):
            self.assertTrue(is_private_host(h), h)
        for h in ("8.8.8.8", "example.com", "100.128.0.1", "100.63.0.1"):
            self.assertFalse(is_private_host(h), h)
        for h in ("s3.amazonaws.com", "www.googleapis.com", "content.dropboxapi.com", "x.blob.core.windows.net"):
            self.assertTrue(is_public_cloud_host(h), h)
        self.assertFalse(is_public_cloud_host("minio.example.org"))
        self.assertFalse(is_public_cloud_host("notamazonaws.com"))

    def test_bounds_are_clamped(self):
        c = CloudConfig(chunk_size=1, max_files=0, timeout=9999, max_retries=99, retention_keep_last=0,
                        max_preview_items=1, draft_ttl_seconds=1)
        self.assertEqual(c.chunk_size, 64 << 10)
        self.assertEqual((c.max_files, c.timeout, c.max_retries, c.retention_keep_last), (1, 120, 5, 1))
        self.assertEqual((c.max_preview_items, c.draft_ttl_seconds), (10, 60))
        self.assertEqual(CloudConfig(chunk_size=1 << 40).chunk_size, 8 << 20)

    def test_from_env(self):
        env = {"TARA_CLOUD_ENABLED": "1", "TARA_CLOUD_NAMESPACE": "pi", "TARA_CLOUD_ROOT": "/home/u/tara",
               "TARA_CLOUD_PATHS": "notes, memory", "TARA_CLOUD_HOSTS": "pi.ts.net"}
        c = CloudConfig.from_env(env)
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertEqual((c.namespace, c.sync_root, c.sync_paths), ("pi", "/home/u/tara", ("notes", "memory")))
        self.assertTrue(c.host_allowed("pi.ts.net"))
        self.assertFalse(CloudConfig.from_env({}).enabled)
        self.assertEqual(CloudConfig.from_env({"TARA_CLOUD_WRITES": "1"}).writes_enabled, True)

    def test_repr_has_no_paths_or_secrets(self):
        r = repr(CloudConfig(sync_root="/home/u/secret-dir", enabled=True))
        self.assertNotIn("secret-dir", r)

    def test_default_excludes(self):
        pats = CloudConfig().exclude_patterns
        for p in ("a/.env", "x/id_rsa", "id_ed25519.pub", "k.pem", "work/.git/config", "a/my_secret_notes.txt",
                  "a/Credentials.json".lower(), ".ssh/config", "x/__pycache__/a.pyc", "n.kdbx"):
            self.assertTrue(is_excluded(p, pats), p)
        for p in ("notes/todo.md", "memory/facts.json", "envelope.txt"):
            self.assertFalse(is_excluded(p, pats), p)
