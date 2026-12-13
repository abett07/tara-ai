"""Exception types. Messages never contain tokens (see redact.py) and never raw Slack text."""
import re

_CODE_RE = re.compile(r"^[A-Za-z0-9_.\-]{1,64}$")
_SCOPE_RE = re.compile(r"^[A-Za-z0-9_.:\-]{1,80}$")


class SlackError(Exception):
    """Base class for all connector errors. slack_error = sanitized Slack error code, if any."""
    code = "slack_error"

    def __init__(self, message="", slack_error=None, retry_after=None):
        super().__init__(message)
        self.slack_error = slack_error
        self.retry_after = retry_after


class AuthRequired(SlackError):
    code = "auth_required"


class MissingScope(SlackError):
    code = "missing_scope"
    needed = ()
    provided = ()


class AccessDenied(SlackError):
    code = "access_denied"


class NotInChannel(SlackError):
    code = "not_in_channel"


class NotFound(SlackError):
    code = "not_found"


class BadRequest(SlackError):
    code = "bad_request"


class RateLimited(SlackError):
    code = "rate_limited"


class ServerError(SlackError):
    code = "server_error"


class TransportError(SlackError):
    code = "transport_error"


class DisallowedRequest(SlackError):
    """Raised when a request is not on the read-only allow-list."""
    code = "disallowed_request"


class ChannelNotAllowed(SlackError):
    """Raised before any network call when a channel is not on the local allow-list."""
    code = "channel_not_allowed"


class UnsafeToken(SlackError):
    """The token carries write-capable scopes and forbid_write_scopes is on."""
    code = "unsafe_token"


_HINT_INVITE = ("the app/bot is not a member of this channel; a human must invite it in Slack "
                "(this connector never joins channels)")
_MAP = {
    "invalid_auth": (AuthRequired, "Slack rejected the token"),
    "not_authed": (AuthRequired, "no token was accepted by Slack"),
    "token_revoked": (AuthRequired, "the token was revoked"),
    "token_expired": (AuthRequired, "the token expired"),
    "account_inactive": (AuthRequired, "the token's user/app is deactivated"),
    "org_login_required": (AuthRequired, "workspace requires re-login"),
    "missing_scope": (MissingScope, "the token lacks a required read scope"),
    "not_allowed_token_type": (MissingScope, "this token type cannot call this method"),
    "no_permission": (AccessDenied, "no permission for this resource"),
    "access_denied": (AccessDenied, "access denied"),
    "accesslimited": (AccessDenied, "access limited by workspace policy"),
    "ekm_access_denied": (AccessDenied, "blocked by the workspace's EKM key"),
    "team_access_not_granted": (AccessDenied, "the app has no access to this workspace"),
    "restricted_action": (AccessDenied, "restricted by workspace policy"),
    "not_in_channel": (NotInChannel, _HINT_INVITE),
    "channel_not_found": (NotFound, "channel not found (or not visible to this token)"),
    "thread_not_found": (NotFound, "thread not found"),
    "message_not_found": (NotFound, "message not found"),
    "user_not_found": (NotFound, "user not found"),
    "users_not_found": (NotFound, "user not found"),
    "user_not_visible": (NotFound, "user not visible to this token"),
    "invalid_cursor": (BadRequest, "invalid pagination cursor"),
    "invalid_limit": (BadRequest, "invalid limit"),
    "invalid_ts_latest": (BadRequest, "invalid latest timestamp"),
    "invalid_ts_oldest": (BadRequest, "invalid oldest timestamp"),
    "invalid_arguments": (BadRequest, "invalid arguments"),
    "invalid_arg_name": (BadRequest, "invalid argument name"),
    "method_not_supported_for_channel_type": (BadRequest, "method not supported for this conversation type"),
    "ratelimited": (RateLimited, "rate limited"),
    "rate_limited": (RateLimited, "rate limited"),
    "fatal_error": (ServerError, "Slack internal error"),
    "internal_error": (ServerError, "Slack internal error"),
    "service_unavailable": (ServerError, "Slack unavailable"),
    "request_timeout": (ServerError, "Slack request timed out"),
}
RETRYABLE = frozenset(("ratelimited", "rate_limited", "fatal_error", "internal_error",
                       "service_unavailable", "request_timeout"))


def clean_code(value):
    """Return a Slack error code only if it looks like one (never echo arbitrary server text)."""
    return value if isinstance(value, str) and _CODE_RE.match(value) else "unknown_error"


def _scopes(value):
    if not isinstance(value, str):
        return ()
    return tuple(s for s in (x.strip() for x in value.split(",")) if _SCOPE_RE.match(s))[:30]


def make_error(slack_error, data=None, retry_after=None):
    """Map a Slack ok:false error code to an exception instance."""
    slack_error = clean_code(slack_error)
    cls, hint = _MAP.get(slack_error, (SlackError, "Slack returned an error"))
    msg = "Slack error '%s': %s" % (slack_error, hint)
    exc = cls(msg, slack_error=slack_error, retry_after=retry_after)
    if cls is MissingScope and isinstance(data, dict):
        exc.needed, exc.provided = _scopes(data.get("needed")), _scopes(data.get("provided"))
        if exc.needed:
            exc.args = (msg + " (needed: %s)" % ", ".join(exc.needed),)
    return exc
