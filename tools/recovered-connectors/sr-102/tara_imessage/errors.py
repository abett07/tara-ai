"""Exception types. Messages never contain tokens, secrets or message bodies (see redact.py)."""


class IMessageError(Exception):
    code = "imessage_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(IMessageError):
    code = "auth_required"


class AccessDenied(IMessageError):
    code = "access_denied"


class NotFound(IMessageError):
    code = "not_found"


class BadRequest(IMessageError):
    code = "bad_request"


class RateLimited(IMessageError):
    code = "rate_limited"


class ServerError(IMessageError):
    code = "server_error"


class TransportError(IMessageError):
    code = "transport_error"


class DisallowedRequest(IMessageError):
    code = "disallowed_request"


class FeatureDisabled(IMessageError):
    code = "feature_disabled"


class WritesDisabled(IMessageError):
    code = "writes_disabled"


class ApprovalRequired(IMessageError):
    code = "approval_required"


class TargetNotAllowed(IMessageError):
    code = "target_not_allowed"


class DraftNotFound(IMessageError):
    code = "draft_not_found"


class DraftStateError(IMessageError):
    code = "draft_state"


class PayloadError(IMessageError):
    code = "payload_error"


class Unsupported(IMessageError):
    code = "unsupported"


class DbError(IMessageError):
    code = "db_error"


class ScriptError(IMessageError):
    code = "script_error"


class ReplayError(IMessageError):
    code = "replay"
