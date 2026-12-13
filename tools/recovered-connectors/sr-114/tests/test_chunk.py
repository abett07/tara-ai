import unittest

from tests.helpers import make  # noqa: F401
from tara_meetings.chunk import chunk_turns, split_long
from tara_meetings.parse import Turn


def turns(n, words=30, speaker="Alice"):
    return [Turn(speaker if i % 2 == 0 else "Bob", float(i * 10), float(i * 10 + 5), ("word%d " % i) * words) for i in range(n)]


class SplitLongTests(unittest.TestCase):
    def test_short_unchanged(self):
        self.assertEqual(split_long("hello", 10), ["hello"])

    def test_sentence_split(self):
        parts = split_long("One two three. Four five six. Seven eight nine.", 20)
        self.assertTrue(all(len(p) <= 20 for p in parts))
        self.assertEqual(" ".join(parts), "One two three. Four five six. Seven eight nine.")

    def test_hard_split_without_spaces(self):
        parts = split_long("x" * 95, 30)
        self.assertEqual(["x" * 30] * 3 + ["x" * 5], parts)

    def test_words_are_not_lost(self):
        text = " ".join("w%d" % i for i in range(200))
        self.assertEqual(" ".join(split_long(text, 50)).split(), text.split())


class ChunkTests(unittest.TestCase):
    def test_single_chunk(self):
        c = chunk_turns(turns(2, 3), 1500)
        self.assertEqual(len(c), 1)
        self.assertEqual((c[0]["turn_from"], c[0]["turn_to"]), (0, 1))
        self.assertEqual(c[0]["speakers"], ["Alice", "Bob"])

    def test_size_bound_and_progress(self):
        c = chunk_turns(turns(40), 400, 1)
        self.assertGreater(len(c), 5)
        self.assertTrue(all(len(x["text"]) <= 400 + 60 for x in c))
        self.assertEqual([x["idx"] for x in c], list(range(len(c))))

    def test_overlap_repeats_last_turn(self):
        c = chunk_turns(turns(10, 20), 700, 1)
        self.assertGreater(len(c), 1)
        self.assertEqual(c[0]["turn_to"], c[1]["turn_from"])

    def test_no_overlap(self):
        c = chunk_turns(turns(10, 20), 700, 0)
        self.assertEqual(c[0]["turn_to"] + 1, c[1]["turn_from"])

    def test_every_turn_covered(self):
        c = chunk_turns(turns(25), 500, 1)
        covered = set()
        for x in c:
            covered.update(range(x["turn_from"], x["turn_to"] + 1))
        self.assertEqual(covered, set(range(25)))

    def test_long_single_turn_is_split(self):
        c = chunk_turns([Turn("A", None, None, "lorem ipsum " * 400)], 500, 1)
        self.assertGreater(len(c), 5)
        self.assertTrue(all(x["turn_from"] == 0 for x in c))

    def test_times(self):
        c = chunk_turns(turns(3, 3), 1500)
        self.assertEqual((c[0]["start"], c[0]["end"]), (0.0, 25.0))

    def test_no_times_and_no_speaker(self):
        c = chunk_turns([Turn(None, None, None, "hello")], 500)
        self.assertEqual((c[0]["start"], c[0]["end"], c[0]["text"], c[0]["speakers"]), (None, None, "hello", []))

    def test_empty(self):
        self.assertEqual(chunk_turns([], 500), [])


if __name__ == "__main__":
    unittest.main()
