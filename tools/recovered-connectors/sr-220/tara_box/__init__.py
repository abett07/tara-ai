"""SR-220 (assumed scope): Box.com Content API v2.0 connector for T.A.R.A. (read-first, approval-gated writes)."""
from .auth import EnvTokenProvider, FileTokenProvider
from .config import BoxConfig
from .drafts import ApprovalGate, Draft, DraftStore
from .errors import (AccessDenied, ApprovalDenied, AuthRequired, BadRequest, BoxError, Conflict, DisallowedRequest,
                     DraftNotFound, DraftStateError, NotEnabled, NotFound, NotReady, OutOfScope, PreconditionFailed,
                     RateLimited, ServerError, TooLarge, TransportError, UncertainWrite, WritesDisabled)
from .http import BoxHTTP, build_multipart, check_download_url, check_request, urllib_transport
from .redact import redact
from .registry import build_tool_registry, call_tool, create_box
from .tools import BoxTools, in_scope
from .writes import BoxWriter

__all__ = [
    "EnvTokenProvider", "FileTokenProvider", "BoxConfig", "ApprovalGate", "Draft", "DraftStore", "AccessDenied",
    "ApprovalDenied", "AuthRequired", "BadRequest", "BoxError", "Conflict", "DisallowedRequest", "DraftNotFound",
    "DraftStateError", "NotEnabled", "NotFound", "NotReady", "OutOfScope", "PreconditionFailed", "RateLimited",
    "ServerError", "TooLarge", "TransportError", "UncertainWrite", "WritesDisabled", "BoxHTTP", "build_multipart",
    "check_download_url", "check_request", "urllib_transport", "redact", "build_tool_registry", "call_tool",
    "create_box", "BoxTools", "in_scope", "BoxWriter",
]
__version__ = "0.1.0"
