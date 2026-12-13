"""Exception types. Messages never contain tokens (see redact.py)."""


class BoxError(Exception):
    """Base class for all connector errors."""
    code = "box_error"


class AuthRequired(BoxError):
    code = "auth_required"


class AccessDenied(BoxError):
    code = "access_denied"


class NotFound(BoxError):
    code = "not_found"


class BadRequest(BoxError):
    code = "bad_request"


class Conflict(BoxError):
    """HTTP 409, e.g. item_name_in_use. Never auto-renamed or overwritten."""
    code = "conflict"


class PreconditionFailed(BoxError):
    """HTTP 412: the If-Match etag no longer matches (item changed since the draft)."""
    code = "precondition_failed"


class RateLimited(BoxError):
    code = "rate_limited"

    def __init__(self, msg, retry_after=None):
        super().__init__(msg)
        self.retry_after = retry_after


class ServerError(BoxError):
    code = "server_error"


class TransportError(BoxError):
    code = "transport_error"


class NotReady(BoxError):
    code = "not_ready"


class DisallowedRequest(BoxError):
    """The request is not on the endpoint allow-list."""
    code = "disallowed_request"


class NotEnabled(BoxError):
    code = "not_enabled"


class WritesDisabled(BoxError):
    code = "writes_disabled"


class OutOfScope(BoxError):
    """The item is outside the allow-listed folders."""
    code = "out_of_scope"


class TooLarge(BoxError):
    code = "too_large"


class UncertainWrite(BoxError):
    """A write may or may not have been applied. NEVER auto-retried."""
    code = "uncertain_write"


class DraftNotFound(BoxError):
    code = "draft_not_found"


class DraftStateError(BoxError):
    code = "draft_state"


class ApprovalDenied(BoxError):
    code = "approval_denied"
