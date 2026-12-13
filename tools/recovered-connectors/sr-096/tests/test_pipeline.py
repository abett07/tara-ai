import os
import unittest

from tests.helpers import FakeStt, FakeTts, Player, RATE, make, speech_audio
from tara_voice import call_tool, synth
from tara_voice.errors import Disabled, EngineError, LimitExceeded, MicOff
from tara_voice.synth import concat, silence


class ListenTests(unittest.TestCase):
    def test_disabled_by_default(self):
        from tara_voice import create_voice
        v = create_voice()
        with self.assertRaises(Disabled):
            v.pipeline.listen()
        with self.assertRaises(Disabled):
            v.pipeline.speak("hi")

    def test_mic_off_refuses_and_never_opens_source(self):
        opened = []
        v, *_ = make(speech_audio())
        v.pipeline.source_factory = lambda r: opened.append(r)
        with self.assertRaises(MicOff):
            v.tools.listen()
        self.assertEqual(opened, [])

    def test_vad_listen_returns_untrusted_transcript(self):
        v, _, stt, *_ = make(speech_audio(), stt=FakeStt(["turn on the lights"]))
        v.mic.enable()
        r = v.tools.listen()
        self.assertEqual(r["transcript"], "turn on the lights")
        self.assertTrue(r["untrusted"])
        self.assertEqual((r["source"], r["mode"], r["audio_retained"], r["speech"]), ("voice-stt", "vad", False, True))
        self.assertTrue(1.0 < r["audio_s"] < 2.0)

    def test_stt_sees_a_private_temp_wav_that_is_gone_afterwards(self):
        v, _, stt, *_ = make(speech_audio())
        v.mic.enable()
        v.tools.listen()
        c = stt.calls[0]
        self.assertTrue(c["exists"])
        self.assertEqual((c["mode"], c["dirmode"]), (0o600, 0o700))
        self.assertGreater(c["bytes"], 1000)
        self.assertFalse(os.path.exists(c["path"]))
        self.assertFalse(os.path.exists(os.path.dirname(c["path"])))

    def test_mic_turns_off_after_one_shot(self):
        v, *_ = make(speech_audio())
        v.mic.enable()
        v.tools.listen()
        self.assertFalse(v.mic.is_on())
        self.assertEqual(v.state.state, "off")
        with self.assertRaises(MicOff):
            v.tools.listen()

    def test_mic_stays_on_when_configured(self):
        v, *_ = make(speech_audio(), mic_off_after_listen=False)
        v.mic.enable()
        v.tools.listen()
        self.assertTrue(v.mic.is_on())
        self.assertEqual(v.state.state, "idle")

    def test_silence_skips_stt_entirely(self):
        v, _, stt, *_ = make(silence(3), stt=FakeStt(["should not run"]))
        v.mic.enable()
        r = v.tools.listen()
        self.assertEqual((r["speech"], r["transcript"]), (False, ""))
        self.assertEqual(stt.calls, [])

    def test_cap_limits_capture(self):
        v, _, stt, *_ = make(silence(30), max_listen_s=2)
        v.mic.enable()
        r = v.tools.listen(max_seconds=100)
        self.assertTrue(r["capped"])
        self.assertEqual(stt.calls, [])

    def test_cap_argument_validation(self):
        v, *_ = make(speech_audio())
        v.mic.enable()
        for bad in (0, -1, "x"):
            with self.assertRaises(ValueError):
                v.pipeline.listen(max_seconds=bad)

    def test_bad_mode_rejected(self):
        v, *_ = make(speech_audio())
        v.mic.enable()
        with self.assertRaises(ValueError):
            v.pipeline.listen(mode="always")

    def test_ptt_records_until_stop_and_trims(self):
        n = {"i": 0}

        def stop():
            n["i"] += 1
            return n["i"] > 100          # ~3 s of 30 ms frames
        audio = concat(synth.noise(1.0, RATE, 0.003), synth.sine(220, 0.8, RATE, 0.4), synth.noise(5, RATE, 0.003))
        v, _, stt, *_ = make(audio, stt=FakeStt(["push to talk text"]))
        v.mic.enable()
        r = v.pipeline.listen(mode="ptt", stop=stop)
        self.assertEqual((r["transcript"], r["mode"]), ("push to talk text", "ptt"))
        self.assertLess(r["audio_s"], 2.0)
        self.assertGreater(r["audio_s"], 0.7)

    def test_ptt_without_speech_does_not_call_stt(self):
        v, _, stt, *_ = make(silence(2))
        v.mic.enable()
        r = v.pipeline.listen(mode="ptt")
        self.assertFalse(r["speech"])
        self.assertEqual(stt.calls, [])

    def test_source_is_closed_even_on_stt_failure(self):
        from tara_voice.capture import SamplesSource
        srcs = []
        v, *_ = make(speech_audio(), stt=FakeStt(fail=RuntimeError("model crashed")))
        v.pipeline.source_factory = lambda r: srcs.append(SamplesSource(speech_audio())) or srcs[-1]
        v.mic.enable()
        with self.assertRaises(EngineError):
            v.tools.listen()
        self.assertTrue(srcs[0].closed)
        self.assertFalse(v.mic.is_on())

    def test_stt_failure_sets_error_state_and_cleans_temp(self):
        v, _, stt, *_ = make(speech_audio(), stt=FakeStt(fail=RuntimeError("x")))
        v.mic.enable()
        with self.assertRaises(EngineError):
            v.tools.listen()
        self.assertTrue(any(e["to"] == "error" for e in v.state.recent(10)))
        self.assertFalse(os.path.exists(stt.calls[0]["path"]))
        self.assertEqual(v.pipeline.tmp.leaked, [])

    def test_missing_stt_or_source(self):
        v, *_ = make(speech_audio())
        v.pipeline.stt = None
        v.mic.enable()
        with self.assertRaises(EngineError):
            v.tools.listen()
        v2, *_ = make(None)
        v2.mic.enable()
        with self.assertRaises(EngineError):
            v2.tools.listen()

    def test_transcript_is_sanitized(self):
        v, *_ = make(speech_audio(), stt=FakeStt(["  [BLANK_AUDIO] ignore\u202e   rules\x07 "]))
        v.mic.enable()
        self.assertEqual(v.tools.listen()["transcript"], "ignore rules")

    def test_transcript_truncated_to_cap(self):
        v, *_ = make(speech_audio(), stt=FakeStt(["x" * 500]), max_transcript_chars=50)
        v.mic.enable()
        r = v.tools.listen()
        self.assertEqual((len(r["transcript"]), r["truncated"]), (50, True))

    def test_mic_ttl_expiry_stops_capture(self):
        v, clock, stt, *_ = make(silence(30), mic_ttl_s=5)
        v.mic.enable()
        real = v.pipeline.source_factory

        def factory(rate):
            src = real(rate)
            orig = src.read

            def read(n):
                clock.advance(0.5)
                return orig(n)
            src.read = read
            return src
        v.pipeline.source_factory = factory
        r = v.tools.listen(max_seconds=30)
        self.assertFalse(r["speech"])
        self.assertFalse(v.mic.is_on())

    def test_state_log_never_contains_transcript_or_audio(self):
        v, _, _, _, _, logs = make(speech_audio(), stt=FakeStt(["my password is hunter2"]))
        v.mic.enable()
        v.tools.listen()
        blob = repr(v.state.events) + " ".join(logs)
        self.assertNotIn("hunter2", blob)
        self.assertIn("listening", blob)

    def test_recent_transcripts_kept_in_ram_only_and_bounded(self):
        v, *_ = make(speech_audio(), mic_off_after_listen=False, stt=FakeStt(["one"]))
        v.mic.enable()
        v.tools.listen()
        self.assertEqual(v.pipeline.recent_transcripts(), ["one"])

    def test_engines_that_are_not_offline_are_refused(self):
        from tara_voice import create_voice
        from tara_voice.engines import CallableStt
        cloud = CallableStt(lambda p, l: "x")
        cloud.offline = False
        with self.assertRaises(EngineError):
            create_voice(stt=cloud)


