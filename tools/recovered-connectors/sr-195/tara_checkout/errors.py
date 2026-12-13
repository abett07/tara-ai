"""Exception types. Messages never contain secrets, card data or full URLs with query strings."""


class CheckoutError(Exception):
    code = "checkout_error"


class FeatureDisabled(CheckoutError):
    code = "feature_disabled"


class WritesDisabled(CheckoutError):
    code = "writes_disabled"


class KillSwitchEngaged(CheckoutError):
    code = "kill_switch_engaged"


class InvalidInput(CheckoutError):
    code = "invalid_input"


class CardDataRejected(InvalidInput):
    code = "card_data_rejected"


class MerchantNotAllowed(CheckoutError):
    code = "merchant_not_allowed"


class NotFound(CheckoutError):
    code = "not_found"


class DraftStateError(CheckoutError):
    code = "draft_state"


class DuplicateOrder(CheckoutError):
    code = "duplicate_order"


class ApprovalRequired(CheckoutError):
    code = "approval_required"


class PriceMismatch(CheckoutError):
    code = "price_mismatch"


class LimitExceeded(CheckoutError):
    code = "limit_exceeded"


class PaymentFailed(CheckoutError):
    """Definitively NOT charged (declined, rejected before processing, rate limited)."""
    code = "payment_failed"

    def __init__(self, message="payment failed", retry_after=None):
        super().__init__(message)
        self.retry_after = retry_after


class OutcomeUnknown(CheckoutError):
    """The charge may or may not have happened. Never retried automatically."""
    code = "outcome_unknown"


class NotCharged(Exception):
    """Raised by a PaymentProvider ONLY when it is certain no money moved (4xx validation, decline, 429)."""

    def __init__(self, message="not charged", retry_after=None):
        super().__init__(message)
        self.retry_after = retry_after


class ProviderDeclined(NotCharged):
    pass


class ProviderRateLimited(NotCharged):
    pass
