import struct
import unittest
from array import array

from tests.helpers import custom_wav, RATE
from tara_voice import synth
from tara_voice.errors import LimitExceeded, WavError
from tara_voice.wav import Audio, clip16, read_wav, resample, rms, to_array, write_wav


class WavTests(unittest.TestCase):
    def test_roundtrip(self):
        s = synth.sine(440, 0.5, RATE)
        a = read_wav(write_wav(s, RATE))
        self.assertEqual(a.rate, RATE)
        self.assertEqual(list(a.samples), list(s))
        self.assertAlmostEqual(a.duration, 0.5, places=3)

    def test_to_wav_method(self):
        a = Audio(RATE, synth.silence(0.1))
        self.assertEqual(len(read_wav(a.to_wav()).samples), 1600)

    def test_8bit(self):
        a = read_wav(custom_wav(width=1, value=256 * 20))
        self.assertTrue(all(abs(x - 5120) < 300 for x in a.samples))

    def test_24bit(self):
        a = read_wav(custom_wav(width=3, value=1234))
        self.assertEqual(a.samples[0], 1234)

    def test_32bit(self):
        a = read_wav(custom_wav(width=4, value=-777))
        self.assertEqual(a.samples[0], -777)

    def test_stereo_is_mixed_to_mono(self):
        raw = struct.pack("<hh", 1000, 3000) * 800
        a = read_wav(custom_wav(channels=2, raw=raw))
        self.assertEqual(len(a.samples), 800)
        self.assertEqual(a.samples[0], 2000)

    def test_resample_changes_length_and_keeps_level(self):
        s = synth.sine(200, 1.0, 8000, 0.5)
        r = resample(s, 8000, 16000)
        self.assertEqual(len(r), 16000)
        self.assertAlmostEqual(rms(r) / rms(s), 1.0, delta=0.05)

    def test_resample_identity_copies(self):
        s = synth.sine(200, 0.1, RATE)
        r = resample(s, RATE, RATE)
        self.assertEqual(list(r), list(s))
        self.assertIsNot(r, s)

    def test_read_with_target_rate(self):
        a = read_wav(custom_wav(rate=8000, frames=800), target_rate=16000)
        self.assertEqual((a.rate, len(a.samples)), (16000, 1600))

    def test_size_cap_checked_first(self):
        with self.assertRaises(LimitExceeded):
            read_wav(custom_wav(frames=8000), max_bytes=1000)

    def test_duration_cap(self):
        with self.assertRaises(LimitExceeded):
            read_wav(custom_wav(frames=16000 * 3), max_seconds=2)

    def test_garbage_is_rejected(self):
        for blob in (b"", b"hello", b"RIFF" + b"\x00" * 40, b"\xff" * 100):
            with self.assertRaises(WavError):
                read_wav(blob)

    def test_non_bytes_rejected(self):
        with self.assertRaises(WavError):
            read_wav("RIFF")

    def test_truncated_data_rejected(self):
        good = custom_wav(frames=1600)
        with self.assertRaises(WavError):
            read_wav(good[:-1000])

    def test_empty_audio_rejected(self):
        with self.assertRaises(WavError):
            read_wav(custom_wav(frames=0))

    def test_unsupported_rate_rejected(self):
        with self.assertRaises(WavError):
            read_wav(custom_wav(rate=4000))

    def test_float_wav_rejected(self):
        raw = bytearray(custom_wav(width=4, frames=10))
        raw[20:22] = struct.pack("<H", 3)       # WAVE_FORMAT_IEEE_FLOAT
        with self.assertRaises(WavError):
            read_wav(bytes(raw))

    def test_clip16(self):
        self.assertEqual((clip16(99999), clip16(-99999), clip16(5.7)), (32767, -32768, 5))

    def test_write_wav_clips_lists(self):
        a = read_wav(write_wav([40000, -40000, 5], RATE))
        self.assertEqual(list(a.samples), [32767, -32768, 5])

    def test_to_array_bytes_ignores_odd_trailing_byte(self):
        self.assertEqual(list(to_array(struct.pack("<hh", 1, -2) + b"\x07")), [1, -2])

    def test_to_array_passthrough_and_list(self):
        a = array("h", [1, 2])
        self.assertIs(to_array(a), a)
        self.assertEqual(list(to_array([1, 99999])), [1, 32767])

    def test_rms_empty_and_constant(self):
        self.assertEqual(rms(array("h")), 0.0)
        self.assertEqual(rms(array("h", [100] * 10)), 100.0)


if __name__ == "__main__":
    unittest.main()
