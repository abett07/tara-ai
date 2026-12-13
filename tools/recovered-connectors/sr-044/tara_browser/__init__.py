"""SR-044 (ASSUMED SCOPE): real-browser automation for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .cdp import ALLOWED_METHODS, CDPClient, CDPDriver, Driver
from .config import BrowserConfig
from .drafts import ApprovalGate, DraftStore
from .errors import (ApprovalRequired, BrowserError, CDPError, CDPTimeout, DomainNotAllowed, DraftNotFound,
                     DraftStateError, ElementNotFound, EvalError, FeatureDisabled, InvalidUrl, LauncherError,
                     MethodNotAllowed, NavigationError, PrivateHostBlocked, RateLimited, RefusedAction,
                     SensitiveField, StaleElement, TabNotFound, TabOffAllowList, TooLarge, TooManyTabs,
                     WebSocketError, WritesDisabled)
from .fields import classify_field, classify_form, text_is_sensitive
from .launcher import BrowserLauncher
from .ops import PageOps
from .playwright_driver import PlaywrightDriver
from .redact import redact
from .registry import build_tool_registry, call_tool
from .session import BrowserSession, launch
from .tools import BrowserTools
from .urls import check_url, host_allowed
from .ws import WebSocketClient

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
