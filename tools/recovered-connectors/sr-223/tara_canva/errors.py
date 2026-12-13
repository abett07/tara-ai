"""Exception types. Messages never contain tokens (see redact.py)."""


class CanvaError(Exception):
    code = "canva_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(CanvaError):
    code = "auth_required"


class AccessDenied(CanvaError):
    code = "access_denied"


class NotFound(CanvaError):
    code = "not_found"


class BadRequest(CanvaError):
    code = "bad_request"


class RateLimited(CanvaError):
    code = "rate_limited"


class ServerError(CanvaError):
    code = "server_error"


class TransportError(CanvaError):
    code = "transport_error"


class DisallowedRequest(CanvaError):
    code = "disallowed_request"


class FeatureDisabled(CanvaError):
    code = "feature_disabled"


class WritesDisabled(CanvaError):
    code = "writes_disabled"


class ApprovalRequired(CanvaError):
    code = "approval_required"


class TargetNotAllowed(CanvaError):
    code = "target_not_allowed"


class DraftNotFound(CanvaError):
    code = "draft_not_found"


class DraftStateError(CanvaError):
    code = "draft_state"


class JobFailed(CanvaError):
    code = "job_failed"


class JobTimeout(CanvaError):
    """Polling gave up. The job may still finish on Canva's side; job_id lets the user check it."""
    code = "job_timeout"

    def __init__(self, message, job_id=None):
        CanvaError.__init__(self, message)
        self.job_id = job_id


class ExportError(CanvaError):
    code = "export_error"


class UploadError(CanvaError):
    code = "upload_error"


class OAuthError(CanvaError):
    code = "oauth_error"
