"""SR-104 (ASSUMED SCOPE): WhatsApp Business Cloud API connector for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .config import WhatsAppConfig, env_provider, file_provider, normalize_number
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, DisallowedRequest, DraftNotFound,
                     DraftStateError, FeatureDisabled, MediaDisabled, NotFound, OptedOut, PayloadError, RateLimited,
                     ServerError, TargetNotAllowed, TransportError, Unsupported, WhatsAppError, WindowClosed,
                     WritesDisabled)
from .graph import GraphHTTP, classify, urllib_transport
from .ratelimit import SlidingLimiter
from .redact import mask_number, redact
from .registry import build_tool_registry, call_tool
from .server import make_handler, serve
from .store import MessageStore
from .tools import WhatsAppTools
from .webhook import WebhookProcessor, sign, verify_signature

import logging as _logging

_logging.getLogger("tara_whatsapp").addHandler(_logging.NullHandler())

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
