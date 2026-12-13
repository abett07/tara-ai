import unittest
from array import array

from tara_voice.capture import ProcessSource, SamplesSource, arecord_argv
from tara_voice.errors import EngineError


class FakeProc:
    def __init__(self, data):
        import io
        self.stdout, self.terminated, self.waited = io.BytesIO(data), False, False

    def terminate(self):
        self.terminated = True

    def wait(self, timeout=None):
        self.waited = True


class CaptureTests(unittest.TestCase):
    def test_samples_source_chunks_then_empty(self):
        s = SamplesSource(array("h", range(10)))
        self.assertEqual(list(s.read(4)), [0, 1, 2, 3])
        self.assertEqual(list(s.read(4)), [4, 5, 6, 7])
        self.assertEqual(list(s.read(4)), [8, 9])
        self.assertEqual(s.read(4), b"")

    def test_samples_source_context_closes(self):
        with SamplesSource(array("h", [1])) as s:
            pass
        self.assertTrue(s.closed)

    def test_arecord_argv(self):
        self.assertEqual(arecord_argv(16000), ["/usr/bin/arecord", "-q", "-f", "S16_LE", "-r", "16000", "-c", "1",
                                               "-t", "raw"])
        self.assertIn("plughw:1,0", arecord_argv(16000, "plughw:1,0"))

    def test_bad_device_names(self):
        for bad in ("-evil", "a b", "x;y", "$(id)", "a" * 99):
            with self.assertRaises(EngineError):
                arecord_argv(16000, bad)

    def test_process_source_reads_and_terminates(self):
        procs = []

        def popen(argv, **kw):
            procs.append(FakeProc(b"\x01\x00\x02\x00\x03\x00"))
            return procs[0]
        with ProcessSource(popen=popen) as src:
            self.assertEqual(list(src.read(2)), [1, 2])
            self.assertEqual(list(src.read(2)), [3])
            self.assertEqual(src.read(2), b"")
        self.assertTrue(procs[0].terminated and procs[0].waited)

    def test_process_source_start_failure(self):
        def popen(argv, **kw):
            raise OSError("no arecord")
        with self.assertRaises(EngineError) as c:
            with ProcessSource(popen=popen):
                pass
        self.assertEqual(c.exception.code, "engine_missing")


if __name__ == "__main__":
    unittest.main()
