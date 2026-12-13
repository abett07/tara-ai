"""T.A.R.A. SR-086 (ASSUMED scope): privacy-first push notifications. Stdlib only."""
import time

from .backends import FcmBackend, GotifyBackend, NtfyBackend, UnifiedPushBackend, make_backend
from .config import PushConfig
from .drafts import ApprovalGate, DraftStore
from .errors import *  # noqa: F401,F403
from .errors import PushError
from .log import DeliveryLog
from .notifier import Notifier
from .registry import build_tool_registry, call_tool
from .sender import Sender
from .tools import PushTools

__version__ = "0.1.0"
__all__ = ["create_push", "PushConfig", "ApprovalGate", "build_tool_registry", "call_tool", "PushError"]


def create_push(config=None, transport=None, clock=time.time, sleep=time.sleep, environ=None, approver=None, gate=None):
    """Wire everything. approver defaults to a reference ApprovalGate; production must pass the approval UI's own
    approver (it must return the literal True). Returns (tools, registry, notifier, log, gate). Close log when done."""
    cfg = config or PushConfig()
    log = DeliveryLog(cfg.log_path)
    gate = gate or ApprovalGate(clock, cfg.approval_ttl)
    sender = Sender(cfg, transport, clock, sleep, environ)
    notifier = Notifier(cfg, sender, log, clock, approver or gate)
    tools = PushTools(cfg, notifier, log)
    return tools, build_tool_registry(tools), notifier, log, gate
