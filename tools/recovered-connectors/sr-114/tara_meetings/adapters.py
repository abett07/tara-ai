"""Optional adapters. None makes a live call. Zoom / Teams / Google Meet are STUBS for transcript files the user
exported by hand; the format notes are from general knowledge and NOT verified against current exports."""
from .errors import AdapterError, LiveCallsDisabled
from .text import sanitize


class _FileAdapter:
    name = "file"
    source = "file"
    expected = "auto"          # informational only: the real format is detected from the content
    extensions = (".vtt", ".srt", ".txt")

    def fetch_remote(self, *args, **kwargs):
        raise LiveCallsDisabled("%s: fetching transcripts from the service is not implemented (no live calls); "
                                "export the transcript file and import it from an allowed directory" % self.name)


class ZoomTranscript(_FileAdapter):
    """Zoom cloud-recording transcript (.vtt, cues like 'Name: text') or chat-style .txt. Unverified."""
    name, source, expected = "zoom", "zoom-file", "vtt or txt"


class TeamsTranscript(_FileAdapter):
    """Teams transcript download (.vtt with <v Name> voice tags). Unverified."""
    name, source, expected = "teams", "teams-file", "vtt"


class GoogleMeetTranscript(_FileAdapter):
    """Google Meet transcript saved from the Docs export as text ('hh:mm:ss' line then 'Name: text'). Unverified."""
    name, source, expected = "meet", "meet-file", "txt"


ADAPTERS = {a.name: a for a in (ZoomTranscript(), TeamsTranscript(), GoogleMeetTranscript())}


class VoiceAdapter:
    """Wraps a tara_voice VoiceTools/VoicePipeline-like object (duck typed: transcribe_file(path, lang) and
    listen(mode, max_seconds, lang), both returning a dict with a 'transcript' key). tara_voice is NOT imported.
    The microphone can only be turned on by a human through tara_voice; this adapter cannot do it."""
    name = "voice"

    def __init__(self, voice):
        self.voice = voice

    @staticmethod
    def _text(res):
        if not isinstance(res, dict) or not isinstance(res.get("transcript"), str):
            raise AdapterError("voice engine returned no transcript")
        return sanitize(res["transcript"], 200000, keep_newlines=True)

    def transcribe_file(self, path, lang=None):
        try:
            return self._text(self.voice.transcribe_file(path, lang))
        except AdapterError:
            raise
        except Exception as e:
            raise AdapterError("voice transcription failed (%s)" % type(e).__name__)

    def capture(self, max_seconds=None, lang=None):
        try:
            return self._text(self.voice.listen(mode="vad", max_seconds=max_seconds, lang=lang))
        except AdapterError:
            raise
        except Exception as e:
            raise AdapterError("voice capture failed (%s)" % type(e).__name__)
