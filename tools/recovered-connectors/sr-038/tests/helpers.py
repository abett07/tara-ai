"""Test helpers. Everything here is FAKE: fake keys, fake transports, a toy cipher double. No network, no real services."""
import json
import os
import shutil
import tempfile
import unittest

from tara_cloud import (ApprovalGate, CloudConfig, CloudTools, Cipher, KeyMaterial, MemoryBackend, Sealer,
                        StateStore, SyncEngine)
from tara_cloud.errors import IntegrityError, TransportError

FAKE_KEY = KeyMaterial.generate_text()        # random per run; never a real key
FAKE_S3_SECRET = "FAKESECRETKEYFAKESECRETKEY0123456789ab"


class ReversingTestDouble(Cipher):
    """TEST DOUBLE ONLY - NOT ENCRYPTION AND NOT SHIPPED AS ONE. It merely reverses bytes and binds the aad so the
    Sealer's plumbing (HMAC envelope, aad binding, ids) can be tested without the optional 'cryptography' package."""
    name = "test-double-reverse"

    def encrypt(self, key, plaintext, aad):
        import hashlib
        return b"TD" + hashlib.sha256(aad).digest()[:8] + plaintext[::-1] + b"!"

    def decrypt(self, key, blob, aad):
        import hashlib
        if blob[:2] != b"TD" or blob[2:10] != hashlib.sha256(aad).digest()[:8] or blob[-1:] != b"!":
            raise IntegrityError("test double: bad aad")
        return blob[10:-1][::-1]


class Clock:
    def __init__(self, t=1_800_000_000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


def make_sealer(key=None, cipher=None):
    return Sealer(KeyMaterial.from_base64(key or FAKE_KEY), cipher or ReversingTestDouble())


class FakeTransport:
    """Scripted HTTP: entries are (status, headers, body bytes) or Exception or callable(call)->entry."""

    def __init__(self, script=()):
        self.script, self.calls = list(script), []

    def __call__(self, method, url, headers, body, timeout, max_bytes):
        self.calls.append({"method": method, "url": url, "headers": dict(headers), "body": body})
        if not self.script:
            raise AssertionError("unexpected request %s %s" % (method, url))
        item = self.script.pop(0)
        if callable(item):
            item = item(self.calls[-1])
        if isinstance(item, Exception):
            raise item
        return item


def resp(status=200, headers=None, body=b""):
    return (status, headers or {}, body)


class FlakyBackend(MemoryBackend):
    """MemoryBackend with failure injection and call log."""

    def __init__(self, clock):
        super().__init__(clock)
        self.log, self.fail, self.before_put = [], {}, None

    def put(self, key, data, if_match=None, if_none_match=False):
        self.log.append(("put", key))
        for prefix, exc in list(self.fail.items()):
            if key.endswith(prefix) or prefix in key:
                raise exc
        if self.before_put:
            self.before_put(key)
        return super().put(key, data, if_match, if_none_match)

    def delete(self, key):
        self.log.append(("delete", key))
        return super().delete(key)

    def puts(self, part):
        return [k for op, k in self.log if op == "put" and part in k]


class Env(unittest.TestCase):
    """Temp sync root + engine + tools over a FlakyBackend. Subclasses call self.setup_env(**cfg)."""

    def setup_env(self, **cfg):
        self.tmp = tempfile.mkdtemp(prefix="tara-cloud-test-")
        self.addCleanup(shutil.rmtree, self.tmp, True)
        self.root = os.path.join(self.tmp, "root")
        os.makedirs(os.path.join(self.root, "data"))
        self.clock = Clock()
        self.gate = ApprovalGate(clock=self.clock)
        base = dict(enabled=True, writes_enabled=True, sync_root=self.root, sync_paths=["data"], approver=self.gate,
                    chunk_size=64 << 10, retention_keep_last=2, retention_keep_days=0, gc_grace_seconds=100,
                    device_id="laptop")
        base.update(cfg)
        self.cfg = CloudConfig(**base)
        self.backend = FlakyBackend(self.clock)
        self.sealer = make_sealer()
        self.state = StateStore()
        self.engine = SyncEngine(self.cfg, self.backend, self.sealer, self.state, self.clock)
        self.tools = CloudTools(self.cfg, self.engine, clock=self.clock)
        return self

    def write(self, rel, data=b"x", mode=None):
        p = os.path.join(self.root, rel)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "wb") as f:
            f.write(data)
        if mode is not None:
            os.chmod(p, mode)
        return p

    def read(self, rel, base=None):
        with open(os.path.join(base or self.root, rel), "rb") as f:
            return f.read()

    def approve_apply(self, draft):
        d = self.tools.drafts.get(draft["draft_id"])
        tok = self.gate.grant(d.id, d.sha256, "apply_" + d.kind)
        return self.tools.apply_draft(d.id, tok)

    def push(self, strategy=None):
        d = self.tools.draft_push(strategy)
        return self.approve_apply(d)
