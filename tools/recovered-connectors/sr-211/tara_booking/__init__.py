"""SR-211 (ASSUMED SCOPE): approval-gated booking assistant for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .calendar import calendar_event_draft
from .config import BookingConfig
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, BookingError, CapExceeded,
                     CardDataRejected, DraftNotFound, DraftStateError, DuplicateBooking, FeatureDisabled,
                     InvalidOffer, NotFound, OutcomeUnknown, PaymentDeclined, PaymentRequired, PriceChanged,
                     RateLimited, ServerError, TargetNotAllowed, TransportError, Unavailable, Unsupported,
                     WritesDisabled)
from .ics import FreeBusy
from .ledger import Ledger
from .local import LocalRequestsProvider
from .model import CancellationPolicy, Offer
from .provider import BookingProvider, PaymentComponent
from .redact import redact
from .registry import build_tool_registry, call_tool
from .stubs import ExternalApiStub, stub_adapters
from .tools import BookingTools

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
