"""Stub adapters for external booking APIs. They hold NO keys and call NOTHING: every method raises
FeatureDisabled. They document where a real adapter plugs in (an injectable transport + a token provider,
as in the sibling packages) and let the registry/allow-list wiring be exercised without any service."""
from .errors import FeatureDisabled
from .provider import BookingProvider

_MSG = "stub adapter for %s: no API key or transport is configured and nothing was called"


class ExternalApiStub(BookingProvider):
    supports_writes = False

    def __init__(self, name, categories):
        self.name, self.categories = name, tuple(categories)

    def _off(self, *a, **k):
        raise FeatureDisabled(_MSG % self.name)

    search = quote = hold = book = quote_modify = modify = quote_cancel = cancel = _off

    def lookup(self, idempotency_key):
        raise FeatureDisabled(_MSG % self.name)


def stub_adapters():
    """Placeholders for future real adapters (names are examples, not integrations)."""
    return {"hotel_api_stub": ExternalApiStub("hotel_api_stub", ("hotel",)),
            "restaurant_api_stub": ExternalApiStub("restaurant_api_stub", ("restaurant",)),
            "flight_api_stub": ExternalApiStub("flight_api_stub", ("flight",))}
