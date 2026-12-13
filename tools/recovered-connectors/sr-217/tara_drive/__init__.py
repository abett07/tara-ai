"""SR-217: Google Drive READ-ONLY connector slice for T.A.R.A."""
from .errors import (AccessDenied, AuthRequired, BadRequest, DisallowedRequest, DriveError,
                     NotFound, RateLimited, ServerError, TransportError)
from .http import DriveHTTP, check_request, urllib_transport
from .redact import redact
from .registry import build_tool_registry, call_tool
from .tools import DRIVE_READONLY_SCOPE, DriveTools, create_drive_tools, escape_q_literal

__all__ = [
    "AccessDenied", "AuthRequired", "BadRequest", "DisallowedRequest", "DriveError", "NotFound",
    "RateLimited", "ServerError", "TransportError", "DriveHTTP", "check_request", "urllib_transport",
    "redact", "build_tool_registry", "call_tool", "DRIVE_READONLY_SCOPE", "DriveTools",
    "create_drive_tools", "escape_q_literal",
]
__version__ = "0.1.0"
