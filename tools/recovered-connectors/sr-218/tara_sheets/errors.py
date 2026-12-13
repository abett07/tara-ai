"""Exception types. Messages never contain tokens (see redact.py)."""


class SheetsError(Exception):
    """Base class for connector errors. 'uncertain' = a write may or may not have happened (never auto-retried)."""
    code = "sheets_error"
    uncertain = False

    def __init__(self, message="", uncertain=None):
        super().__init__(message)
        if uncertain is not None:
            self.uncertain = bool(uncertain)


class AuthRequired(SheetsError):
    code = "auth_required"


class AccessDenied(SheetsError):
    code = "access_denied"


class NotFound(SheetsError):
    code = "not_found"


class BadRequest(SheetsError):
    code = "bad_request"


class RateLimited(SheetsError):
    code = "rate_limited"


class ServerError(SheetsError):
    code = "server_error"


class TransportError(SheetsError):
    code = "transport_error"


class DisallowedRequest(SheetsError):
    """A request that is not on the endpoint/method allow-list."""
    code = "disallowed_request"


class FeatureDisabled(SheetsError):
    code = "feature_disabled"


class WritesDisabled(SheetsError):
    code = "writes_disabled"


class NotAllowed(SheetsError):
    """Spreadsheet id is not on the configured allow-list."""
    code = "not_allowed"


class ApprovalRequired(SheetsError):
    code = "approval_required"


class DraftNotFound(SheetsError):
    code = "draft_not_found"


class DraftStateError(SheetsError):
    code = "draft_state"


class ConflictError(SheetsError):
    """The target range changed since the draft was made (stale draft)."""
    code = "conflict"


class A1Error(ValueError):
    """Invalid A1 notation or sheet title."""


class GuardError(ValueError):
    """A cell value was rejected by the formula-injection guard (formula_guard='reject') or is invalid."""
