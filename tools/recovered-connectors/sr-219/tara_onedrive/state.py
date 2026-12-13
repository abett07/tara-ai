"""Delta-token storage. The token is a bearer-ish cursor into the user's drive: kept local, never logged, file mode 0600.
record = {"token": committed deltaLink token | None, "pending": nextLink token of an unfinished enumeration | None,
          "staged": final deltaLink token not yet committed | None}"""
import json
import os
import stat
import tempfile
import threading

from .errors import OneDriveError


class DeltaStore:
    """Interface."""

    def load(self, key):
        raise NotImplementedError

    def save(self, key, record):
        raise NotImplementedError

    def clear(self, key):
        raise NotImplementedError


class MemoryDeltaStore(DeltaStore):
    def __init__(self):
        self._d, self._lock = {}, threading.RLock()

    def load(self, key):
        with self._lock:
            return dict(self._d.get(key) or {})

    def save(self, key, record):
        with self._lock:
            self._d[key] = dict(record)

    def clear(self, key):
        with self._lock:
            self._d.pop(key, None)


class FileDeltaStore(DeltaStore):
    """JSON file, created 0600, replaced atomically. A file readable by group/other is refused (like the token file)."""

    def __init__(self, path):
        self.path, self._lock = path, threading.RLock()

    def _read(self):
        try:
            st = os.stat(self.path)
        except FileNotFoundError:
            return {}
        if os.name == "posix" and st.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
            raise OneDriveError("delta state file permissions too open (use chmod 600)")
        try:
            with open(self.path, "r", encoding="utf-8") as fh:
                data = json.loads(fh.read(4 * 1024 * 1024) or "{}")
        except (OSError, ValueError):
            raise OneDriveError("delta state file unreadable") from None
        return data if isinstance(data, dict) else {}

    def _write(self, data):
        d = os.path.dirname(os.path.abspath(self.path))
        fd, tmp = tempfile.mkstemp(dir=d, prefix=".delta-", suffix=".tmp")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as fh:
                json.dump(data, fh)
            os.chmod(tmp, 0o600)
            os.replace(tmp, self.path)
        except BaseException:
            try:
                os.unlink(tmp)
            except OSError:
                pass
            raise

    def load(self, key):
        with self._lock:
            rec = self._read().get(key)
            return dict(rec) if isinstance(rec, dict) else {}

    def save(self, key, record):
        with self._lock:
            data = self._read()
            data[key] = dict(record)
            self._write(data)

    def clear(self, key):
        with self._lock:
            data = self._read()
            if data.pop(key, None) is not None:
                self._write(data)
