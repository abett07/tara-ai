"""Storage backends: in-memory (tests), local directory, self-hosted WebDAV and S3-compatible (MinIO) over an
injectable HTTP client, plus stubs for public clouds (disabled). A backend only ever sees sealed (encrypted +
authenticated) objects. Contract:
  put(key, data, if_match=None, if_none_match=False) -> token   (CAS preconditions raise PreconditionFailed)
  get(key, max_bytes) -> (data, token)      exists(key)     list(prefix, limit) -> (list of ObjectInfo, truncated)
  delete(key)  (idempotent)
"""
import hashlib
import os
import re
import tempfile
import threading
import time
from collections import namedtuple
from contextlib import contextmanager

from .errors import (BackendDisabled, BackendError, BackendNotAllowed, NotFound, PreconditionFailed,
                     ResponseTooLarge, Unsupported)

try:
    import fcntl
except ImportError:      # pragma: no cover - non-POSIX
    fcntl = None

ObjectInfo = namedtuple("ObjectInfo", "key size mtime")
_KEY_RE = re.compile(r"^[a-z0-9][a-z0-9_\-./]{0,299}$")


def check_key(key):
    if not isinstance(key, str) or not _KEY_RE.match(key) or ".." in key or "//" in key or key.endswith("/"):
        raise BackendError("invalid object key")
    return key


def token_of(data):
    return hashlib.sha256(data).hexdigest()[:32]


class Backend:
    name = "abstract"

    def put(self, key, data, if_match=None, if_none_match=False):
        raise NotImplementedError

    def get(self, key, max_bytes):
        raise NotImplementedError

    def exists(self, key):
        try:
            self._exists(key)
            return True
        except NotFound:
            return False

    def _exists(self, key):
        raise NotImplementedError

    def list(self, prefix, limit):
        raise NotImplementedError

    def delete(self, key):
        raise NotImplementedError


class MemoryBackend(Backend):
    name = "memory"

    def __init__(self, clock=time.time):
        self._o, self._clock, self._lock = {}, clock, threading.RLock()

    def put(self, key, data, if_match=None, if_none_match=False):
        check_key(key)
        with self._lock:
            cur = self._o.get(key)
            if if_none_match and cur is not None:
                raise PreconditionFailed("object exists")
            if if_match is not None and (cur is None or cur[1] != if_match):
                raise PreconditionFailed("token mismatch")
            tok = token_of(data)
            self._o[key] = (bytes(data), tok, self._clock())
            return tok

    def get(self, key, max_bytes):
        check_key(key)
        with self._lock:
            cur = self._o.get(key)
        if cur is None:
            raise NotFound("no such object")
        if len(cur[0]) > max_bytes:
            raise ResponseTooLarge("object too large")
        return cur[0], cur[1]

    def _exists(self, key):
        check_key(key)
        if key not in self._o:
            raise NotFound("no such object")

    def list(self, prefix, limit):
        with self._lock:
            items = sorted((k, len(v[0]), v[2]) for k, v in self._o.items() if k.startswith(prefix))
        return [ObjectInfo(*i) for i in items[:limit]], len(items) > limit

    def delete(self, key):
        check_key(key)
        with self._lock:
            self._o.pop(key, None)


