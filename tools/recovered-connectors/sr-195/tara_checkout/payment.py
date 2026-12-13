"""PaymentProvider interface. The package NEVER sees, stores or logs card numbers/CVV: a provider is handed an opaque
payment_ref (a token label such as "pm_default") that the provider adapter resolves ITSELF from its own secure store.
The PaymentProvider contract:
  charge(request) -> PaymentResult
    * return status "succeeded" (with provider_ref), "declined", or "unknown";
    * raise NotCharged (or ProviderDeclined / ProviderRateLimited) ONLY when certain that no money moved;
    * any other exception, timeout or malformed result is treated as UNKNOWN and is never retried automatically.
  The provider must honour request.idempotency_key (same key => same single charge)."""
import threading

from .errors import ProviderDeclined, ProviderRateLimited

STATUSES = ("succeeded", "declined", "unknown")


class PaymentRequest:
    __slots__ = ("order_id", "idempotency_key", "amount", "currency", "merchant", "payment_ref", "description")

    def __init__(self, order_id, idempotency_key, amount, currency, merchant, payment_ref, description):
        self.order_id, self.idempotency_key, self.amount, self.currency = order_id, idempotency_key, amount, currency
        self.merchant, self.payment_ref, self.description = merchant, payment_ref, description

    def to_dict(self):
        return {f: str(getattr(self, f)) for f in self.__slots__}


class PaymentResult:
    def __init__(self, status, provider_ref=None, message=None):
        self.status, self.provider_ref, self.message = status, provider_ref, message


class PaymentProvider:
    name = "abstract"

    def charge(self, request):
        raise NotImplementedError("inject a real PaymentProvider; none ships with this package")


class MockPaymentProvider(PaymentProvider):
    """Test double. script: list of outcomes consumed in order (last repeats; default "succeeded"):
    "succeeded" | "declined" | "unknown" | "timeout" | "rate_limited" | "error" | "malformed" | "raise_declined" | callable(req)."""
    name = "mock"

    def __init__(self, script=None):
        self.script, self.calls, self.charges, self._seen = list(script or ["succeeded"]), [], 0, {}
        self.lock = threading.Lock()

    def charge(self, request):
        with self.lock:
            self.calls.append(request.to_dict())
            if request.idempotency_key in self._seen:           # like a real processor: same key, same single charge
                return self._seen[request.idempotency_key]
            step = self.script.pop(0) if len(self.script) > 1 else self.script[0]
            if callable(step):
                step = step(request)
            if step == "timeout":
                raise TimeoutError("mock timeout after sending")
            if step == "error":
                raise RuntimeError("mock connection reset")
            if step == "rate_limited":
                raise ProviderRateLimited("mock 429", retry_after=30)
            if step == "raise_declined":
                raise ProviderDeclined("mock decline")
            if step == "malformed":
                return {"status": "succeeded"}
            if step == "declined":
                res = PaymentResult("declined", None, "mock declined")
            elif step == "unknown":
                res = PaymentResult("unknown", None, "mock pending")
            else:
                self.charges += 1
                res = PaymentResult("succeeded", "mock_%s" % request.idempotency_key[-8:], "ok")
            self._seen[request.idempotency_key] = res
            return res
