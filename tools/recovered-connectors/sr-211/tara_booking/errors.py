"""Exception types. Messages never contain tokens or card data (see redact.py)."""


class BookingError(Exception):
    code = "booking_error"
    uncertain = False   # True: a write may or may not have happened at the provider

    def __init__(self, message="", retry_after=None, details=None):
        super().__init__(message)
        self.retry_after = retry_after
        self.details = details or {}


class AuthRequired(BookingError):
    code = "auth_required"


class AccessDenied(BookingError):
    code = "access_denied"


class NotFound(BookingError):
    code = "not_found"


class BadRequest(BookingError):
    code = "bad_request"


class RateLimited(BookingError):
    code = "rate_limited"


class ServerError(BookingError):
    code = "server_error"
    uncertain = True


class TransportError(BookingError):
    code = "transport_error"
    uncertain = True


class Unavailable(BookingError):
    code = "unavailable"


class InvalidOffer(BookingError):
    code = "invalid_offer"


class PriceChanged(BookingError):
    code = "price_changed"


class CapExceeded(BookingError):
    code = "cap_exceeded"


class CardDataRejected(BookingError):
    code = "card_data_rejected"


class PaymentRequired(BookingError):
    code = "payment_required"


class PaymentDeclined(BookingError):
    code = "payment_declined"


class OutcomeUnknown(BookingError):
    code = "outcome_unknown"
    uncertain = True


class DuplicateBooking(BookingError):
    code = "duplicate_booking"


class FeatureDisabled(BookingError):
    code = "feature_disabled"


class WritesDisabled(BookingError):
    code = "writes_disabled"


class ApprovalRequired(BookingError):
    code = "approval_required"


class TargetNotAllowed(BookingError):
    code = "target_not_allowed"


class DraftNotFound(BookingError):
    code = "draft_not_found"


class DraftStateError(BookingError):
    code = "draft_state"


class Unsupported(BookingError):
    code = "unsupported"
