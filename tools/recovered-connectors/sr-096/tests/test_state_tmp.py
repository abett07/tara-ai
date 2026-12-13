import os
import unittest

from tests.helpers import Clock, cfg
from tara_voice.errors import MicOff
from tara_voice.state import ListeningState, MicSwitch
from tara_voice.tmp import PrivateTemp


def mk(**kw):
    clock, logs = Clock(), []
    st = ListeningState(clock, logs.append)
    return st, MicSwitch(st, cfg(**kw), clock), clock, logs


class MicTests(unittest.TestCase):
    def test_mic_is_off_by_default(self):
        st, mic, _, _ = mk()
        self.assertEqual((st.state, mic.is_on()), ("off", False))
        with self.assertRaises(MicOff):
            mic.require_on()

    def test_enable_then_idle(self):
        st, mic, _, _ = mk()
        mic.enable()
        self.assertEqual((st.state, mic.is_on()), ("idle", True))
        mic.require_on()

    def test_auto_off_after_ttl(self):
        st, mic, clock, _ = mk(mic_ttl_s=30)
        mic.enable()
        clock.advance(29)
        self.assertTrue(mic.is_on())
        clock.advance(2)
        self.assertFalse(mic.is_on())
        self.assertEqual(st.state, "off")

    def test_custom_ttl_and_bounds(self):
        _, mic, clock, _ = mk()
        self.assertEqual(mic.enable(5), 5)
        for bad in (0, -1, 100000):
            with self.assertRaises(ValueError):
                mic.enable(bad)

    def test_seconds_left(self):
        _, mic, clock, _ = mk()
        mic.enable(60)
        clock.advance(20)
        self.assertEqual(mic.seconds_left(), 40.0)

    def test_disable(self):
        st, mic, _, _ = mk()
        mic.enable()
        self.assertTrue(mic.disable("test"))
        self.assertEqual((st.state, mic.is_on()), ("off", False))
        self.assertFalse(mic.disable())

    def test_state_changes_are_logged_without_content(self):
        st, mic, _, logs = mk()
        mic.enable(reason="button")
        self.assertEqual(len(logs), 1)
        self.assertIn("off -> idle", logs[0])
        self.assertEqual(st.recent()[-1]["to"], "idle")

    def test_failing_logger_does_not_break(self):
        def boom(_):
            raise RuntimeError("x")
        st = ListeningState(Clock(), boom)
        st.set("idle", "x")
        self.assertEqual(st.state, "idle")

    def test_unknown_state_rejected(self):
        with self.assertRaises(ValueError):
            ListeningState().set("recording")

    def test_event_buffer_is_bounded(self):
        st = ListeningState(Clock(), max_events=5)
        for _ in range(20):
            st.set("idle", "a")
        self.assertEqual(len(st.events), 5)


class TempTests(unittest.TestCase):
    def test_private_modes_and_removal(self):
        pt = PrivateTemp()
        with pt.session() as s:
            p = s.write("a.wav", b"data")
            self.assertEqual(os.stat(s.dir).st_mode & 0o777, 0o700)
            self.assertEqual(os.stat(p).st_mode & 0o777, 0o600)
            self.assertEqual(s.read("a.wav", 100), b"data")
            d = s.dir
        self.assertFalse(os.path.exists(d))
        self.assertEqual(pt.leaked, [])

    def test_removed_after_exception(self):
        pt = PrivateTemp()
        with self.assertRaises(RuntimeError):
            with pt.session() as s:
                s.write("a.wav", b"x")
                d = s.dir
                raise RuntimeError("boom")
        self.assertFalse(os.path.exists(d))

    def test_bad_names_rejected(self):
        with PrivateTemp().session() as s:
            for n in ("../x", "a/b", ".hidden", "", "a" * 100, "x y"):
                with self.assertRaises(ValueError):
                    s.path(n)

    def test_no_overwrite(self):
        with PrivateTemp().session() as s:
            s.write("a.wav", b"1")
            with self.assertRaises(FileExistsError):
                s.write("a.wav", b"2")

    def test_leak_is_recorded_when_removal_fails(self):
        def bad_rm(_):
            raise OSError("busy")
        pt = PrivateTemp(rmtree=bad_rm)
        with pt.session() as s:
            d = s.dir
        self.assertEqual(pt.leaked, [d])
        import shutil
        shutil.rmtree(d)

    def test_read_missing_returns_none(self):
        with PrivateTemp().session() as s:
            self.assertIsNone(s.read("none.wav", 10))


if __name__ == "__main__":
    unittest.main()
