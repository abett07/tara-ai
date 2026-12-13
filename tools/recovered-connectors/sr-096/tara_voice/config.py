"""Configuration. Everything is off or empty by default (secure by default)."""
import re
from dataclasses import dataclass

_LANG = re.compile(r"^(auto|[a-z]{2,3}(-[A-Za-z]{2,4})?)$")


@dataclass(frozen=True)
class VoiceConfig:
    enabled: bool = False               # master switch: nothing works until True
    sample_rate: int = 16000            # Hz used for capture and STT input
    frame_ms: int = 30
    max_listen_s: float = 15.0          # hard cap per capture
    mic_ttl_s: float = 120.0            # mic auto-off after this many seconds
    mic_ttl_max_s: float = 900.0
    mic_off_after_listen: bool = True   # one-shot: mic goes off after each capture
    max_wav_bytes: int = 4000000
    max_audio_s: float = 60.0
    max_transcript_chars: int = 4000
    max_tts_chars: int = 1000
    max_tts_s: float = 60.0
    engine_timeout_s: float = 60.0
    max_engine_output: int = 1000000
    language: str = "en"
    wake_phrase: str = ""               # optional; empty = wake word off
    wake_max_s: float = 60.0
    audio_dirs: tuple = ()              # dirs from which audio files may be read
    actions_enabled: bool = False       # voice-proposed actions (still need approval)
    action_tools: tuple = ()            # allow-list of tool names
    approval_ttl_s: int = 600
    max_action_bytes: int = 4096

    def __post_init__(self):
        def need(ok, msg):
            if not ok:
                raise ValueError(msg)
        need(8000 <= self.sample_rate <= 48000, "sample_rate must be 8000..48000")
        need(10 <= self.frame_ms <= 60, "frame_ms must be 10..60")
        need(0 < self.max_listen_s <= 60, "max_listen_s must be in (0, 60]")
        need(0 < self.mic_ttl_s <= self.mic_ttl_max_s <= 3600, "bad mic ttl")
        need(0 < self.max_audio_s <= 300, "max_audio_s must be in (0, 300]")
        need(0 < self.max_wav_bytes <= 50000000, "max_wav_bytes out of range")
        need(0 < self.max_transcript_chars <= 20000, "max_transcript_chars out of range")
        need(0 < self.max_tts_chars <= 5000, "max_tts_chars out of range")
        need(0 < self.engine_timeout_s <= 600, "engine_timeout_s out of range")
        need(0 < self.max_engine_output <= 50000000, "max_engine_output out of range")
        need(bool(_LANG.match(self.language)), "bad language code")
        need(len(self.wake_phrase) <= 40, "wake_phrase too long")
        need(0 < self.approval_ttl_s <= 600, "approval_ttl_s must be <= 600")
        need(0 < self.max_action_bytes <= 65536, "max_action_bytes out of range")
        need(isinstance(self.audio_dirs, tuple) and isinstance(self.action_tools, tuple),
             "audio_dirs and action_tools must be tuples")
