import unittest

from tests.helpers import FakeVoice  # noqa: F401
from tara_meetings.adapters import ADAPTERS, GoogleMeetTranscript, TeamsTranscript, VoiceAdapter, ZoomTranscript
from tara_meetings.errors import AdapterError, LiveCallsDisabled


class StubTests(unittest.TestCase):
    def test_registry(self):
        self.assertEqual(sorted(ADAPTERS), ["meet", "teams", "zoom"])
        self.assertEqual([ADAPTERS[k].source for k in ("zoom", "teams", "meet")], ["zoom-file", "teams-file", "meet-file"])

    def test_no_live_calls(self):
        for cls in (ZoomTranscript, TeamsTranscript, GoogleMeetTranscript):
            with self.assertRaises(LiveCallsDisabled):
                cls().fetch_remote("https://example.test/meeting/1", token="x")

    def test_error_code(self):
        try:
            ZoomTranscript().fetch_remote()
        except LiveCallsDisabled as e:
            self.assertEqual(e.code, "live_calls_disabled")


class VoiceAdapterTests(unittest.TestCase):
    def test_transcribe_and_capture(self):
        v = FakeVoice("Alice: hi\x00 there")
        a = VoiceAdapter(v)
        self.assertEqual(a.transcribe_file("/a.wav", "en"), "Alice: hi there")
        self.assertEqual(a.capture(10, "en"), "Alice: hi there")
        self.assertEqual([c[0] for c in v.calls], ["file", "listen"])

    def test_bad_results(self):
        class V:
            def transcribe_file(self, p, l=None):
                return "just a string"

            def listen(self, **kw):
                return {"transcript": 5}
        a = VoiceAdapter(V())
        with self.assertRaises(AdapterError):
            a.transcribe_file("/a.wav")
        with self.assertRaises(AdapterError):
            a.capture()

    def test_engine_exception_message_not_leaked(self):
        a = VoiceAdapter(FakeVoice(fail=OSError("/home/me/secret sk-abcdefghijklmnop1234")))
        with self.assertRaises(AdapterError) as cx:
            a.transcribe_file("/a.wav")
        self.assertEqual(str(cx.exception), "voice transcription failed (OSError)")

    def test_missing_method(self):
        with self.assertRaises(AdapterError):
            VoiceAdapter(object()).capture()

    def test_adapter_has_no_mic_control(self):
        self.assertFalse(any(hasattr(VoiceAdapter, n) for n in ("enable", "mic_on", "grant", "approve")))


if __name__ == "__main__":
    unittest.main()
