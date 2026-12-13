import os
import tempfile
import unittest

from tests.helpers import FakeStt, RATE, custom_wav, make, speech_audio
from tara_voice import call_tool
from tara_voice.errors import LimitExceeded, PathNotAllowed, WavError
from tara_voice.wav import write_wav


class FileTests(unittest.TestCase):
    def setUp(self):
        self.td = tempfile.TemporaryDirectory()
        self.dir = os.path.realpath(self.td.name)
        self.addCleanup(self.td.cleanup)
        self.good = os.path.join(self.dir, "a.wav")
        with open(self.good, "wb") as f:
            f.write(write_wav(speech_audio(), RATE))

    def mk(self, **kw):
        kw.setdefault("audio_dirs", (self.dir,))
        return make(None, **kw)[0]

    def test_transcribe_file_needs_no_mic(self):
        v = self.mk(stt=FakeStt(["from a file"]))
        r = v.tools.transcribe_file(self.good)
        self.assertEqual((r["transcript"], r["untrusted"], r["mode"]), ("from a file", True, "file"))
        self.assertFalse(v.mic.is_on())

    def test_no_allowed_dirs_means_nothing_readable(self):
        v = self.mk(audio_dirs=())
        with self.assertRaises(PathNotAllowed):
            v.tools.transcribe_file(self.good)

    def test_outside_dir_and_traversal(self):
        v = self.mk()
        for p in ("/etc/passwd", os.path.join(self.dir, "..", "etc", "passwd"), "", "a\x00b", 5, None):
            with self.assertRaises(PathNotAllowed):
                v.tools.transcribe_file(p)

    def test_sibling_dir_with_same_prefix_is_outside(self):
        other = self.dir + "-evil"
        os.makedirs(other)
        self.addCleanup(os.rmdir, other)
        p = os.path.join(other, "a.wav")
        with open(p, "wb") as f:
            f.write(write_wav(speech_audio(), RATE))
        self.addCleanup(os.remove, p)
        with self.assertRaises(PathNotAllowed):
            self.mk().tools.transcribe_file(p)

    def test_symlink_escape_is_blocked(self):
        with tempfile.TemporaryDirectory() as outside:
            target = os.path.join(outside, "x.wav")
            with open(target, "wb") as f:
                f.write(write_wav(speech_audio(), RATE))
            link = os.path.join(self.dir, "link.wav")
            os.symlink(target, link)
            with self.assertRaises(PathNotAllowed):
                self.mk().tools.transcribe_file(link)

    def test_directory_is_not_a_file(self):
        sub = os.path.join(self.dir, "sub")
        os.mkdir(sub)
        with self.assertRaises(PathNotAllowed):
            self.mk().tools.transcribe_file(sub)

    def test_size_cap(self):
        v = self.mk(max_wav_bytes=1000)
        with self.assertRaises(LimitExceeded):
            v.tools.transcribe_file(self.good)

    def test_not_a_wav(self):
        p = os.path.join(self.dir, "b.wav")
        with open(p, "wb") as f:
            f.write(b"not audio at all")
        with self.assertRaises(WavError):
            self.mk().tools.transcribe_file(p)

    def test_other_sample_rates_are_resampled_for_the_engine(self):
        p = os.path.join(self.dir, "c.wav")
        with open(p, "wb") as f:
            f.write(custom_wav(rate=8000, frames=8000))
        v = self.mk()
        v.tools.transcribe_file(p)
        self.assertEqual(v.pipeline.stt.calls[0]["bytes"], 44 + 2 * 16000)

    def test_analyze_file_reports_segments_without_stt(self):
        v = self.mk()
        r = v.tools.analyze_file(self.good)
        self.assertEqual(r["segment_count"], 1)
        self.assertEqual(v.pipeline.stt.calls, [])
        self.assertAlmostEqual(r["duration_s"], 2.3, places=1)

    def test_registry_path_errors_are_mapped(self):
        v = self.mk()
        out = call_tool(v.registry, "voice_transcribe_file", {"path": "/etc/passwd"})
        self.assertEqual(out["error"]["type"], "path_not_allowed")


if __name__ == "__main__":
    unittest.main()
