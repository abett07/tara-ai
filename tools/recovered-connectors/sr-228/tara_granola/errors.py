"""Error types. Every error has a stable machine-readable code."""


class GranolaError(Exception):
    code = "granola_error"

    def __init__(self, message="", code=None):
        super().__init__(message)
        if code:
            self.code = code


class ConfigError(GranolaError):
    code = "config_error"


class Disabled(GranolaError):
    code = "disabled"


class FeatureDisabled(GranolaError):
    code = "feature_disabled"


class ConsentRequired(GranolaError):
    code = "consent_required"


class ParseError(GranolaError):
    code = "parse_error"


class LimitExceeded(GranolaError):
    code = "limit_exceeded"


class PathNotAllowed(GranolaError):
    code = "path_not_allowed"


class NotFound(GranolaError):
    code = "not_found"


class NotAvailable(GranolaError):
    code = "not_available"


class AdapterError(GranolaError):
    code = "adapter_error"


class ApprovalRequired(GranolaError):
    code = "approval_required"


class DraftNotFound(GranolaError):
    code = "draft_not_found"


class DraftStateError(GranolaError):
    code = "draft_state"


class HandoffNotAllowed(GranolaError):
    code = "handoff_not_allowed"


class HandoffFailed(GranolaError):
    code = "handoff_failed"
