"""SR-179 (ASSUMED SCOPE): read-first, provider-neutral CRM connector for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .config import CrmConfig, DEFAULT_FIELDS, PII_FIELDS, env_token_provider, file_token_provider
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApprovalRequired, AuthRequired, BadRequest, CrmError, DisallowedRequest,
                     DraftNotFound, DraftStateError, FeatureDisabled, NotFound, RateLimited, ServerError,
                     TargetNotAllowed, TransportError, Unsupported, WritesDisabled)
from .hubspot import HubspotHTTP, HubspotProvider, classify, urllib_transport
from .local import SqliteProvider
from .provider import CrmProvider
from .redact import redact
from .registry import build_tool_registry, call_tool
from .tools import CrmTools

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
