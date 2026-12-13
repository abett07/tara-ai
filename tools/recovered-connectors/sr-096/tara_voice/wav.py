"""Pure-Python WAV handling (stdlib wave + array). Output is always mono 16-bit samples.

Hostile-input rules: size and duration caps are checked BEFORE decoding; only integer PCM is accepted;
the declared frame count must be fully present.
"""
import io
import math
import struct
import sys
import wave
from array import array

from .errors import LimitExceeded, WavError


def clip16(v):
    return -32768 if v < -32768 else 32767 if v > 32767 else int(v)


def write_wav(samples, rate):
    """Mono 16-bit PCM WAV bytes."""
    a = samples if isinstance(samples, array) and samples.typecode == "h" else array("h", (clip16(x) for x in samples))
    if sys.byteorder == "big":
        a = array("h", a)
        a.byteswap()
    bio = io.BytesIO()
    w = wave.open(bio, "wb")
    try:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(int(rate))
        w.writeframes(a.tobytes())
    finally:
        w.close()
    return bio.getvalue()


def _decode(raw, width):
    if width == 1:
        return array("h", ((b - 128) << 8 for b in raw))
    if width == 2:
        a = array("h")
        a.frombytes(raw)
        if sys.byteorder == "big":
            a.byteswap()
        return a
    if width == 3:
        return array("h", (int.from_bytes(raw[i:i + 3], "little", signed=True) >> 8
                           for i in range(0, len(raw), 3)))
    vals = struct.unpack("<%di" % (len(raw) // 4), raw)
    return array("h", (v >> 16 for v in vals))


def to_mono(a, channels):
    if channels == 1:
        return a
    return array("h", (sum(a[i:i + channels]) // channels for i in range(0, len(a) - channels + 1, channels)))


def resample(samples, src, dst):
    """Linear resampling (no anti-alias filter: capture at the target rate when you can)."""
    if src == dst or not len(samples):
        return array("h", samples)
    n_out = len(samples) * dst // src
    step, last = src / float(dst), len(samples) - 1
    out = array("h")
    for i in range(n_out):
        pos = i * step
        j = int(pos)
        a = samples[min(j, last)]
        b = samples[min(j + 1, last)]
        out.append(clip16(a + (b - a) * (pos - j)))
    return out


class Audio:
    __slots__ = ("rate", "samples")

    def __init__(self, rate, samples):
        self.rate, self.samples = int(rate), samples

    @property
    def duration(self):
        return len(self.samples) / float(self.rate)

    def to_wav(self):
        return write_wav(self.samples, self.rate)


def read_wav(data, max_bytes=4000000, max_seconds=60.0, target_rate=None):
    """Parse WAV bytes -> Audio (mono int16, optionally resampled)."""
    if not isinstance(data, (bytes, bytearray)):
        raise WavError("audio must be bytes")
    if len(data) > max_bytes:
        raise LimitExceeded("audio file too large")
    try:
        w = wave.open(io.BytesIO(bytes(data)), "rb")
    except (wave.Error, EOFError, struct.error):
        raise WavError("not a PCM WAV file")
    try:
        ch, width, rate, n = w.getnchannels(), w.getsampwidth(), w.getframerate(), w.getnframes()
        if not 1 <= ch <= 8 or width not in (1, 2, 3, 4) or not 8000 <= rate <= 48000:
            raise WavError("unsupported WAV format")
        if n <= 0:
            raise WavError("empty audio")
        if n / float(rate) > max_seconds:
            raise LimitExceeded("audio too long")
        raw = w.readframes(n)
    except (wave.Error, EOFError, struct.error):
        raise WavError("corrupt WAV file")
    finally:
        w.close()
    if len(raw) < n * ch * width:
        raise WavError("truncated WAV data")
    samples = to_mono(_decode(raw, width), ch)
    if target_rate and target_rate != rate:
        samples, rate = resample(samples, rate, target_rate), target_rate
    return Audio(rate, samples)


def rms(samples):
    if not len(samples):
        return 0.0
    return math.sqrt(sum(x * x for x in samples) / float(len(samples)))


def to_array(chunk):
    """bytes (little-endian int16) or array/list -> array('h')."""
    if isinstance(chunk, array) and chunk.typecode == "h":
        return chunk
    if isinstance(chunk, (bytes, bytearray)):
        a = array("h")
        a.frombytes(bytes(chunk[:len(chunk) - (len(chunk) % 2)]))
        if sys.byteorder == "big":
            a.byteswap()
        return a
    return array("h", (clip16(x) for x in chunk))
