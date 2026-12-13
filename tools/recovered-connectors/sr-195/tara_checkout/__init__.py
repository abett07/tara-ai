"""T.A.R.A. SR-195 (ASSUMED scope): approval-gated checkout/purchase gate. Stdlib only. Off by default.
No network code and no card data anywhere: payment goes through an injected PaymentProvider."""
import logging as _logging

from .approval import ApprovalGate
from .config import CheckoutConfig
from .errors import *  # noqa: F401,F403
from .errors import CheckoutError, NotCharged, ProviderDeclined, ProviderRateLimited
from .killswitch import KillSwitch
from .models import LineItem, Order, build_order
from .payment import MockPaymentProvider, PaymentProvider, PaymentRequest, PaymentResult
from .redact import contains_card_data, install_log_redaction, redact
from .registry import build_tool_registry, call_tool
from .service import CheckoutService
from .store import OrderStore
from .tools import CheckoutTools
from .verify import Observation, ShoppingPriceVerifier, verify_order

_logging.getLogger("tara_checkout").addHandler(_logging.NullHandler())      # library: stay silent unless the app opts in
__version__ = "0.1.0"
