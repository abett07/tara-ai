"""Exception types. Messages never contain tokens (see redact.py)."""


class SfError(Exception):
    code = "salesforce_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(SfError):
    code = "auth_required"


class OAuthError(SfError):
    code = "oauth_error"


class AccessDenied(SfError):
    code = "access_denied"


class NotFound(SfError):
    code = "not_found"


class BadRequest(SfError):
    code = "bad_request"


class InvalidQuery(SfError):
    code = "invalid_query"


class RateLimited(SfError):
    code = "rate_limited"


class ApiLimitReached(SfError):
    code = "api_limit_reached"


class ServerError(SfError):
    code = "server_error"


class TransportError(SfError):
    code = "transport_error"


class DisallowedRequest(SfError):
    code = "disallowed_request"


class FeatureDisabled(SfError):
    code = "feature_disabled"


class WritesDisabled(SfError):
    code = "writes_disabled"


class ApprovalRequired(SfError):
    code = "approval_required"


class TargetNotAllowed(SfError):
    code = "target_not_allowed"


class DraftNotFound(SfError):
    code = "draft_not_found"


class DraftStateError(SfError):
    code = "draft_state"


class Conflict(SfError):
    code = "conflict"


class Unsupported(SfError):
    code = "unsupported"
