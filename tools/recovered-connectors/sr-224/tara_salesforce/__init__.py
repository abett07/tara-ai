"""SR-224 (ASSUMED SCOPE): read-first Salesforce REST connector for T.A.R.A. Opt-in, stdlib only, no telemetry."""
from .config import (DEFAULT_FIELDS, OBJECT_TYPES, PII_FIELDS, SalesforceConfig, check_secret_file, env_token_provider,
                     file_token_provider, valid_id, validate_instance_url)
from .crm_compat import CrmCompatProvider
from .drafts import ApprovalGate, DraftStore
from .errors import (AccessDenied, ApiLimitReached, ApprovalRequired, AuthRequired, BadRequest, Conflict,
                     DisallowedRequest, DraftNotFound, DraftStateError, FeatureDisabled, InvalidQuery, NotFound,
                     OAuthError, RateLimited, ServerError, SfError, TargetNotAllowed, TransportError, Unsupported,
                     WritesDisabled)
from .http import SalesforceHTTP, classify, urllib_transport
from .oauth import (AuthRequest, FileRefreshTokenStore, OAuthClient, OAuthTokenProvider, TokenSet, generate_pkce)
from .provider import SalesforceProvider
from .redact import redact
from .registry import build_tool_registry, call_tool
from .soql import SoqlBuilder, bind, build_sosl, literal, quote_string
from .tools import SalesforceTools

__all__ = [n for n in dir() if not n.startswith("_")]
__version__ = "0.1.0"
