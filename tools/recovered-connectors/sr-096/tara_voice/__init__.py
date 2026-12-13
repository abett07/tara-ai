"""T.A.R.A. SR-096 (ASSUMED scope): local-only voice pipeline. stdlib only, no network, mic off by default."""
from collections import namedtuple
import time

from .actions import ActionManager
from .config import VoiceConfig
from .drafts import ApprovalGate, DraftStore
from .pipeline import VoicePipeline
from .registry import build_tool_registry, call_tool
from .state import ListeningState, MicSwitch
from .tools import VoiceTools

__all__ = ["create_voice", "VoiceConfig", "ApprovalGate", "call_tool", "build_tool_registry"]

Voice = namedtuple("Voice", "tools registry mic state pipeline gate")


def create_voice(config=None, stt=None, tts=None, player=None, source_factory=None, approver=None,
                 executor=None, clock=time.time, log=None, tmp=None, wake_detector=None, vad_cfg=None, gate=None):
    """Returns Voice(tools, registry, mic, state, pipeline, gate).
    HUMAN-facing: mic.enable(), gate.grant(). MODEL-facing: tools / registry only.
    approver defaults to the reference gate; pass your own UI-backed approver for production."""
    cfg = config or VoiceConfig()
    state = ListeningState(clock, log)
    mic = MicSwitch(state, cfg, clock)
    pipe = VoicePipeline(cfg, state, mic, stt=stt, tts=tts, player=player, source_factory=source_factory,
                         tmp=tmp, wake_detector=wake_detector, vad_cfg=vad_cfg)
    gate = gate or ApprovalGate(clock, cfg.approval_ttl_s)
    store = DraftStore(clock)
    actions = ActionManager(cfg, store, approver or gate, executor, pipe.recent_transcripts)
    tools = VoiceTools(cfg, state, mic, pipe, actions)
    return Voice(tools, build_tool_registry(tools), mic, state, pipe, gate)
