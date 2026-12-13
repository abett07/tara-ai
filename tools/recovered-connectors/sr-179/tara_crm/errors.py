"""Exception types. Messages never contain tokens (see redact.py)."""


class CrmError(Exception):
    code = "crm_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(CrmError):
    code = "auth_required"


class AccessDenied(CrmError):
    code = "access_denied"


class NotFound(CrmError):
    code = "not_found"


class BadRequest(CrmError):
    code = "bad_request"


class RateLimited(CrmError):
    code = "rate_limited"


class ServerError(CrmError):
    code = "server_error"


class TransportError(CrmError):
    code = "transport_error"


class DisallowedRequest(CrmError):
    code = "disallowed_request"


class FeatureDisabled(CrmError):
    code = "feature_disabled"


class WritesDisabled(CrmError):
    code = "writes_disabled"


class ApprovalRequired(CrmError):
    code = "approval_required"


class TargetNotAllowed(CrmError):
    code = "target_not_allowed"


class DraftNotFound(CrmError):
    code = "draft_not_found"


class DraftStateError(CrmError):
    code = "draft_state"


class Unsupported(CrmError):
    code = "unsupported"
