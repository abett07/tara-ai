"""Provider and payment interfaces. Adapters return RAW dicts; tools validate/clean them (model.py).
Adapters must be idempotent per idempotency_key and must raise BookingError subclasses: errors with
uncertain=True mean "the write may have happened" and are NEVER retried automatically."""
from .errors import Unsupported


class BookingProvider:
    name = "base"
    categories = ()        # e.g. ("appointment", "restaurant", "hotel")
    supports_writes = False

    def search(self, category, start, end, query, party_size, limit):
        """-> list of offer dicts (see model.Offer.from_dict). Read-only."""
        raise Unsupported("search not supported")

    def quote(self, offer_id, party_size):
        """-> ONE offer dict with the CURRENT price/policy; raise Unavailable if gone. Read-only."""
        raise Unsupported("quote not supported")

    def hold(self, offer, idempotency_key, party_size):
        """-> {"hold_ref": str, "expires": iso8601}. Zero-cost reservation."""
        raise Unsupported("hold not supported")

    def book(self, offer, idempotency_key, party_size, payment_ref=None, hold_ref=None):
        """-> {"provider_ref": str, "status": "confirmed"|"requested"}."""
        raise Unsupported("book not supported")

    def quote_modify(self, booking, new_offer_id):
        """-> {"offer": offer dict, "charge_minor": int, "refund_minor": int}. Read-only."""
        raise Unsupported("modify not supported")

    def modify(self, booking, new_offer, idempotency_key, payment_ref=None):
        """-> {"provider_ref": str, "status": ...}."""
        raise Unsupported("modify not supported")

    def quote_cancel(self, booking):
        """-> {"fee_minor": int, "refund_minor": int, "forfeited_minor": int}. Read-only."""
        raise Unsupported("cancel not supported")

    def cancel(self, booking, idempotency_key):
        """-> {"status": "cancelled"}."""
        raise Unsupported("cancel not supported")

    def lookup(self, idempotency_key):
        """-> (result dict or None, authoritative: bool). Read-only; used to resolve an unknown outcome."""
        return None, False


class PaymentComponent:
    """Separate checkout/payment component. This package NEVER sees, stores or logs card data: it passes an
    opaque method_ref (e.g. "pm_abc123" owned by the payment component) and gets an opaque auth_ref back."""

    def authorize(self, amount_minor, currency, reference, idempotency_key, method_ref):
        """-> {"status": "authorized"|"declined"|"unknown", "auth_ref": str}."""
        raise Unsupported("no payment component")

    def void(self, auth_ref, idempotency_key):
        raise Unsupported("no payment component")
