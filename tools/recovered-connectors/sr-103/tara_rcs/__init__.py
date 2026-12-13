"""SR-103 (ASSUMED SCOPE): RCS via Google RCS Business Messaging (RBM) for T.A.R.A. Opt-in, stdlib only, no telemetry.

There is NO public API for sending RCS as the user from their own number; this package only talks to the sanctioned
RBM agent API and refuses (typed FeatureDisabled) to pretend otherwise."""
from .auth import SCOPE, ServiceAccountTokenProvider
from .companion import COMPANION_REASON, AndroidCompanion, NullSmsFallback, SmsFallback
from .config import RcsConfig, env_provider, file_provider, normalize_number
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, DisallowedRequest, DraftNotFound,
                     DraftStateError, FeatureDisabled, NotFound, NotOptedIn, NotRcsCapable, OptedOut, PayloadError,
                     RateLimited, RcsError, ServerError, TargetNotAllowed, TransportError, Unsupported,
                     WritesDisabled)
from .ratelimit import SlidingLimiter
from .rbm import RbmHTTP, classify, urllib_transport
from .redact import mask_number, redact
from .registry import build_tool_registry, call_tool
from .server import make_handler, serve
from .store import MessageStore
from .tools import RcsTools
from .webhook import WebhookProcessor, sign, verify_signature

import logging as _logging

_logging.getLogger("tara_rcs").addHandler(_logging.NullHandler())

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
