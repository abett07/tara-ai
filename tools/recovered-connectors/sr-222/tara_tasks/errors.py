"""Exception types. Messages never contain tokens (see redact.py)."""


class TasksError(Exception):
    code = "tasks_error"
    uncertain = False   # True: a write may or may not have happened


class AuthRequired(TasksError):
    code = "auth_required"


class AccessDenied(TasksError):
    code = "access_denied"


class NotFound(TasksError):
    code = "not_found"


class BadRequest(TasksError):
    code = "bad_request"


class RateLimited(TasksError):
    code = "rate_limited"
    retry_after = None   # seconds the provider asked us to wait, when known


class ServerError(TasksError):
    code = "server_error"


class TransportError(TasksError):
    code = "transport_error"


class DisallowedRequest(TasksError):
    code = "disallowed_request"


class FeatureDisabled(TasksError):
    code = "feature_disabled"


class ProviderNotConfigured(TasksError):
    code = "provider_not_configured"


class WritesDisabled(TasksError):
    code = "writes_disabled"


class ApprovalRequired(TasksError):
    code = "approval_required"


class TargetNotAllowed(TasksError):
    code = "target_not_allowed"


class DraftNotFound(TasksError):
    code = "draft_not_found"


class DraftStateError(TasksError):
    code = "draft_state"
