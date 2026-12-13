"""Exception types. Messages never contain tokens, download/share URLs or e-mail addresses (see redact.py)."""


class OneDriveError(Exception):
    """Base class. code is a stable machine-readable string."""
    code = "onedrive_error"
    uncertain = False    # True when a write may or may not have executed
    retryable = False    # True when retrying the same call later can succeed (rate limit, 5xx, network)
    request_id = None    # Graph request-id from innerError (a GUID; safe to quote to Microsoft support)
    retry_after = None   # seconds, when Graph said how long to wait


class FeatureDisabled(OneDriveError):
    code = "feature_disabled"


class WritesDisabled(OneDriveError):
    code = "writes_disabled"


class ScopeMissing(OneDriveError):
    code = "scope_missing"


class AuthRequired(OneDriveError):
    code = "auth_required"


class AccessDenied(OneDriveError):
    code = "access_denied"


class NotFound(OneDriveError):
    code = "not_found"


class BadRequest(OneDriveError):
    code = "bad_request"


class Conflict(OneDriveError):
    """409 (name exists, locked) or 412 (eTag changed). The write did NOT execute."""
    code = "conflict"


class ResyncRequired(OneDriveError):
    """410 Gone on a delta call: the stored token is no longer valid. Local delta state was cleared."""
    code = "resync_required"


class RateLimited(OneDriveError):
    code = "rate_limited"
    retryable = True


class ServerError(OneDriveError):
    code = "server_error"
    retryable = True


class TransportError(OneDriveError):
    code = "transport_error"
    retryable = True


class DisallowedRequest(OneDriveError):
    """Request is not on the endpoint/method/host/parameter allow-list."""
    code = "disallowed_request"


class ResponseTooLarge(OneDriveError):
    code = "response_too_large"


class InvalidResponse(OneDriveError):
    code = "invalid_response"


class NotAllowed(OneDriveError):
    """Drive, link scope or local path is not on the user's allow-list."""
    code = "not_allowed"


class LocalPathError(OneDriveError):
    """Local download/upload path refused (outside the allowed directory, symlink, special file, secret-looking)."""
    code = "local_path"


class DownloadRefused(OneDriveError):
    """Download refused: too big, folder, wrong host, or not enabled."""
    code = "download_refused"


class ApprovalRequired(OneDriveError):
    code = "approval_required"


class DraftNotFound(OneDriveError):
    code = "draft_not_found"


class DraftStateError(OneDriveError):
    """Draft expired, action already done/in progress, content changed, or outcome unknown."""
    code = "draft_state"
