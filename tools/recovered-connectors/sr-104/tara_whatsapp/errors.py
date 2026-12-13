"""Exception types. Messages never contain tokens or secrets (see redact.py)."""


class WhatsAppError(Exception):
    code = "whatsapp_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(WhatsAppError):
    code = "auth_required"


class AccessDenied(WhatsAppError):
    code = "access_denied"


class NotFound(WhatsAppError):
    code = "not_found"


class BadRequest(WhatsAppError):
    code = "bad_request"


class RateLimited(WhatsAppError):
    code = "rate_limited"


class ServerError(WhatsAppError):
    code = "server_error"


class TransportError(WhatsAppError):
    code = "transport_error"


class DisallowedRequest(WhatsAppError):
    code = "disallowed_request"


class FeatureDisabled(WhatsAppError):
    code = "feature_disabled"


class WritesDisabled(WhatsAppError):
    code = "writes_disabled"


class MediaDisabled(WhatsAppError):
    code = "media_disabled"


class ApprovalRequired(WhatsAppError):
    code = "approval_required"


class TargetNotAllowed(WhatsAppError):
    code = "target_not_allowed"


class DraftNotFound(WhatsAppError):
    code = "draft_not_found"


class DraftStateError(WhatsAppError):
    code = "draft_state"


class WindowClosed(WhatsAppError):
    code = "window_closed"


class OptedOut(WhatsAppError):
    code = "opted_out"


class PayloadError(WhatsAppError):
    code = "payload_error"


class Unsupported(WhatsAppError):
    code = "unsupported"
