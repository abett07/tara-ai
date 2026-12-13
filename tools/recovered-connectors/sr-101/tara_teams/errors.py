"""Exception types. Messages never contain tokens or e-mail addresses (see redact.py)."""


class TeamsError(Exception):
    """Base class. code is a stable machine-readable string."""
    code = "teams_error"
    uncertain = False    # True when a write may or may not have executed
    retryable = False    # True when retrying the same call later can succeed (rate limit, 5xx, network)
    request_id = None    # Graph request-id from innerError (a GUID; safe to log and quote to Microsoft support)
    retry_after = None   # seconds, when Graph said how long to wait


class FeatureDisabled(TeamsError):
    code = "feature_disabled"


class WritesDisabled(TeamsError):
    code = "writes_disabled"


class ScopeMissing(TeamsError):
    code = "scope_missing"


class AuthRequired(TeamsError):
    code = "auth_required"


class AccessDenied(TeamsError):
    code = "access_denied"


class NotFound(TeamsError):
    code = "not_found"


class BadRequest(TeamsError):
    code = "bad_request"


class Conflict(TeamsError):
    code = "conflict"


class RateLimited(TeamsError):
    code = "rate_limited"
    retryable = True


class ServerError(TeamsError):
    code = "server_error"
    retryable = True


class TransportError(TeamsError):
    code = "transport_error"
    retryable = True


class DisallowedRequest(TeamsError):
    """Request is not on the endpoint/method/host/parameter allow-list."""
    code = "disallowed_request"


class ResponseTooLarge(TeamsError):
    code = "response_too_large"


class InvalidResponse(TeamsError):
    code = "invalid_response"


class NotAllowed(TeamsError):
    """Team, chat or send target is not on the user's allow-list."""
    code = "not_allowed"


class ApprovalRequired(TeamsError):
    code = "approval_required"


class DraftNotFound(TeamsError):
    code = "draft_not_found"


class DraftStateError(TeamsError):
    """Draft expired, action already done/in progress, or outcome unknown."""
    code = "draft_state"
