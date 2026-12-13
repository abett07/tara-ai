"""T.A.R.A. SR-189 (ASSUMED scope): read-only shopping research. Stdlib only. No purchasing of any kind."""
from .adapters import HtmlProductAdapter, OfficialApiAdapter, SourceAdapter
from .compare import compare_offers
from .config import DEFAULT_UA, ShoppingConfig
from .errors import *  # noqa: F401,F403
from .errors import ShoppingError
from .extract import extract_offers
from .history import PriceHistory
from .http import Fetcher, Page, urllib_transport
from .models import Offer, parse_price
from .registry import build_tool_registry, call_tool
from .summary import build_summary
from .tools import ShoppingTools
from .urls import canonical_url, product_key, validate_url

__version__ = "0.1.0"
