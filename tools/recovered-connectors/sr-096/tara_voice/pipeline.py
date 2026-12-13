"""The local voice pipeline: capture -> VAD -> local STT -> untrusted transcript; text -> local TTS -> playback.

Privacy invariants: mic off by default and human-enabled only; one-shot capture; audio only in RAM plus a private
temp dir that is deleted right after the engine call; no audio or transcript is ever logged; nothing leaves the
device (engines must be offline, runner has no shell and a scrubbed env, URLs refused).
"""
import os
from array import array
from collections import deque
from contextlib import contextmanager

from . import text as T
from .engines import clean_stt_output, require_offline
from .errors import Disabled, EngineError, PathNotAllowed, VoiceError, LimitExceeded
from .tmp import PrivateTemp
from .vad import Segmenter, VadConfig, detect, trim_to_speech
from .wav import Audio, read_wav, to_array


class VoicePipeline:
    def __init__(self, cfg, state, mic, stt=None, tts=None, player=None, source_factory=None,
                 tmp=None, vad_cfg=None, wake_detector=None):
        self.cfg, self.state, self.mic = cfg, state, mic
        self.stt, self.tts = require_offline(stt, "stt"), require_offline(tts, "tts")
        self.player, self.source_factory = player, source_factory
        self.tmp = tmp or PrivateTemp()
        self.vad_cfg = vad_cfg or VadConfig(frame_ms=cfg.frame_ms)
        self.wake_detector = wake_detector
        self.recent = deque(maxlen=10)       # recent transcripts, RAM only (used to reject spoken approval tokens)

    def recent_transcripts(self):
        return list(self.recent)

    def _need_enabled(self):
        if not self.cfg.enabled:
            raise Disabled("voice is disabled")

    def _settle(self):
        self.state.set("idle" if self.mic.is_on() else "off", "done")

    @contextmanager
    def _op(self, st, reason):
        self._need_enabled()
        self.state.set(st, reason)
        try:
            yield
        except VoiceError as e:
            self.state.set("error", e.code)
            raise
        except Exception:
            self.state.set("error", "unexpected")
            raise
        finally:
            self._settle()

    # ---- capture -------------------------------------------------------------------------------
    def _open(self):
        if self.source_factory is None:
            raise EngineError("no audio source configured", "not_configured")
        return self.source_factory(self.cfg.sample_rate)

    def _next_segment(self, src, seg, budget):
        """Read until one speech segment ends. Returns (Segment|None, samples_used, hit_cap)."""
        used = 0
        while True:
            if not self.mic.is_on():
                break
            if used >= budget:
                done = seg.flush()
                return (done[0][1] if done else None), used, True
            chunk = src.read(seg.n)
            if not len(chunk):
                break
            a = to_array(chunk)
            used += len(a)
            for _, s in seg.feed(a):
                return s, used, False
        done = seg.flush()
        return (done[0][1] if done else None), used, False

    def _cap(self, max_seconds, default):
        if max_seconds is None:
            return default
        if not isinstance(max_seconds, (int, float)) or max_seconds <= 0:
            raise ValueError("max_seconds must be a positive number")
        return min(float(max_seconds), default)

    def _stt(self, audio, lang):
        if self.stt is None:
            raise EngineError("no STT engine configured", "not_configured")
        lang = lang or self.cfg.language
        self.state.set("processing", "stt")
        with self.tmp.session() as s:
            p = s.write("utt.wav", audio.to_wav())
            raw = self.stt.transcribe(p, lang)
        text, trunc = clean_stt_output(raw, self.cfg.max_transcript_chars)
        self.recent.append(text)
        return text, trunc

    def _result(self, text, trunc, dur, mode, **extra):
        r = T.wrap_untrusted(text, mode=mode, truncated=trunc, speech=extra.pop("speech", bool(text)),
                             audio_s=round(dur, 2), engine=getattr(self.stt, "name", None), audio_retained=False)
        r.update(extra)
        return r

    def _finish_capture(self):
        if self.cfg.mic_off_after_listen:
            self.mic.disable("one-shot capture done")

    def listen(self, mode="vad", max_seconds=None, stop=None, lang=None):
        """mode 'ptt': record until stop() is true (button released) or the cap; 'vad': until one utterance ends."""
        if mode not in ("ptt", "vad"):
            raise ValueError("mode must be 'ptt' or 'vad'")
        self._need_enabled()
        self.mic.require_on()
        cap = self._cap(max_seconds, self.cfg.max_listen_s)
        rate = self.cfg.sample_rate
        with self._op("listening", mode):
            try:
                with self._open() as src:
                    if mode == "vad":
                        seg, used, capped = self._next_segment(src, Segmenter(rate, self.vad_cfg), int(cap * rate))
                        samples = seg.samples if seg else None
                        capped = capped or bool(seg and seg.truncated)
                    else:
                        buf, capped = array("h"), False
                        while self.mic.is_on() and not (stop and stop()):
                            if len(buf) >= cap * rate:
                                capped = True
                                break
                            chunk = src.read(self.vad_cfg.frame_ms * rate // 1000)
                            if not len(chunk):
                                break
                            buf.extend(to_array(chunk))
                        samples = trim_to_speech(buf, rate, self.vad_cfg)
            finally:
                self._finish_capture()
            if samples is None or not len(samples):
                return self._result("", False, 0.0, mode, speech=False, capped=capped)
            audio = Audio(rate, samples)
            text, trunc = self._stt(audio, lang)
            return self._result(text, trunc, audio.duration, mode, speech=True, capped=capped)

    def listen_for_wake(self, lang=None, max_seconds=None):
        """Optional wake word. Needs cfg.wake_phrase (matched on the local transcript of each loud segment) or an
        injected wake_detector(samples)->True. Non-matching segments are dropped and never kept."""
        self._need_enabled()
        if not self.cfg.wake_phrase and self.wake_detector is None:
            raise Disabled("wake word is not configured")
        self.mic.require_on()
        rate = self.cfg.sample_rate
        budget = int(self._cap(max_seconds, self.cfg.wake_max_s) * rate)
        phrase = T.normalize_phrase(self.cfg.wake_phrase)
        with self._op("listening", "wake"):
            try:
                with self._open() as src:
                    seg = Segmenter(rate, self.vad_cfg)
                    while budget > 0 and self.mic.is_on():
                        s, used, capped = self._next_segment(src, seg, budget)
                        budget -= max(used, 1)
                        if s is None:
                            if capped:
                                break
                            continue
                        audio = Audio(rate, s.samples)
                        rest = None
                        if self.wake_detector is not None:
                            if self.wake_detector(audio.samples) is not True:
                                continue
                            rest = ""
                        else:
                            text, _ = self._stt(audio, lang)
                            heard = T.normalize_phrase(text)
                            if not (heard == phrase or heard.startswith(phrase + " ")):
                                continue
                            rest = heard[len(phrase):].strip()
                        if rest:
                            return self._result(rest, False, audio.duration, "wake", woke=True)
                        s2, _, _ = self._next_segment(src, seg, max(budget, int(rate)))
                        if s2 is None:
                            return self._result("", False, 0.0, "wake", woke=True, speech=False)
                        a2 = Audio(rate, s2.samples)
                        text, trunc = self._stt(a2, lang)
                        return self._result(text, trunc, a2.duration, "wake", woke=True)
            finally:
                self._finish_capture()
            return self._result("", False, 0.0, "wake", woke=False, speech=False)

    # ---- files ---------------------------------------------------------------------------------
    def _safe_path(self, path):
        if not isinstance(path, str) or not path or "\x00" in path:
            raise PathNotAllowed("bad path")
        real = os.path.realpath(path)
        for d in self.cfg.audio_dirs:
            base = os.path.realpath(d)
            if real.startswith(base.rstrip(os.sep) + os.sep):
                if not os.path.isfile(real):
                    raise PathNotAllowed("not a regular file")
                if os.path.getsize(real) > self.cfg.max_wav_bytes:
                    raise LimitExceeded("audio file too large")
                return real
        raise PathNotAllowed("path is outside the allowed audio directories")

    def _load(self, path):
        real = self._safe_path(path)
        with open(real, "rb") as f:
            data = f.read(self.cfg.max_wav_bytes + 1)
        return read_wav(data, self.cfg.max_wav_bytes, self.cfg.max_audio_s, self.cfg.sample_rate)

    def transcribe_file(self, path, lang=None):
        self._need_enabled()
        audio = self._load(path)
        with self._op("processing", "file"):
            text, trunc = self._stt(audio, lang)
        return self._result(text, trunc, audio.duration, "file", speech=bool(text))

    def analyze_file(self, path):
        """VAD only: where is speech? (No STT, no engine.)"""
        self._need_enabled()
        audio = self._load(path)
        segs = detect(audio.samples, audio.rate, self.vad_cfg)
        return {"duration_s": round(audio.duration, 2), "rate": audio.rate,
                "segments": [s.info() for s in segs[:100]], "segment_count": len(segs)}

    # ---- speech out ----------------------------------------------------------------------------
    def speak(self, text, lang=None):
        self._need_enabled()
        if self.tts is None or self.player is None:
            raise EngineError("no TTS engine or player configured", "not_configured")
        clean = T.prepare_tts_text(text, self.cfg.max_tts_chars)
        if self.mic.is_on():
            self.mic.disable("half-duplex: speaking")      # never listen to ourselves
        with self._op("speaking", "tts"):
            with self.tmp.session() as s:
                out = s.path("tts.wav")
                self.tts.synthesize(clean, out, lang or self.cfg.language)
                data = s.read("tts.wav", self.cfg.max_wav_bytes)
                if not data:
                    raise EngineError("TTS produced no audio", "engine_failed")
                audio = read_wav(data, self.cfg.max_wav_bytes, self.cfg.max_tts_s)
                self.player(out)
        return {"spoken": True, "chars": len(clean), "duration_s": round(audio.duration, 2),
                "engine": getattr(self.tts, "name", None)}
