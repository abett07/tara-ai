"""Audio sources. The only real-device source shells out to arecord (ALSA) and is opened only while the mic is on.
Tests use SamplesSource (synthetic audio) - no device, no files."""
import re
import subprocess

from .errors import EngineError
from .engines import check_argv
from .wav import to_array

_DEV = re.compile(r"^[A-Za-z0-9_:,.\-]{1,64}$")


class SamplesSource:
    """In-memory source: read(n) returns up to n int16 samples (array) or b'' at the end."""

    def __init__(self, samples):
        self._s, self._i, self.closed = samples, 0, False

    def read(self, n):
        chunk = self._s[self._i:self._i + n]
        self._i += n
        return chunk if len(chunk) else b""

    def close(self):
        self.closed = True

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        self.close()
        return False


def arecord_argv(rate=16000, device=None, binary="/usr/bin/arecord"):
    argv = [binary, "-q", "-f", "S16_LE", "-r", str(int(rate)), "-c", "1", "-t", "raw"]
    if device:
        if not _DEV.match(device) or device.startswith("-"):
            raise EngineError("bad audio device name", "bad_command")
        argv[1:1] = ["-D", device]
    return check_argv(argv)


class ProcessSource:
    """Live capture from arecord. popen is injectable (tests pass a fake). Always terminated on close."""

    def __init__(self, rate=16000, device=None, binary="/usr/bin/arecord", popen=subprocess.Popen):
        self.argv, self._popen, self._p = arecord_argv(rate, device, binary), popen, None

    def __enter__(self):
        try:
            self._p = self._popen(self.argv, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, stdin=subprocess.DEVNULL)
        except OSError:
            raise EngineError("audio capture could not be started", "engine_missing")
        return self

    def read(self, n):
        data = self._p.stdout.read(2 * n)
        return to_array(data) if data else b""

    def close(self):
        p, self._p = self._p, None
        if p is not None:
            try:
                p.terminate()
                p.wait(timeout=2)
            except Exception:
                try:
                    p.kill()
                except Exception:
                    pass

    def __exit__(self, *exc):
        self.close()
        return False
