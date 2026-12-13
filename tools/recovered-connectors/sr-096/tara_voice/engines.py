"""Local engine adapters. The core never imports an engine: it invokes a binary through an injectable runner
(no shell, argv list, text on stdin, scrubbed environment) or calls an injected Python callable.

Every engine must declare offline = True; the pipeline refuses anything else. A model URL in argv is refused.
"""
import os
import re
import subprocess

from .errors import EngineError
from .text import sanitize_transcript

_URL = re.compile(r"^[A-Za-z][A-Za-z0-9+.\-]*://")
_LANG = re.compile(r"^(auto|[a-z]{2,3}(-[A-Za-z]{2,4})?)$")
_SAFE_ENV = {"PATH": "/usr/local/bin:/usr/bin:/bin", "LANG": "C.UTF-8", "LC_ALL": "C.UTF-8",
             "HF_HUB_OFFLINE": "1", "TRANSFORMERS_OFFLINE": "1", "HF_DATASETS_OFFLINE": "1"}


class RunResult:
    def __init__(self, returncode, stdout=b"", stderr=b""):
        self.returncode, self.stdout, self.stderr = returncode, stdout, stderr


def check_argv(argv):
    """Validate an engine command line. Raises EngineError."""
    if not isinstance(argv, (list, tuple)) or not argv:
        raise EngineError("empty command", "bad_command")
    for a in argv:
        if not isinstance(a, str) or "\x00" in a:
            raise EngineError("command arguments must be strings without NUL", "bad_command")
        if _URL.match(a):
            raise EngineError("URLs are not allowed in engine arguments (offline only)", "network_refused")
    if not os.path.isabs(argv[0]):
        raise EngineError("engine binary must be an absolute path", "bad_command")
    return list(argv)


def subprocess_runner(argv, stdin=None, timeout=60.0, max_output=1000000, cwd=None):
    """Default runner. No shell, scrubbed env (no proxies, HF offline), timeout, output cap."""
    try:
        p = subprocess.run(list(argv), input=stdin, capture_output=True, timeout=timeout, cwd=cwd,
                           env=dict(_SAFE_ENV), shell=False, check=False)
    except subprocess.TimeoutExpired:
        raise EngineError("engine timed out", "engine_timeout")
    except OSError:
        raise EngineError("engine could not be started", "engine_missing")
    if len(p.stdout) > max_output or len(p.stderr) > max_output:
        raise EngineError("engine output too large", "engine_output_too_large")
    return RunResult(p.returncode, p.stdout, p.stderr)


class _Base:
    offline = True

    def __init__(self, binary, runner=None, timeout_s=60.0, max_output=1000000):
        self.binary, self.runner = binary, runner or subprocess_runner
        self.timeout_s, self.max_output = timeout_s, max_output

    def _run(self, argv, stdin=None, cwd=None):
        argv = check_argv(argv)
        res = self.runner(argv, stdin=stdin, timeout=self.timeout_s, max_output=self.max_output, cwd=cwd)
        if res.returncode != 0:
            raise EngineError("%s exited with status %s" % (self.name, res.returncode), "engine_failed")
        return res


def _lang(lang):
    if not _LANG.match(lang or ""):
        raise EngineError("bad language code", "bad_command")
    return lang


def _path_arg(p):
    if not isinstance(p, str) or not p or p.startswith("-"):
        raise EngineError("bad path argument", "bad_command")
    return p


class WhisperCppStt(_Base):
    """whisper.cpp CLI (whisper-cli / main). Good on Pi 4 with tiny/base int8 models (estimate: base.en is
    roughly real-time or slower on a Pi 4; much faster on the RTX 4050 laptop with CUDA builds)."""
    name = "whisper.cpp"

    def __init__(self, binary, model, threads=4, **kw):
        super().__init__(binary, **kw)
        self.model, self.threads = _path_arg(model), int(threads)

    def transcribe(self, wav_path, lang="en"):
        argv = [self.binary, "-m", self.model, "-f", _path_arg(wav_path), "-l", _lang(lang),
                "-t", str(self.threads), "-nt", "-np"]
        out = self._run(argv).stdout
        return out.decode("utf-8", "replace") if isinstance(out, (bytes, bytearray)) else str(out)


class CallableStt:
    """Wrap any local function fn(wav_path, lang) -> str: faster-whisper, Vosk, etc. (see README)."""
    offline = True

    def __init__(self, fn, name="callable-stt"):
        self.fn, self.name = fn, name

    def transcribe(self, wav_path, lang="en"):
        try:
            return self.fn(wav_path, lang)
        except EngineError:
            raise
        except Exception:
            raise EngineError("%s failed" % self.name, "engine_failed")


class PiperTts(_Base):
    """Piper (fast, small voices; real-time on Pi 4 with medium/low voices - estimate)."""
    name = "piper"

    def __init__(self, binary, model, **kw):
        super().__init__(binary, **kw)
        self.model = _path_arg(model)

    def synthesize(self, text, out_path, lang="en"):
        argv = [self.binary, "--model", self.model, "--output_file", _path_arg(out_path)]
        self._run(argv, stdin=(text + "\n").encode("utf-8"))


class EspeakTts(_Base):
    """espeak-ng fallback: robotic but tiny; runs anywhere."""
    name = "espeak-ng"

    def synthesize(self, text, out_path, lang="en"):
        argv = [self.binary, "-v", _lang(lang), "-w", _path_arg(out_path), "--stdin"]
        self._run(argv, stdin=text.encode("utf-8"))


class CallableTts:
    offline = True

    def __init__(self, fn, name="callable-tts"):
        self.fn, self.name = fn, name

    def synthesize(self, text, out_path, lang="en"):
        try:
            self.fn(text, out_path, lang)
        except EngineError:
            raise
        except Exception:
            raise EngineError("%s failed" % self.name, "engine_failed")


class AplayPlayer(_Base):
    name = "aplay"

    def __init__(self, binary="/usr/bin/aplay", **kw):
        super().__init__(binary, **kw)

    def __call__(self, wav_path):
        self._run([self.binary, "-q", _path_arg(wav_path)])


def clean_stt_output(raw, max_chars=4000):
    """Raw engine stdout -> (text, truncated). Drops timestamps like [00:00:00.000 --> 00:00:02.000]."""
    text = re.sub(r"\[\d\d:\d\d:\d\d\.\d+\s*-->\s*\d\d:\d\d:\d\d\.\d+\]", " ", str(raw))
    return sanitize_transcript(text, max_chars)


def require_offline(engine, kind):
    if engine is not None and getattr(engine, "offline", False) is not True:
        raise EngineError("%s engine is not declared offline; refused" % kind, "network_refused")
    return engine
