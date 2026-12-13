import unittest

from tests.helpers import PLAIN, SRT, VTT
from tara_meetings.errors import LimitExceeded, ParseError
from tara_meetings.parse import (Turn, detect_format, merge_turns, parse_plain, parse_timestamp, parse_transcript,
                                 split_speaker)


class TimestampTests(unittest.TestCase):
    def test_formats(self):
        self.assertEqual(parse_timestamp("00:00:01.500"), 1.5)
        self.assertEqual(parse_timestamp("01:02:03,250"), 3723.25)
        self.assertEqual(parse_timestamp("12:34"), 754.0)
        self.assertEqual(parse_timestamp("0:05"), 5.0)

    def test_invalid(self):
        for s in ("", "abc", "00:61", "1:99:00", "12"):
            self.assertIsNone(parse_timestamp(s), s)


class SpeakerTests(unittest.TestCase):
    def test_speaker(self):
        self.assertEqual(split_speaker("Alice Smith: hi"), ("Alice Smith", "hi"))

    def test_not_a_speaker(self):
        for line in ("Note: remember this", "Action item: do it", "http://x.test/a", "no colon here", "12:30 pm sync"):
            self.assertIsNone(split_speaker(line)[0], line)

    def test_long_names_rejected(self):
        self.assertIsNone(split_speaker("A" * 50 + ": hi")[0])


class VttTests(unittest.TestCase):
    def test_voice_tags_and_merge(self):
        t = parse_transcript(VTT)
        self.assertEqual([x.speaker for x in t], ["Alice Smith", "Bob"])
        self.assertEqual(t[0].text, "Welcome to the launch review. We decided to go with the vendor option B.")
        self.assertEqual((t[0].start, t[0].end), (1.0, 7.0))

    def test_missing_header(self):
        with self.assertRaises(ParseError):
            parse_transcript("00:00:01.000 --> 00:00:02.000\nhi", "vtt")

    def test_notes_and_style_blocks_skipped(self):
        v = "WEBVTT\n\nNOTE comment here\n\nSTYLE\n::cue {}\n\n00:01.000 --> 00:02.000\nBob: yo\n"
        self.assertEqual(parse_transcript(v)[0].text, "yo")

    def test_prefix_speakers_and_tags(self):
        v = "WEBVTT\n\n00:00:01.000 --> 00:00:02.000 align:start\nCarol: <i>fine</i> &amp; good\n"
        t = parse_transcript(v)[0]
        self.assertEqual((t.speaker, t.text), ("Carol", "fine & good"))

    def test_bom_and_crlf(self):
        t = parse_transcript("\ufeff" + VTT.replace("\n", "\r\n"))
        self.assertEqual(len(t), 2)

    def test_no_cues(self):
        with self.assertRaises(ParseError):
            parse_transcript("WEBVTT\n\n")


class SrtTests(unittest.TestCase):
    def test_srt(self):
        t = parse_transcript(SRT)
        self.assertEqual([(x.speaker, x.start) for x in t], [("Alice", 1.0), ("Bob", 3.5)])

    def test_srt_merge_without_speaker(self):
        s = "1\n00:00:01,000 --> 00:00:02,000\nHi there\n\n2\n00:00:02,500 --> 00:00:04,000\nnice day\n"
        t = parse_transcript(s)
        self.assertEqual((len(t), t[0].text), (1, "Hi there nice day"))

    def test_gap_prevents_merge(self):
        s = "1\n00:00:01,000 --> 00:00:02,000\nHi\n\n2\n00:00:30,000 --> 00:00:31,000\nlater\n"
        self.assertEqual(len(parse_transcript(s)), 2)

    def test_no_cues(self):
        with self.assertRaises(ParseError):
            parse_transcript("1\nnot timing\ntext", "srt")


class PlainTests(unittest.TestCase):
    def test_plain(self):
        t = parse_transcript(PLAIN)
        self.assertEqual(len(t), 4)
        self.assertEqual((t[0].speaker, t[0].start), ("Alice", 5.0))

    def test_continuation_lines(self):
        t = parse_plain("Alice: first\nsecond part\n\nBob: new")
        self.assertEqual((len(t), t[0].text), (2, "first second part"))

    def test_timestamp_on_own_line(self):
        t = parse_plain("00:00:03\nAlice Smith: hello\n\n00:00:09\nBob: hi")
        self.assertEqual([(x.speaker, x.start) for x in t], [("Alice Smith", 3.0), ("Bob", 9.0)])

    def test_no_speakers(self):
        t = parse_plain("just some words\n\nmore words")
        self.assertEqual([x.speaker for x in t], [None, None])

    def test_note_line_is_not_speaker(self):
        t = parse_plain("Alice: hi\nNote: this stays text")
        self.assertEqual((len(t), t[0].speaker), (1, "Alice"))

    def test_time_like_words_not_timestamps(self):
        t = parse_plain("2:30pm sync tomorrow")
        self.assertEqual((t[0].start, t[0].text), (None, "2:30pm sync tomorrow"))

    def test_empty(self):
        with self.assertRaises(ParseError):
            parse_transcript("  \n \n")


class GeneralTests(unittest.TestCase):
    def test_detect(self):
        self.assertEqual((detect_format(VTT), detect_format(SRT), detect_format(PLAIN)), ("vtt", "srt", "plain"))

    def test_secrets_redacted_in_text_and_speaker(self):
        t = parse_transcript("Alice: my password: hunter2 and token=abc123")
        self.assertNotIn("hunter2", t[0].text)
        self.assertNotIn("abc123", t[0].text)

    def test_control_and_invisible_chars_removed(self):
        t = parse_transcript("Alice: he\u200bllo\x00 there")
        self.assertEqual(t[0].text, "hello there")

    def test_turn_cap(self):
        text = "\n\n".join("A: line %d" % i for i in range(30))
        with self.assertRaises(LimitExceeded):
            parse_transcript(text, max_turns=10)

    def test_turn_chars_cap(self):
        self.assertEqual(len(parse_transcript("A: " + "x" * 500, max_turn_chars=100)[0].text), 100)

    def test_bad_arguments(self):
        with self.assertRaises(ValueError):
            parse_transcript(123)
        with self.assertRaises(ValueError):
            parse_transcript("a", "docx")

    def test_merge_respects_max_chars(self):
        a = Turn("A", 0.0, 1.0, "x" * 30)
        b = Turn("A", 1.5, 2.0, "y" * 30)
        self.assertEqual(len(merge_turns([a, b], max_chars=40)), 2)
        self.assertEqual(len(merge_turns([a, b], max_chars=100)), 1)

    def test_merge_different_speakers(self):
        a, b = Turn("A", 0.0, 1.0, "x"), Turn("B", 1.0, 2.0, "y")
        self.assertEqual(len(merge_turns([a, b])), 2)


if __name__ == "__main__":
    unittest.main()
