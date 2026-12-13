"""Exception types. Messages never contain tokens (see redact.py)."""


class NotionError(Exception):
    code = "notion_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(NotionError):
    code = "auth_required"


class AccessDenied(NotionError):
    code = "access_denied"


class NotFound(NotionError):
    code = "not_found"


class BadRequest(NotionError):
    code = "bad_request"


class RateLimited(NotionError):
    code = "rate_limited"


class ServerError(NotionError):
    code = "server_error"


class TransportError(NotionError):
    code = "transport_error"


class DisallowedRequest(NotionError):
    code = "disallowed_request"


class FeatureDisabled(NotionError):
    code = "feature_disabled"


class WritesDisabled(NotionError):
    code = "writes_disabled"


class ApprovalRequired(NotionError):
    code = "approval_required"


class TargetNotAllowed(NotionError):
    code = "target_not_allowed"


class DraftNotFound(NotionError):
    code = "draft_not_found"


class DraftStateError(NotionError):
    code = "draft_state"
