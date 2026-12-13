"""SR-221 (ASSUMED SCOPE): read-first Notion connector for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .config import NotionConfig, env_token_provider
from .content import blocks_to_text, page_properties, property_value, rich_text
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, DisallowedRequest,
                     DraftNotFound, DraftStateError, FeatureDisabled, NotFound, NotionError, RateLimited,
                     ServerError, TargetNotAllowed, TransportError, WritesDisabled)
from .http import NotionHTTP, classify, normalize_id, urllib_transport
from .redact import redact
from .registry import build_tool_registry, call_tool
from .tools import NotionTools

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
