"""Exception types. Messages never contain credentials or e-mail addresses (see redact.py)."""


class AgentMailError(Exception):
    """Base class. code is a stable machine-readable string."""
    code = "agentmail_error"
    uncertain = False    # True when a send may or may not have been accepted by the server
    retryable = False    # True when the same call can succeed later (transient network, local rate limit)
    retry_after = None   # seconds, for local rate limits


class FeatureDisabled(AgentMailError):
    code = "feature_disabled"


class WritesDisabled(AgentMailError):
    code = "writes_disabled"


class ConfigError(AgentMailError):
    code = "config_error"


class TlsRequired(AgentMailError):
    """Plain-text IMAP/SMTP, a failed STARTTLS, or an unverified TLS context: always refused, never downgraded."""
    code = "tls_required"


class AuthRequired(AgentMailError):
    code = "auth_required"


class BadRequest(AgentMailError):
    code = "bad_request"


class NotFound(AgentMailError):
    code = "not_found"


class TransportError(AgentMailError):
    code = "transport_error"
    retryable = True


class ProtocolError(AgentMailError):
    code = "protocol_error"


class DisallowedRequest(AgentMailError):
    """An IMAP command or fetch spec that is not on the read-only allow-list."""
    code = "disallowed_request"


class MessageTooLarge(AgentMailError):
    code = "message_too_large"


class ParseError(AgentMailError):
    code = "parse_error"


class AttachmentRefused(AgentMailError):
    code = "attachment_refused"


class RecipientNotAllowed(AgentMailError):
    """A recipient is not on the allow-list (the list starts empty, so nothing may be sent until you fill it)."""
    code = "recipient_not_allowed"


class AutomatedSenderRefused(AgentMailError):
    """Replying to automated mail (auto-submitted, bulk, list, bounce, no-reply) is refused: no mail loops."""
    code = "automated_sender_refused"


class RateLimited(AgentMailError):
    """A LOCAL limit (poll interval or send quota). There is no remote 429 in IMAP/SMTP."""
    code = "rate_limited"
    retryable = True


class SendRefused(AgentMailError):
    """The server definitely did not accept the message (certain failure; needs a NEW approval to try again)."""
    code = "send_refused"


class ApprovalRequired(AgentMailError):
    code = "approval_required"


class DraftNotFound(AgentMailError):
    code = "draft_not_found"


class DraftStateError(AgentMailError):
    """Draft expired, tampered, already applied/in progress, or outcome unknown."""
    code = "draft_state"


class StoreError(AgentMailError):
    code = "store_error"
