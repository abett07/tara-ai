"""Energy VAD with an adaptive noise floor and hysteresis. Pure Python, no models.

Estimate: ~0.15 s CPU per 10 s of 16 kHz audio on a laptop, a few times slower on a Pi 4.
It detects loudness, not speech: music or a TV counts as speech. Use as a gate before STT.
"""
import math
from array import array
from collections import deque
from dataclasses import dataclass


def dbfs(samples):
    if not len(samples):
        return -90.0
    ms = sum(x * x for x in samples) / float(len(samples))
    if ms <= 0:
        return -90.0
    return max(-90.0, 10.0 * math.log10(ms / (32768.0 ** 2)))


@dataclass(frozen=True)
class VadConfig:
    frame_ms: int = 30
    min_db: float = -50.0          # absolute floor of the threshold
    margin_db: float = 12.0        # speech must exceed noise floor by this much
    max_noise_db: float = -40.0    # noise estimate is clamped here so loud starts still trigger
    calib_frames: int = 5
    noise_alpha: float = 0.05
    start_frames: int = 3          # consecutive loud frames to start
    hangover_frames: int = 10      # consecutive quiet frames to end
    preroll_frames: int = 5
    min_speech_frames: int = 6
    max_segment_s: float = 30.0


class Segment:
    def __init__(self, start_sample, end_sample, rate, speech_frames, truncated, samples):
        self.start_sample, self.end_sample, self.rate = start_sample, end_sample, rate
        self.speech_frames, self.truncated, self.samples = speech_frames, truncated, samples

    @property
    def start_s(self):
        return self.start_sample / float(self.rate)

    @property
    def end_s(self):
        return self.end_sample / float(self.rate)

    def info(self):
        return {"start_s": round(self.start_s, 3), "end_s": round(self.end_s, 3),
                "duration_s": round(self.end_s - self.start_s, 3), "truncated": self.truncated}


class Segmenter:
    """Streaming segmenter: feed(samples) -> list of ("end", Segment). flush() closes an open segment."""

    def __init__(self, rate, cfg=None):
        self.cfg = cfg or VadConfig()
        self.rate = int(rate)
        self.n = self.rate * self.cfg.frame_ms // 1000
        if self.n < 8:
            raise ValueError("frame too small")
        self._buf, self._idx, self._noise = array("h"), 0, None
        self._ring = deque(maxlen=self.cfg.preroll_frames + self.cfg.start_frames)
        self._run, self._in, self._cur, self._silence, self._sp, self._start = 0, False, None, 0, 0, 0
        self._max_frames = max(1, int(self.cfg.max_segment_s * 1000 / self.cfg.frame_ms))

    @property
    def in_speech(self):
        return self._in

    @property
    def noise_db(self):
        return self._noise

    def feed(self, samples):
        self._buf.extend(samples)
        out = []
        while len(self._buf) >= self.n:
            frame = self._buf[:self.n]
            del self._buf[:self.n]
            ev = self._frame(frame)
            if ev:
                out.append(ev)
        return out

    def flush(self):
        out = []
        if self._in:
            seg = self._finish(False)
            if seg:
                out.append(("end", seg))
        return out

    def _clamp(self, db):
        return min(db, self.cfg.max_noise_db)

    def _frame(self, frame):
        c, idx = self.cfg, self._idx
        self._idx += 1
        db = dbfs(frame)
        if self._noise is None:
            self._noise = self._clamp(db)
        elif idx < c.calib_frames:
            self._noise = min(self._noise, self._clamp(db))
        loud = db > max(c.min_db, self._noise + c.margin_db)
        if not self._in:
            self._ring.append((idx, frame))
            if loud:
                self._run += 1
            else:
                self._run = 0
                if idx >= c.calib_frames:
                    self._noise += c.noise_alpha * (self._clamp(db) - self._noise)
            if self._run >= c.start_frames:
                self._in, self._silence, self._sp = True, 0, self._run
                self._start = self._ring[0][0]
                self._cur = array("h")
                for _, f in self._ring:
                    self._cur.extend(f)
                self._ring.clear()
                self._run = 0
            return None
        self._cur.extend(frame)
        if loud:
            self._sp += 1
            self._silence = 0
        else:
            self._silence += 1
        if self._silence >= c.hangover_frames:
            seg = self._finish(False)
        elif len(self._cur) // self.n >= self._max_frames:
            seg = self._finish(True)
        else:
            return None
        return ("end", seg) if seg else None

    def _finish(self, truncated):
        frames = len(self._cur) // self.n
        start = self._start * self.n
        seg = None
        if self._sp >= self.cfg.min_speech_frames:
            seg = Segment(start, start + frames * self.n, self.rate, self._sp, truncated, self._cur)
        self._in, self._cur, self._silence, self._sp, self._run = False, None, 0, 0, 0
        self._ring.clear()
        return seg


def detect(samples, rate, cfg=None):
    """Offline: all speech segments in a buffer."""
    s = Segmenter(rate, cfg)
    out = [seg for _, seg in s.feed(samples)]
    out.extend(seg for _, seg in s.flush())
    return out


def trim_to_speech(samples, rate, cfg=None):
    """Samples from the first speech onset (with pre-roll) to the last segment end, or None."""
    segs = detect(samples, rate, cfg)
    if not segs:
        return None
    return samples[segs[0].start_sample:segs[-1].end_sample]
