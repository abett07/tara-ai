import unittest

from tara_voice import VoiceConfig


class ConfigTests(unittest.TestCase):
    def test_secure_defaults(self):
        c = VoiceConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.actions_enabled)
        self.assertEqual((c.audio_dirs, c.action_tools, c.wake_phrase), ((), (), ""))
        self.assertTrue(c.mic_off_after_listen)
        self.assertEqual(c.approval_ttl_s, 600)

    def test_bounds_are_enforced(self):
        for kw in ({"sample_rate": 100}, {"frame_ms": 1}, {"max_listen_s": 0}, {"max_listen_s": 999},
                   {"mic_ttl_s": 0}, {"mic_ttl_s": 5000}, {"max_audio_s": 0}, {"max_wav_bytes": 10 ** 9},
                   {"max_tts_chars": 0}, {"engine_timeout_s": 0}, {"language": "en; ls"}, {"approval_ttl_s": 601},
                   {"wake_phrase": "x" * 41}, {"audio_dirs": ["/tmp"]}, {"action_tools": ["a"]}):
            with self.assertRaises(ValueError, msg=str(kw)):
                VoiceConfig(**kw)

    def test_valid_languages(self):
        for l in ("en", "te", "auto", "en-US", "hi"):
            VoiceConfig(language=l)

    def test_is_frozen(self):
        with self.assertRaises(Exception):
            VoiceConfig().enabled = True


if __name__ == "__main__":
    unittest.main()
