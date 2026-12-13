"""Exception types. Messages never contain secrets, topics, tokens or full URLs."""


class PushError(Exception):
    code = "push_error"


class FeatureDisabled(PushError):
    code = "feature_disabled"


class InvalidNotification(PushError):
    code = "invalid_notification"


class SecretError(PushError):
    code = "secret_error"


class BackendUnavailable(PushError):
    code = "backend_unavailable"


class DraftNotFound(PushError):
    code = "draft_not_found"


class DraftStateError(PushError):
    code = "draft_state"


class ApprovalRequired(PushError):
    code = "approval_required"


class ConfirmationRequired(PushError):
    code = "confirmation_required"


class RateLimited(PushError):
    code = "rate_limited"

    def __init__(self, message="rate limited", retry_after=None):
        super().__init__(message)
        self.retry_after = retry_after


class TransportError(PushError):
    """definitely_not_sent: the request provably never reached the server. retryable: safe to retry."""
    code = "transport_error"
    definitely_not_sent = False
    retryable = False


class ConnectFailed(TransportError):
    code = "connect_failed"
    definitely_not_sent = True
    retryable = True


class TlsFailed(TransportError):
    code = "tls_failed"
    definitely_not_sent = True
    retryable = False


class TimedOut(TransportError):
    code = "timed_out"


class ResponseTooLarge(TransportError):
    code = "response_too_large"
