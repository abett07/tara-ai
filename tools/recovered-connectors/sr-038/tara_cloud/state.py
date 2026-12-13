"""Small local state: last synced snapshot per namespace and the highest head seq seen (rollback detection)."""
import json
import os
import tempfile
import threading


class StateStore:
    def __init__(self, path=None):
        self.path, self._lock = path, threading.RLock()
        self._d = {}
        if path and os.path.exists(path):
            try:
                with open(path, "r", encoding="utf-8") as f:
                    data = json.load(f)
                if isinstance(data, dict):
                    self._d = data
            except (OSError, ValueError):
                self._d = {}

    def get(self, namespace):
        with self._lock:
            e = self._d.get(namespace)
            e = e if isinstance(e, dict) else {}
            return {"last_synced": e.get("last_synced"), "last_seq": int(e.get("last_seq") or 0)}

    def update(self, namespace, last_synced=None, last_seq=None):
        with self._lock:
            e = dict(self._d.get(namespace) or {})
            if last_synced is not None:
                e["last_synced"] = last_synced
            if last_seq is not None:
                e["last_seq"] = max(int(e.get("last_seq") or 0), int(last_seq))
            self._d[namespace] = e
            self._save()

    def _save(self):
        if not self.path:
            return
        d = os.path.dirname(os.path.abspath(self.path))
        os.makedirs(d, mode=0o700, exist_ok=True)
        fd, tmp = tempfile.mkstemp(dir=d, prefix=".state-")
        try:
            with os.fdopen(fd, "w", encoding="utf-8") as f:
                json.dump(self._d, f, sort_keys=True)
                f.flush()
                os.fsync(f.fileno())
            os.chmod(tmp, 0o600)
            os.replace(tmp, self.path)
        except BaseException:
            if os.path.exists(tmp):
                os.unlink(tmp)
            raise
