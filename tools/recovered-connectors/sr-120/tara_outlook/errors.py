"""Exception types. Messages never contain tokens or e-mail addresses (see redact.py)."""


class OutlookError(Exception):
    """Base class. code is a stable machine-readable string."""
    code = "outlook_error"
    uncertain = False    # True when a write may or may not have executed
    retryable = False    # True when retrying the same call later can succeed (rate limit, 5xx, network)
    request_id = None    # Graph request-id from innerError (a GUID; safe to log)
    retry_after = None   # seconds, when Graph said how long to wait


class FeatureDisabled(OutlookError):
    code = "feature_disabled"


class WritesDisabled(OutlookError):
    code = "writes_disabled"


class SendingDisabled(OutlookError):
    """Anything that notifies or e-mails other people needs sending_enabled=True on top of writes_enabled."""
    code = "sending_disabled"


class ScopeMissing(OutlookError):
    code = "scope_missing"


class AuthRequired(OutlookError):
    code = "auth_required"


class AccessDenied(OutlookError):
    code = "access_denied"


class NotFound(OutlookError):
    code = "not_found"


class DeltaResetRequired(NotFound):
    """The delta state is gone or invalid: discard the stored delta link and run a full sync again."""
    code = "delta_reset_required"


class BadRequest(OutlookError):
    code = "bad_request"


class Conflict(OutlookError):
    code = "conflict"


class RateLimited(OutlookError):
    code = "rate_limited"
    retryable = True


class ServerError(OutlookError):
    code = "server_error"
    retryable = True


class TransportError(OutlookError):
    code = "transport_error"
    retryable = True


class DisallowedRequest(OutlookError):
    """Request is not on the endpoint/method/host/parameter allow-list."""
    code = "disallowed_request"


class ResponseTooLarge(OutlookError):
    code = "response_too_large"


class InvalidResponse(OutlookError):
    code = "invalid_response"


class AttachmentRefused(OutlookError):
    """Attachment too large, not a plain file attachment, or downloads are not configured."""
    code = "attachment_refused"


class RecipientNotAllowed(OutlookError):
    """A recipient or attendee is not on the user's allow-list."""
    code = "recipient_not_allowed"


class ApprovalRequired(OutlookError):
    code = "approval_required"


class DraftNotFound(OutlookError):
    code = "draft_not_found"


class DraftStateError(OutlookError):
    """Draft expired, tampered, already applied/in progress, outcome unknown, or the target changed."""
    code = "draft_state"
