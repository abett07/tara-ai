"""Private temp directory: mode 0700, files 0600, always removed afterwards (even on errors)."""
import os
import re
import shutil
import tempfile
from contextlib import contextmanager

_NAME = re.compile(r"^[A-Za-z0-9_.\-]{1,64}$")


class TempSession:
    def __init__(self, directory):
        self.dir = directory

    def path(self, name):
        if not _NAME.match(name) or name.startswith(".") or ".." in name:
            raise ValueError("bad temp file name")
        return os.path.join(self.dir, name)

    def write(self, name, data):
        p = self.path(name)
        fd = os.open(p, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
        with os.fdopen(fd, "wb") as f:
            f.write(data)
        return p

    def read(self, name, max_bytes):
        p = self.path(name)
        if not os.path.isfile(p):
            return None
        with open(p, "rb") as f:
            data = f.read(max_bytes + 1)
        return data


class PrivateTemp:
    """base: use a tmpfs such as /dev/shm to keep audio off disk entirely (and off a Pi's SD card)."""

    def __init__(self, base=None, mkdtemp=tempfile.mkdtemp, rmtree=shutil.rmtree):
        self.base, self._mk, self._rm = base, mkdtemp, rmtree
        self.leaked = []

    @contextmanager
    def session(self):
        d = self._mk(prefix="tara-voice-", dir=self.base)
        os.chmod(d, 0o700)
        try:
            yield TempSession(d)
        finally:
            try:
                self._rm(d)
            except OSError:
                self.leaked.append(d)
            if os.path.exists(d) and d not in self.leaked:
                self.leaked.append(d)
