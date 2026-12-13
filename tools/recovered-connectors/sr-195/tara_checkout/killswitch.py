"""Kill switch: engaged by a flag, or by the mere existence of a file (so a human can `touch` it from a shell).
Fail-safe: if the file cannot be examined for any reason other than "does not exist", the switch counts as ENGAGED.
Only code (never a tool) can release it, and release needs confirm=True."""
import os
import threading


class KillSwitch:
    def __init__(self, path=None):
        self.path = path
        self._flag = False
        self.reason = None
        self._lock = threading.Lock()

    @property
    def engaged(self):
        if self._flag:
            return True
        if not self.path:
            return False
        try:
            os.stat(self.path)
            return True
        except FileNotFoundError:
            return False
        except OSError:
            return True

    def engage(self, reason="manual"):
        with self._lock:
            self._flag, self.reason = True, str(reason)[:100]
            if self.path:
                try:
                    fd = os.open(self.path, os.O_WRONLY | os.O_CREAT, 0o600)
                    os.close(fd)
                except OSError:
                    pass          # the in-memory flag still holds
        return True

    def release(self, confirm=False):
        if confirm is not True:
            raise ValueError("release needs confirm=True")
        with self._lock:
            self._flag, self.reason = False, None
            if self.path:
                try:
                    os.remove(self.path)
                except FileNotFoundError:
                    pass
        return not self.engaged
