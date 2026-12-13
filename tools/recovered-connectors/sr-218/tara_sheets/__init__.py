"""SR-218 (ASSUMED scope): Google Sheets connector for T.A.R.A. - read-first, writes only as approved drafts."""
from .a1 import (Range, cell_count, col_to_index, dims, format_a1, index_to_col, parse_a1, quote_sheet,
                 validate_sheet_title)
from .auth import SHEETS_READONLY_SCOPE, SHEETS_SCOPE, EnvTokenProvider, FileTokenProvider
from .config import SheetsConfig
from .drafts import ApprovalGate, Draft, DraftStore
from .errors import (A1Error, AccessDenied, ApprovalRequired, AuthRequired, BadRequest, ConflictError,
                     DisallowedRequest, DraftNotFound, DraftStateError, FeatureDisabled, GuardError, NotAllowed,
                     NotFound, RateLimited, ServerError, SheetsError, TransportError, WritesDisabled)
from .http import RateLimiter, SheetsHTTP, check_request, urllib_transport
from .redact import redact
from .registry import build_tool_registry, call_tool
from .sanitize import guard_cell, guard_rows, is_formula_like
from .tools import SheetsTools, create_sheets_tools

__all__ = [
    "Range", "cell_count", "col_to_index", "dims", "format_a1", "index_to_col", "parse_a1", "quote_sheet",
    "validate_sheet_title", "SHEETS_READONLY_SCOPE", "SHEETS_SCOPE", "EnvTokenProvider", "FileTokenProvider",
    "SheetsConfig", "ApprovalGate", "Draft", "DraftStore", "A1Error", "AccessDenied", "ApprovalRequired",
    "AuthRequired", "BadRequest", "ConflictError", "DisallowedRequest", "DraftNotFound", "DraftStateError",
    "FeatureDisabled", "GuardError", "NotAllowed", "NotFound", "RateLimited", "ServerError", "SheetsError",
    "TransportError", "WritesDisabled", "RateLimiter", "SheetsHTTP", "check_request", "urllib_transport",
    "redact", "build_tool_registry", "call_tool", "guard_cell", "guard_rows", "is_formula_like", "SheetsTools",
    "create_sheets_tools",
]
__version__ = "0.1.0"
