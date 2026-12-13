"""T.A.R.A. SR-114 (ASSUMED scope): local meeting notes from transcripts. stdlib only, no network, off by default."""
from collections import namedtuple
import time

from .config import MeetingsConfig
from .drafts import ApprovalGate, DraftStore
from .registry import build_tool_registry, call_tool
from .service import MeetingNotes
from .share import ShareManager
from .store import MeetingStore
from .summarize import ExtractiveSummarizer, LlmSummarizer

__all__ = ["create_meetings", "MeetingsConfig", "ApprovalGate", "call_tool", "build_tool_registry",
           "ExtractiveSummarizer", "LlmSummarizer"]

Meetings = namedtuple("Meetings", "service shares registry store gate")


def create_meetings(config=None, summarizer=None, voice=None, sender=None, approver=None, clock=time.time,
                    log=None, store=None, gate=None):
    """Returns Meetings(service, shares, registry, store, gate).
    HUMAN-facing: gate.grant() and the consent dict you pass. MODEL-facing: registry only.
    sender(channel, recipients, subject, body) is your own injected function (nothing is bundled)."""
    cfg = config or MeetingsConfig()
    store = store or MeetingStore(cfg.db_path, clock, cfg.max_meetings)
    svc = MeetingNotes(cfg, store, summarizer, voice, clock, log)
    gate = gate or ApprovalGate(clock, cfg.approval_ttl_s)
    shares = ShareManager(cfg, store, DraftStore(clock, cfg.draft_ttl_s), approver or gate, sender, svc._enter)
    return Meetings(svc, shares, build_tool_registry(svc, shares), store, gate)