class LocalDirBackend(Backend):
    """A directory (e.g. an external SSD or a Syncthing/NFS folder). Files are chmod 600, replaced atomically; CAS
    on the head object is serialised with an flock on <root>/.lock. Symlinks are never followed."""
    name = "local"

    def __init__(self, root):
        self.root = os.path.realpath(root)
        os.makedirs(self.root, mode=0o700, exist_ok=True)

    @contextmanager
    def _locked(self):
        fd = os.open(os.path.join(self.root, ".lock"), os.O_CREAT | os.O_RDWR, 0o600)
        try:
            if fcntl:
                fcntl.flock(fd, fcntl.LOCK_EX)
            yield
        finally:
            os.close(fd)

    def _path(self, key):
        check_key(key)
        parts, cur = key.split("/"), self.root
        for part in parts:
            cur = os.path.join(cur, part)
            if os.path.islink(cur):
                raise BackendError("symlink inside backend root refused")
        return cur

    def _read(self, path, max_bytes):
        try:
            fd = os.open(path, os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0))
        except FileNotFoundError:
            raise NotFound("no such object") from None
        except OSError:
            raise BackendError("cannot open object") from None
        with os.fdopen(fd, "rb") as f:
            if os.fstat(f.fileno()).st_size > max_bytes:
                raise ResponseTooLarge("object too large")
            return f.read()

    def put(self, key, data, if_match=None, if_none_match=False):
        path = self._path(key)
        with self._locked():
            exists = os.path.isfile(path)
            if if_none_match and exists:
                raise PreconditionFailed("object exists")
            if if_match is not None and (not exists or token_of(self._read(path, 1 << 40)) != if_match):
                raise PreconditionFailed("token mismatch")
            d = os.path.dirname(path)
            os.makedirs(d, mode=0o700, exist_ok=True)
            fd, tmp = tempfile.mkstemp(dir=d, prefix=".tmp-")
            try:
                with os.fdopen(fd, "wb") as f:
                    f.write(data)
                    f.flush()
                    os.fsync(f.fileno())
                os.chmod(tmp, 0o600)
                os.replace(tmp, path)
            except BaseException:
                if os.path.exists(tmp):
                    os.unlink(tmp)
                raise
        return token_of(data)

    def get(self, key, max_bytes):
        data = self._read(self._path(key), max_bytes)
        return data, token_of(data)

    def _exists(self, key):
        if not os.path.isfile(self._path(key)):
            raise NotFound("no such object")

    def list(self, prefix, limit):
        base = os.path.join(self.root, *prefix.rsplit("/", 1)[0].split("/")) if "/" in prefix else self.root
        out = []
        for dirpath, dirs, files in os.walk(base, followlinks=False):
            dirs[:] = sorted(d for d in dirs if not os.path.islink(os.path.join(dirpath, d)))
            for fn in sorted(files):
                if fn.startswith(".tmp-") or fn == ".lock":
                    continue
                full = os.path.join(dirpath, fn)
                key = os.path.relpath(full, self.root).replace(os.sep, "/")
                if key.startswith(prefix) and not os.path.islink(full):
                    st = os.stat(full)
                    out.append(ObjectInfo(key, st.st_size, st.st_mtime))
        out.sort()
        return out[:limit], len(out) > limit

    def delete(self, key):
        path = self._path(key)
        with self._locked():
            try:
                os.unlink(path)
            except FileNotFoundError:
                pass


PUBLIC_CLOUD_STUBS = ("gdrive", "dropbox", "onedrive", "aws-s3", "gcs", "azure-blob")


class StubBackend(Backend):
    """Placeholder for a public cloud. NOT implemented, off by default; using it always raises."""

    def __init__(self, name):
        self.name = name

    def _no(self, *a, **k):
        raise BackendDisabled("the %s adapter is a stub: not implemented and off by default" % self.name)

    put = get = _exists = list = delete = _no


def make_backend(kind, config=None, transport=None, sleep=time.sleep, **kw):
    """kind: memory | local(path=) | webdav(url=, credentials=) | s3(endpoint=, bucket=, region=, credentials=) | stub names.
    Network kinds need their host on config.allowed_hosts."""
    from .http import HttpClient
    from .s3 import S3Backend
    from .webdav import WebDavBackend
    if kind == "memory":
        return MemoryBackend()
    if kind == "local":
        return LocalDirBackend(kw["path"])
    if kind in PUBLIC_CLOUD_STUBS:
        return StubBackend(kind)
    if kind not in ("webdav", "s3") or config is None:
        raise Unsupported("unknown backend kind (or config missing)")
    client = HttpClient(config, transport=transport, sleep=sleep)
    if kind == "webdav":
        client.check_url(kw["url"])
        return WebDavBackend(kw["url"], client, kw.get("credentials"))
    client.check_url(kw["endpoint"])
    return S3Backend(kw["endpoint"], kw["bucket"], kw.get("region", "us-east-1"), client, kw["credentials"],
                     clock=kw.get("clock", time.time))
