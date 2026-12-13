"""Exception types. Messages never contain keys, tokens, credentials or full URLs with query strings."""


class CloudError(Exception):
    code = "cloud_error"
    uncertain = False       # True: the remote outcome is unknown and the operation must NOT be auto-retried


class FeatureDisabled(CloudError):
    code = "feature_disabled"


class WritesDisabled(CloudError):
    code = "writes_disabled"


class ApprovalRequired(CloudError):
    code = "approval_required"


class DraftNotFound(CloudError):
    code = "draft_not_found"


class DraftStateError(CloudError):
    code = "draft_state"


class InvalidPath(CloudError):
    code = "invalid_path"


class PathNotAllowed(CloudError):
    code = "path_not_allowed"


class LimitExceeded(CloudError):
    code = "limit_exceeded"


class Unsupported(CloudError):
    code = "unsupported"


class BackendError(CloudError):
    code = "backend_error"

    def __init__(self, message="backend error", status=None):
        super().__init__(message)
        self.status = status


class BackendDisabled(BackendError):
    code = "backend_disabled"


class BackendNotAllowed(BackendError):
    code = "backend_not_allowed"


class NotFound(BackendError):
    code = "not_found"


class PreconditionFailed(BackendError):
    code = "precondition_failed"


class RateLimited(BackendError):
    code = "rate_limited"

    def __init__(self, message="rate limited", retry_after=None):
        super().__init__(message, 429)
        self.retry_after = retry_after


class ResponseTooLarge(BackendError):
    code = "response_too_large"


class TransportError(BackendError):
    code = "transport_error"
    uncertain = True


class CipherUnavailable(CloudError):
    code = "cipher_unavailable"


class KeyMaterialError(CloudError):
    code = "key_material"


class IntegrityError(CloudError):
    """Authentication/HMAC/hash failure: the data was corrupted, tampered with, or the key is wrong."""
    code = "integrity_error"


class ManifestError(CloudError):
    code = "manifest_error"


class RollbackDetected(CloudError):
    code = "rollback_detected"


class ChangedDuringSync(CloudError):
    code = "changed_during_sync"


class ConflictError(CloudError):
    code = "conflict"

    def __init__(self, message="conflict", conflicts=None):
        super().__init__(message)
        self.conflicts = list(conflicts or [])
