"""Shared fixtures: synthetic audio, fake engines, fake clock. No models, no audio devices, no network."""
import io
import os
import struct
import sys
import wave
from array import array

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from tara_voice import VoiceConfig, create_voice, synth  # noqa: E402
from tara_voice.capture import SamplesSource  # noqa: E402
from tara_voice.engines import CallableStt, CallableTts  # noqa: E402
from tara_voice.wav import write_wav  # noqa: E402

RATE = 16000


class Clock:
    def __init__(self, t=1000.0):
        self.t = t

    def __call__(self):
        return self.t

    def advance(self, s):
        self.t += s


class FakeStt(CallableStt):
    """Returns scripted texts; records what the engine could see at call time."""

    def __init__(self, texts=("hello there",), fail=None):
        super().__init__(self._go, "fake-stt")
        self.texts, self.fail, self.calls = list(texts), fail, []

    def _go(self, path, lang):
        info = {"path": path, "lang": lang, "exists": os.path.isfile(path),
                "mode": os.stat(path).st_mode & 0o777 if os.path.isfile(path) else None,
                "dirmode": os.stat(os.path.dirname(path)).st_mode & 0o777,
                "bytes": os.path.getsize(path) if os.path.isfile(path) else 0}
        self.calls.append(info)
        if self.fail:
            raise self.fail
        return self.texts.pop(0) if len(self.texts) > 1 else self.texts[0]


class FakeTts(CallableTts):
    def __init__(self, seconds=1.0, write=True):
        super().__init__(self._go, "fake-tts")
        self.seconds, self.write, self.calls = seconds, write, []

    def _go(self, text, out_path, lang):
        self.calls.append({"text": text, "out": out_path, "lang": lang})
        if self.write:
            with open(out_path, "wb") as f:
                f.write(write_wav(synth.sine(300, self.seconds, RATE), RATE))


class Player:
    def __init__(self):
        self.calls = []

    def __call__(self, path):
        self.calls.append({"path": path, "exists": os.path.isfile(path)})


def cfg(**kw):
    kw.setdefault("enabled", True)
    return VoiceConfig(**kw)


def make(samples=None, stt=None, tts=None, player=None, clock=None, **cfgkw):
    """Returns (voice, clock, stt, tts, player, logs). Mic stays OFF until the test enables it."""
    clock = clock or Clock()
    executor = cfgkw.pop("executor", None)
    logs = []
    stt = stt or FakeStt()
    factory = (lambda rate: SamplesSource(samples)) if samples is not None else None
    v = create_voice(cfg(**cfgkw), stt=stt, tts=tts, player=player, source_factory=factory,
                     clock=clock, log=logs.append, executor=executor)
    return v, clock, stt, tts, player, logs


def custom_wav(rate=RATE, channels=1, width=2, frames=1600, value=1000, raw=None):
    """Hand-built PCM WAV with any width/channels (stdlib wave)."""
    bio = io.BytesIO()
    w = wave.open(bio, "wb")
    w.setnchannels(channels)
    w.setsampwidth(width)
    w.setframerate(rate)
    if raw is None:
        if width == 1:
            unit = bytes([128 + value // 256])
        elif width == 2:
            unit = struct.pack("<h", value)
        elif width == 3:
            unit = (value << 8).to_bytes(3, "little", signed=True)
        else:
            unit = struct.pack("<i", value << 16)
        raw = unit * (frames * channels)
    w.writeframes(raw)
    w.close()
    return bio.getvalue()


def speech_audio(lead=0.5, speech=1.0, tail=0.8):
    return synth.utterance(RATE, lead, speech, tail)
