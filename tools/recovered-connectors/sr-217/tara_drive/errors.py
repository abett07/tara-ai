"""Exception types. Messages never contain tokens (see redact.py)."""


class DriveError(Exception):
    """Base class for all connector errors."""
    code = "drive_error"


class AuthRequired(DriveError):
    code = "auth_required"


class AccessDenied(DriveError):
    code = "access_denied"


class NotFound(DriveError):
    code = "not_found"


class BadRequest(DriveError):
    code = "bad_request"


class RateLimited(DriveError):
    code = "rate_limited"


class ServerError(DriveError):
    code = "server_error"


class TransportError(DriveError):
    code = "transport_error"


class DisallowedRequest(DriveError):
    """Raised when a request is not on the read-only allow-list."""
    code = "disallowed_request"
