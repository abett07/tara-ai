"""SR-100: Slack READ-ONLY connector for T.A.R.A. (direct Slack Web API, local token, stdlib only)."""
from .allowlist import (DEFAULT_SCOPES, READ_ONLY_METHODS, analyze_scopes, check_request,
                        required_scopes)
from .config import env_token_provider, file_token_provider
from .errors import (AccessDenied, AuthRequired, BadRequest, ChannelNotAllowed, DisallowedRequest,
                     MissingScope, NotFound, NotInChannel, RateLimited, ServerError, SlackError,
                     TransportError, UnsafeToken)
from .http import SlackHTTP, urllib_transport
from .policy import ChannelPolicy
from .redact import redact
from .registry import build_tool_registry, call_tool
from .tools import SlackTools, create_slack_tools

__all__ = [
    "AccessDenied", "AuthRequired", "BadRequest", "ChannelNotAllowed", "DisallowedRequest", "MissingScope",
    "NotFound", "NotInChannel", "RateLimited", "ServerError", "SlackError", "TransportError", "UnsafeToken",
    "DEFAULT_SCOPES", "READ_ONLY_METHODS", "analyze_scopes", "check_request", "required_scopes",
    "env_token_provider", "file_token_provider", "SlackHTTP", "urllib_transport", "ChannelPolicy", "redact",
    "build_tool_registry", "call_tool", "SlackTools", "create_slack_tools",
]
__version__ = "0.1.0"