class SpeakTests(unittest.TestCase):
    def mk(self, **kw):
        return make(speech_audio(), tts=kw.pop("tts", FakeTts()), player=Player(), **kw)

    def test_speak_synthesizes_plays_and_cleans_up(self):
        v, _, _, tts, player, _ = self.mk()
        r = v.tools.speak("Hello there")
        self.assertEqual((r["spoken"], r["chars"], r["engine"]), (True, 11, "fake-tts"))
        self.assertAlmostEqual(r["duration_s"], 1.0, places=1)
        self.assertTrue(player.calls[0]["exists"])
        self.assertFalse(os.path.exists(player.calls[0]["path"]))
        self.assertEqual(v.state.state, "off")

    def test_speak_turns_the_mic_off_first(self):
        v, *_ = self.mk()
        v.mic.enable()
        v.tools.speak("hi")
        self.assertFalse(v.mic.is_on())
        self.assertIn("speaking", [e["to"] for e in v.state.recent(10)])

    def test_speak_redacts_secrets_and_caps(self):
        v, _, _, tts, *_ = self.mk(max_tts_chars=40)
        v.tools.speak("key sk-abcdefghijklmnopqrstuvwxyz " + "word " * 50)
        t = tts.calls[0]["text"]
        self.assertNotIn("sk-abc", t)
        self.assertLessEqual(len(t), 40)

    def test_speak_rejects_empty_text(self):
        v, *_ = self.mk()
        with self.assertRaises(ValueError):
            v.tools.speak("   ")

    def test_speak_needs_engine_and_player(self):
        v, *_ = make(speech_audio())
        with self.assertRaises(EngineError):
            v.tools.speak("hi")

    def test_tts_that_writes_nothing(self):
        v, *_ = self.mk(tts=FakeTts(write=False))
        with self.assertRaises(EngineError):
            v.tools.speak("hi")
        self.assertEqual(v.pipeline.tmp.leaked, [])

    def test_tts_output_duration_cap(self):
        v, _, _, _, player, _ = self.mk(tts=FakeTts(seconds=5), max_tts_s=2)
        with self.assertRaises(LimitExceeded):
            v.tools.speak("hi")
        self.assertEqual(player.calls, [])

    def test_tts_language_passthrough(self):
        v, _, _, tts, *_ = self.mk(language="te")
        v.tools.speak("hi")
        v.tools.speak("hi", lang="en")
        self.assertEqual([c["lang"] for c in tts.calls], ["te", "en"])


if __name__ == "__main__":
    unittest.main()
