"""SR-102 (ASSUMED SCOPE): iMessage for T.A.R.A. via a Tailscale-only Mac relay. Opt-in, stdlib only, no telemetry.
Unofficial: Apple has no iMessage API; this may break with any macOS update."""
from .applescript import (OsascriptRunner, SEND_SCRIPT_LINES, build_send_argv, escape_applescript_string, render_audit,
                          validate_text)
from .chatdb import ChatDB
from .client import RelayClient, classify, urllib_transport
from .config import (ClientConfig, RelayConfig, env_provider, file_provider, is_private_address, normalize_handle)
from .decode import apple_time_to_unix, decode_attributed_body, message_text
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, DbError, DisallowedRequest, DraftNotFound,
                     DraftStateError, FeatureDisabled, IMessageError, NotFound, PayloadError, RateLimited, ReplayError,
                     ScriptError, ServerError, TargetNotAllowed, TransportError, Unsupported, WritesDisabled)
from .ratelimit import SlidingLimiter
from .redact import mask_handle, redact
from .registry import build_tool_registry, call_tool
from .relay import RelayService, send_hash
from .server import make_handler, serve
from .tools import IMessageTools

import logging as _logging

_logging.getLogger("tara_imessage").addHandler(_logging.NullHandler())

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
