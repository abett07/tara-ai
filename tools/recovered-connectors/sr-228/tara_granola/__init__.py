"""T.A.R.A. SR-228 (ASSUMED scope): read-only import of the user's Granola meeting notes. stdlib only, no network,
off by default. See README.md."""
from collections import namedtuple
import time

from .config import GranolaConfig
from .drafts import ApprovalGate, DraftStore
from .errors import FeatureDisabled, GranolaError
from .handoff import HandoffManager
from .registry import build_tool_registry, call_tool
from .service import GranolaService
from .sources import CacheReader, ExportImporter, RemoteApiAdapter, build_source
from .store import MeetingStore

__all__ = ["create_granola", "GranolaConfig", "ApprovalGate", "call_tool", "build_tool_registry", "ExportImporter",
           "CacheReader", "RemoteApiAdapter", "FeatureDisabled", "GranolaError"]

Granola = namedtuple("Granola", "service handoffs registry store gate")


def create_granola(config=None, source=None, sender=None, approver=None, clock=time.time, store=None, gate=None,
                   include_apply=True):
    """Returns Granola(service, handoffs, registry, store, gate).
    HUMAN-facing: gate.grant(draft_id, payload_sha256, "handoff") and the consent dict you pass.
    MODEL-facing: registry only. sender(target, handoff_dict) is your own injected function (nothing is bundled)."""
    cfg = (config or GranolaConfig()).validate()
    store = store or MeetingStore(clock, cfg.max_store_meetings)
    svc = GranolaService(cfg, source or build_source(cfg), store, clock)
    gate = gate or ApprovalGate(clock, 600)
    handoffs = HandoffManager(cfg, store, DraftStore(clock, cfg.draft_ttl), approver or gate, sender, svc._enter)
    return Granola(svc, handoffs, build_tool_registry(svc, handoffs, include_apply), store, gate)
