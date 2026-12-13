"""Exception types. Messages never contain tokens or secrets (see redact.py)."""


class RcsError(Exception):
    code = "rcs_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(RcsError):
    code = "auth_required"


class AccessDenied(RcsError):
    code = "access_denied"


class NotFound(RcsError):
    code = "not_found"


class BadRequest(RcsError):
    code = "bad_request"


class RateLimited(RcsError):
    code = "rate_limited"


class ServerError(RcsError):
    code = "server_error"


class TransportError(RcsError):
    code = "transport_error"


class DisallowedRequest(RcsError):
    code = "disallowed_request"


class FeatureDisabled(RcsError):
    code = "feature_disabled"


class WritesDisabled(RcsError):
    code = "writes_disabled"


class ApprovalRequired(RcsError):
    code = "approval_required"


class TargetNotAllowed(RcsError):
    code = "target_not_allowed"


class DraftNotFound(RcsError):
    code = "draft_not_found"


class DraftStateError(RcsError):
    code = "draft_state"


class NotOptedIn(RcsError):
    code = "not_opted_in"


class OptedOut(RcsError):
    code = "opted_out"


class NotRcsCapable(RcsError):
    code = "not_rcs_capable"


class PayloadError(RcsError):
    code = "payload_error"


class Unsupported(RcsError):
    code = "unsupported"
