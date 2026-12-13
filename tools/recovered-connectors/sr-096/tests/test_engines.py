import os
import unittest

from tara_voice.engines import (AplayPlayer, CallableStt, CallableTts, EspeakTts, PiperTts, RunResult, WhisperCppStt,
                                check_argv, clean_stt_output, require_offline, subprocess_runner)
from tara_voice.errors import EngineError


class FakeRunner:
    def __init__(self, stdout=b"", rc=0):
        self.calls, self.stdout, self.rc = [], stdout, rc

    def __call__(self, argv, stdin=None, timeout=None, max_output=None, cwd=None):
        self.calls.append({"argv": argv, "stdin": stdin, "timeout": timeout, "max_output": max_output})
        return RunResult(self.rc, self.stdout, b"")


class ArgvTests(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(check_argv(["/usr/bin/x", "-a", "b"]), ["/usr/bin/x", "-a", "b"])

    def test_rejects_urls_anywhere(self):
        for u in ("https://example.com/model.bin", "http://x", "ftp://x", "s3://bucket/key"):
            with self.assertRaises(EngineError) as c:
                check_argv(["/usr/bin/x", "-m", u])
            self.assertEqual(c.exception.code, "network_refused")

    def test_rejects_relative_binary_empty_nul_and_nonstrings(self):
        for bad in ([], None, ["whisper"], ["/x", 5], ["/x", "a\x00b"], "str"):
            with self.assertRaises(EngineError):
                check_argv(bad)


class SttAdapterTests(unittest.TestCase):
    def test_whisper_cpp_argv_and_output(self):
        r = FakeRunner(b"hello world\n")
        e = WhisperCppStt("/opt/whisper/whisper-cli", "/models/base.en.bin", runner=r, threads=2, timeout_s=30)
        self.assertEqual(e.transcribe("/tmp/a.wav", "en"), "hello world\n")
        self.assertEqual(r.calls[0]["argv"], ["/opt/whisper/whisper-cli", "-m", "/models/base.en.bin", "-f",
                                              "/tmp/a.wav", "-l", "en", "-t", "2", "-nt", "-np"])
        self.assertEqual(r.calls[0]["timeout"], 30)
        self.assertTrue(e.offline)

    def test_bad_language_refused(self):
        e = WhisperCppStt("/b", "/m", runner=FakeRunner())
        for bad in ("en; rm -rf /", "", "--help", None):
            with self.assertRaises(EngineError):
                e.transcribe("/tmp/a.wav", bad)

    def test_dash_paths_refused(self):
        with self.assertRaises(EngineError):
            WhisperCppStt("/b", "-m evil", runner=FakeRunner())
        e = WhisperCppStt("/b", "/m", runner=FakeRunner())
        with self.assertRaises(EngineError):
            e.transcribe("--output", "en")

    def test_model_url_refused_at_run(self):
        e = WhisperCppStt("/b", "https://huggingface.co/x.bin", runner=FakeRunner())
        with self.assertRaises(EngineError) as c:
            e.transcribe("/tmp/a.wav")
        self.assertEqual(c.exception.code, "network_refused")

    def test_nonzero_exit_is_an_error_without_leaking_output(self):
        e = WhisperCppStt("/b", "/m", runner=FakeRunner(b"secret stuff", rc=2))
        with self.assertRaises(EngineError) as c:
            e.transcribe("/tmp/a.wav")
        self.assertNotIn("secret", str(c.exception))

    def test_callable_stt_wraps_exceptions(self):
        def boom(p, l):
            raise RuntimeError("model path /home/u/secret")
        with self.assertRaises(EngineError) as c:
            CallableStt(boom, "fw").transcribe("/x.wav")
        self.assertNotIn("secret", str(c.exception))

    def test_callable_stt_passes_through(self):
        self.assertEqual(CallableStt(lambda p, l: p + l).transcribe("/x", "en"), "/xen")


class TtsAdapterTests(unittest.TestCase):
    def test_piper_text_goes_on_stdin_not_argv(self):
        r = FakeRunner()
        PiperTts("/opt/piper/piper", "/v/en.onnx", runner=r).synthesize("secret words; rm -rf /", "/tmp/o.wav")
        c = r.calls[0]
        self.assertEqual(c["argv"], ["/opt/piper/piper", "--model", "/v/en.onnx", "--output_file", "/tmp/o.wav"])
        self.assertEqual(c["stdin"], b"secret words; rm -rf /\n")
        self.assertFalse(any("secret" in a for a in c["argv"]))

    def test_espeak_argv(self):
        r = FakeRunner()
        EspeakTts("/usr/bin/espeak-ng", runner=r).synthesize("hi", "/tmp/o.wav", "en-US")
        self.assertEqual(r.calls[0]["argv"], ["/usr/bin/espeak-ng", "-v", "en-US", "-w", "/tmp/o.wav", "--stdin"])

    def test_callable_tts_wraps_exceptions(self):
        def boom(t, o, l):
            raise OSError("x")
        with self.assertRaises(EngineError):
            CallableTts(boom).synthesize("a", "/o")

    def test_aplay(self):
        r = FakeRunner()
        AplayPlayer(runner=r)("/tmp/o.wav")
        self.assertEqual(r.calls[0]["argv"], ["/usr/bin/aplay", "-q", "/tmp/o.wav"])


class MiscTests(unittest.TestCase):
    def test_clean_output_strips_timestamps_and_markers(self):
        t, _ = clean_stt_output("[00:00:00.000 --> 00:00:02.500]  Hello there. [BLANK_AUDIO]")
        self.assertEqual(t, "Hello there.")

    def test_require_offline(self):
        class Cloud:
            offline = False
        class Unknown:
            pass
        for bad in (Cloud(), Unknown()):
            with self.assertRaises(EngineError) as c:
                require_offline(bad, "stt")
            self.assertEqual(c.exception.code, "network_refused")
        self.assertIsNone(require_offline(None, "stt"))

    def test_real_runner_runs_without_shell(self):
        if not os.path.exists("/bin/echo"):
            self.skipTest("no /bin/echo")
        res = subprocess_runner(["/bin/echo", "a;b $HOME"], timeout=5)
        self.assertEqual(res.stdout.strip(), b"a;b $HOME")

    def test_real_runner_missing_binary(self):
        with self.assertRaises(EngineError) as c:
            subprocess_runner(["/nonexistent/engine"], timeout=5)
        self.assertEqual(c.exception.code, "engine_missing")

    def test_real_runner_output_cap(self):
        if not os.path.exists("/bin/echo"):
            self.skipTest("no /bin/echo")
        with self.assertRaises(EngineError) as c:
            subprocess_runner(["/bin/echo", "x" * 100], timeout=5, max_output=10)
        self.assertEqual(c.exception.code, "engine_output_too_large")

    def test_real_runner_scrubbed_env(self):
        if not os.path.exists("/usr/bin/env"):
            self.skipTest("no env")
        os.environ["HTTPS_PROXY"] = "http://proxy.invalid:1"
        os.environ["MY_SECRET_TOKEN"] = "abc"
        try:
            out = subprocess_runner(["/usr/bin/env"], timeout=5).stdout.decode()
        finally:
            del os.environ["HTTPS_PROXY"], os.environ["MY_SECRET_TOKEN"]
        self.assertNotIn("proxy", out.lower())
        self.assertNotIn("MY_SECRET_TOKEN", out)
        self.assertIn("HF_HUB_OFFLINE=1", out)

    def test_real_runner_timeout(self):
        if not os.path.exists("/bin/sleep"):
            self.skipTest("no sleep")
        with self.assertRaises(EngineError) as c:
            subprocess_runner(["/bin/sleep", "5"], timeout=0.2)
        self.assertEqual(c.exception.code, "engine_timeout")


if __name__ == "__main__":
    unittest.main()
