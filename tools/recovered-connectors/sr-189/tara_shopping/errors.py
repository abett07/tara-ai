"""Exception types. Messages never contain secrets or full URLs with query strings."""


class ShoppingError(Exception):
    code = "shopping_error"


class FeatureDisabled(ShoppingError):
    code = "feature_disabled"


class InvalidUrl(ShoppingError):
    code = "invalid_url"


class DomainNotAllowed(ShoppingError):
    code = "domain_not_allowed"


class RobotsDisallowed(ShoppingError):
    code = "robots_disallowed"


class RateLimited(ShoppingError):
    code = "rate_limited"

    def __init__(self, message="rate limited", retry_after=None):
        super().__init__(message)
        self.retry_after = retry_after


class ResponseTooLarge(ShoppingError):
    code = "response_too_large"


class UnsupportedContent(ShoppingError):
    code = "unsupported_content"


class FetchError(ShoppingError):
    code = "fetch_error"

    def __init__(self, message="fetch failed", status=None):
        super().__init__(message)
        self.status = status


class TransportError(ShoppingError):
    code = "transport_error"


class TooManyRedirects(ShoppingError):
    code = "too_many_redirects"


class NoProductData(ShoppingError):
    code = "no_product_data"


class Unsupported(ShoppingError):
    code = "unsupported"


class NotFound(ShoppingError):
    code = "not_found"


class ConfirmationRequired(ShoppingError):
    code = "confirmation_required"
