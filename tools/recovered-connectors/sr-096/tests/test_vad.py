import unittest
from array import array

from tests.helpers import RATE
from tara_voice import synth
from tara_voice.synth import concat, noise, silence, sine
from tara_voice.vad import Segmenter, VadConfig, dbfs, detect, trim_to_speech


def tone(sec, amp=0.4):
    return sine(220, sec, RATE, amp)


class VadTests(unittest.TestCase):
    def test_dbfs_levels(self):
        self.assertEqual(dbfs(array("h")), -90.0)
        self.assertEqual(dbfs(silence(0.1)), -90.0)
        self.assertAlmostEqual(dbfs(array("h", [32767] * 100)), 0.0, delta=0.01)
        self.assertAlmostEqual(dbfs(tone(0.2, 1.0)), -3.0, delta=0.3)

    def test_silence_has_no_speech(self):
        self.assertEqual(detect(silence(3), RATE), [])

    def test_quiet_noise_has_no_speech(self):
        self.assertEqual(detect(noise(3, RATE, 0.005), RATE), [])

    def test_single_utterance_bounds(self):
        segs = detect(synth.utterance(RATE, 0.5, 1.0, 0.8), RATE)
        self.assertEqual(len(segs), 1)
        s = segs[0]
        self.assertTrue(0.25 <= s.start_s <= 0.5, s.start_s)       # pre-roll before the 0.5 s onset
        self.assertTrue(1.5 <= s.end_s <= 1.9, s.end_s)            # hangover after speech ends at 1.5 s
        self.assertFalse(s.truncated)
        self.assertEqual(len(s.samples), s.end_sample - s.start_sample)

    def test_two_utterances_are_separate(self):
        a = concat(noise(0.4, RATE, 0.003), tone(0.8), noise(1.2, RATE, 0.003), tone(0.8), noise(0.8, RATE, 0.003))
        self.assertEqual(len(detect(a, RATE)), 2)

    def test_short_gap_does_not_split(self):
        a = concat(noise(0.4, RATE, 0.003), tone(0.6), noise(0.1, RATE, 0.003), tone(0.6), noise(0.8, RATE, 0.003))
        self.assertEqual(len(detect(a, RATE)), 1)

    def test_short_click_is_ignored(self):
        a = concat(noise(0.5, RATE, 0.003), tone(0.04), noise(1.0, RATE, 0.003))
        self.assertEqual(detect(a, RATE), [])

    def test_speech_from_the_first_sample(self):
        segs = detect(concat(tone(1.0), noise(0.8, RATE, 0.003)), RATE)
        self.assertEqual(len(segs), 1)
        self.assertEqual(segs[0].start_sample, 0)

    def test_noisy_room_noise_alone_is_not_speech_but_speech_is(self):
        room = noise(1.0, RATE, 0.02, seed=3)
        self.assertEqual(detect(concat(room, noise(1.0, RATE, 0.02, seed=4)), RATE), [])
        segs = detect(concat(room, tone(1.0, 0.5), noise(1.0, RATE, 0.02, seed=5)), RATE)
        self.assertEqual(len(segs), 1)

    def test_streaming_matches_offline_for_odd_chunk_sizes(self):
        a = synth.utterance(RATE, 0.5, 1.0, 0.8)
        want = [s.info() for s in detect(a, RATE)]
        for chunk in (1, 7, 333, 480, 1999):
            seg, got = Segmenter(RATE), []
            for i in range(0, len(a), chunk):
                got += [s.info() for _, s in seg.feed(a[i:i + chunk])]
            got += [s.info() for _, s in seg.flush()]
            self.assertEqual(got, want, chunk)

    def test_max_segment_truncates_and_restarts(self):
        cfg = VadConfig(max_segment_s=1.0)
        segs = detect(concat(noise(0.3, RATE, 0.003), tone(3.5), noise(0.8, RATE, 0.003)), RATE, cfg)
        self.assertGreaterEqual(len(segs), 3)
        self.assertTrue(segs[0].truncated)
        self.assertLessEqual(segs[0].end_s - segs[0].start_s, 1.05)

    def test_flush_closes_open_segment(self):
        seg = Segmenter(RATE)
        self.assertEqual(seg.feed(concat(noise(0.3, RATE, 0.003), tone(1.0))), [])
        self.assertTrue(seg.in_speech)
        out = seg.flush()
        self.assertEqual(len(out), 1)
        self.assertFalse(seg.in_speech)
        self.assertEqual(seg.flush(), [])

    def test_trim_to_speech(self):
        a = synth.utterance(RATE, 1.0, 0.5, 2.0)
        t = trim_to_speech(a, RATE)
        self.assertLess(len(t), len(a) // 2)
        self.assertIsNone(trim_to_speech(silence(2), RATE))

    def test_frame_too_small_rejected(self):
        with self.assertRaises(ValueError):
            Segmenter(8000, VadConfig(frame_ms=0))

    def test_noise_floor_tracks_quiet_input(self):
        seg = Segmenter(RATE)
        seg.feed(noise(1.0, RATE, 0.002))
        self.assertLess(seg.noise_db, -50)

    def test_segment_info_fields(self):
        info = detect(synth.utterance(RATE), RATE)[0].info()
        self.assertEqual(set(info), {"start_s", "end_s", "duration_s", "truncated"})


if __name__ == "__main__":
    unittest.main()
