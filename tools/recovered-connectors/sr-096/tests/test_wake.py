import unittest

from tests.helpers import FakeStt, RATE, make
from tara_voice import synth
from tara_voice.errors import Disabled, MicOff
from tara_voice.synth import concat, noise, sine


def burst(sec=0.8):
    return concat(noise(0.6, RATE, 0.003), sine(220, sec, RATE, 0.4), noise(1.0, RATE, 0.003))


class WakeTests(unittest.TestCase):
    def test_not_configured(self):
        v, *_ = make(burst())
        v.mic.enable()
        with self.assertRaises(Disabled):
            v.tools.listen_for_wake()

    def test_mic_must_be_on(self):
        v, *_ = make(burst(), wake_phrase="hey tara")
        with self.assertRaises(MicOff):
            v.tools.listen_for_wake()

    def test_wake_phrase_and_command_in_one_utterance(self):
        v, _, stt, *_ = make(burst(), wake_phrase="hey tara", stt=FakeStt(["Hey, Tara! what is the weather"]))
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertEqual((r["woke"], r["transcript"], r["untrusted"], r["mode"]), (True, "what is the weather", True, "wake"))
        self.assertFalse(v.mic.is_on())

    def test_wake_phrase_alone_then_next_utterance(self):
        audio = concat(burst(), burst())
        v, _, stt, *_ = make(audio, wake_phrase="hey tara", stt=FakeStt(["hey tara", "play some music"]))
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertEqual((r["woke"], r["transcript"]), (True, "play some music"))
        self.assertEqual(len(stt.calls), 2)

    def test_non_matching_speech_is_dropped(self):
        audio = concat(burst(), burst())
        v, _, stt, *_ = make(audio, wake_phrase="hey tara", stt=FakeStt(["someone talking", "random chat"]))
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertEqual((r["woke"], r["transcript"]), (False, ""))
        self.assertEqual(r["audio_retained"], False)

    def test_phrase_must_be_at_start_and_whole_word(self):
        v, *_ = make(burst(), wake_phrase="tara", stt=FakeStt(["tarantula facts"]))
        v.mic.enable()
        self.assertFalse(v.tools.listen_for_wake()["woke"])
        v2, *_ = make(burst(), wake_phrase="tara", stt=FakeStt(["please tara do it"]))
        v2.mic.enable()
        self.assertFalse(v2.tools.listen_for_wake()["woke"])

    def test_budget_exhausted(self):
        v, *_ = make(synth.silence(20), wake_phrase="hey tara", wake_max_s=3)
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertFalse(r["woke"])

    def test_injected_detector_means_no_stt_for_the_wake_segment(self):
        audio = concat(burst(), burst())
        seen = []

        def det(samples):
            seen.append(len(samples))
            return len(seen) == 1
        v, _, stt, *_ = make(audio, stt=FakeStt(["open my calendar"]))
        v.pipeline.wake_detector = det
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertEqual((r["woke"], r["transcript"]), (True, "open my calendar"))
        self.assertEqual(len(stt.calls), 1)       # only the command was transcribed

    def test_detector_must_return_literal_true(self):
        v, _, stt, *_ = make(burst())
        v.pipeline.wake_detector = lambda s: "yes"
        v.mic.enable()
        self.assertFalse(v.tools.listen_for_wake()["woke"])
        self.assertEqual(stt.calls, [])

    def test_wake_then_silence_gives_no_command(self):
        v, *_ = make(burst(), wake_phrase="hey tara", stt=FakeStt(["hey tara"]))
        v.mic.enable()
        r = v.tools.listen_for_wake()
        self.assertEqual((r["woke"], r["transcript"]), (True, ""))


if __name__ == "__main__":
    unittest.main()
