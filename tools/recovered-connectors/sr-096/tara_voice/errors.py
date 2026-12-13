"""Error types. Every error has a stable machine-readable code."""


class VoiceError(Exception):
    code = "voice_error"

    def __init__(self, message="", code=None):
        super().__init__(message)
        if code:
            self.code = code


class Disabled(VoiceError):
    code = "disabled"


class MicOff(VoiceError):
    code = "mic_off"


class LimitExceeded(VoiceError):
    code = "limit_exceeded"


class WavError(VoiceError):
    code = "bad_audio"


class EngineError(VoiceError):
    code = "engine_failed"


class PathNotAllowed(VoiceError):
    code = "path_not_allowed"


class ActionNotAllowed(VoiceError):
    code = "action_not_allowed"


class ApprovalRequired(VoiceError):
    code = "approval_required"


class DraftNotFound(VoiceError):
    code = "draft_not_found"


class DraftStateError(VoiceError):
    code = "draft_state"
