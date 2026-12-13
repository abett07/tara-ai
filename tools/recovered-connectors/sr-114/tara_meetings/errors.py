"""Error types. Every error has a stable machine-readable code."""


class MeetingsError(Exception):
    code = "meetings_error"

    def __init__(self, message="", code=None):
        super().__init__(message)
        if code:
            self.code = code


class Disabled(MeetingsError):
    code = "disabled"


class ConsentRequired(MeetingsError):
    code = "consent_required"


class ParseError(MeetingsError):
    code = "parse_error"


class LimitExceeded(MeetingsError):
    code = "limit_exceeded"


class PathNotAllowed(MeetingsError):
    code = "path_not_allowed"


class NotFound(MeetingsError):
    code = "not_found"


class ApprovalRequired(MeetingsError):
    code = "approval_required"


class DraftNotFound(MeetingsError):
    code = "draft_not_found"


class DraftStateError(MeetingsError):
    code = "draft_state"


class ShareNotAllowed(MeetingsError):
    code = "share_not_allowed"


class ShareFailed(MeetingsError):
    code = "share_failed"


class AdapterError(MeetingsError):
    code = "adapter_error"


class LiveCallsDisabled(MeetingsError):
    code = "live_calls_disabled"


class SummarizerError(MeetingsError):
    code = "summarizer_error"
