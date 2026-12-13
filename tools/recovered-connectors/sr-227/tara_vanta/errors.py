"""Exception types. Messages never contain tokens, client secrets or e-mail addresses (see redact.py)."""


class VantaError(Exception):
    """Base class. code is a stable machine-readable string."""
    code = "vanta_error"
    uncertain = False    # True when a write may or may not have executed
    retryable = False    # True when retrying the same call later can succeed (rate limit, 5xx, network)
    request_id = None
    retry_after = None   # seconds, when Vanta said how long to wait


class FeatureDisabled(VantaError):
    code = "feature_disabled"


class WritesDisabled(VantaError):
    code = "writes_disabled"


class ScopeMissing(VantaError):
    code = "scope_missing"


class AuthRequired(VantaError):
    code = "auth_required"


class AccessDenied(VantaError):
    code = "access_denied"


class NotFound(VantaError):
    code = "not_found"


class BadRequest(VantaError):
    code = "bad_request"


class Conflict(VantaError):
    code = "conflict"


class RateLimited(VantaError):
    code = "rate_limited"
    retryable = True


class ServerError(VantaError):
    code = "server_error"
    retryable = True


class TransportError(VantaError):
    code = "transport_error"
    retryable = True


class DisallowedRequest(VantaError):
    """Request is not on the endpoint/method/host/parameter allow-list."""
    code = "disallowed_request"


class ResponseTooLarge(VantaError):
    code = "response_too_large"


class InvalidResponse(VantaError):
    code = "invalid_response"


class UploadRefused(VantaError):
    """Evidence file is outside the allow-listed directories, too large, a wrong type, a link, or changed."""
    code = "upload_refused"


class ApprovalRequired(VantaError):
    code = "approval_required"


class DraftNotFound(VantaError):
    code = "draft_not_found"


class DraftStateError(VantaError):
    """Draft expired, tampered, already applied/in progress, outcome unknown, or the file changed."""
    code = "draft_state"
