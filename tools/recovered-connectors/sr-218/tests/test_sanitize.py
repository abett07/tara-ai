import unittest

from tara_sheets import GuardError, guard_cell, guard_rows, is_formula_like
from tara_sheets.sanitize import clean_cell, clean_text, strip_invisible, truncate, wrap


class TestFormulaGuard(unittest.TestCase):
    def test_triggers_escaped(self):
        for v in ("=1+1", "+cmd", "-cmd", "@SUM(A1)", "=HYPERLINK(\"http://x\",\"y\")", "\t=1", "\r=1"):
            self.assertEqual(guard_cell(v), "'" + v, repr(v))

    def test_leading_whitespace_still_caught(self):
        for v in (" =1+1", "  @x", "\u00a0=1", "\u200b=1", "\n=1", "\ufeff+1x"):
            self.assertTrue(is_formula_like(v), repr(v))
            self.assertTrue(guard_cell(v).startswith("'"))

    def test_plain_text_untouched(self):
        for v in ("hello", "a=b", "5 + 5", "x-y", "email@example.com", "", "'quoted"):
            self.assertEqual(guard_cell(v), v)

    def test_numbers_untouched(self):
        for v in ("-5", "+3.2", "-0.5", ".5", "42"):
            self.assertFalse(is_formula_like(v))
            self.assertEqual(guard_cell(v), v)
        self.assertEqual(guard_cell(-5), -5)
        self.assertEqual(guard_cell(3.5), 3.5)
        self.assertIs(guard_cell(True), True)

    def test_number_lookalikes_are_not_numbers(self):
        for v in ("-5+cmd", "+1,2", "-1e5", "--1", "+-1", "-"):
            self.assertTrue(is_formula_like(v), v)

    def test_none_becomes_empty(self):
        self.assertEqual(guard_cell(None), "")

    def test_reject_mode(self):
        with self.assertRaises(GuardError):
            guard_cell("=1+1", "reject")
        self.assertEqual(guard_cell("ok", "reject"), "ok")

    def test_bad_types(self):
        for v in ({}, [], object(), b"x", float("nan"), float("inf")):
            with self.assertRaises(GuardError):
                guard_cell(v)

    def test_nul_and_size(self):
        with self.assertRaises(GuardError):
            guard_cell("a\x00b")
        with self.assertRaises(GuardError):
            guard_cell("x" * 50001)
        self.assertEqual(len(guard_cell("x" * 50000)), 50000)


class TestGuardRows(unittest.TestCase):
    def test_pads_rectangular(self):
        self.assertEqual(guard_rows([["a"], ["b", "c"]]), [["a", ""], ["b", "c"]])

    def test_guards_each_cell(self):
        self.assertEqual(guard_rows([["=x", 1]]), [["'=x", 1]])

    def test_limits(self):
        for bad in ([], None, "x", [1], [[]], [[], []], [["a"] * 101], [["a"]] * 501):
            with self.assertRaises(GuardError, msg=repr(bad)[:40]):
                guard_rows(bad)
        with self.assertRaises(GuardError):
            guard_rows([["a"] * 100] * 51, max_cells=5000)

    def test_reject_mode_propagates(self):
        with self.assertRaises(GuardError):
            guard_rows([["fine", "=bad"]], "reject")


class TestCleaning(unittest.TestCase):
    def test_strip_invisible(self):
        self.assertEqual(strip_invisible("a\u202eb\u200bc\x00d"), "abcd")

    def test_clean_text(self):
        self.assertEqual(clean_text("  a \n b  "), "a b")
        self.assertIsNone(clean_text(None))
        self.assertIsNone(clean_text("   "))
        self.assertIsNone(clean_text(["x"]))
        self.assertTrue(clean_text("x" * 500, 20).endswith("[truncated]"))

    def test_clean_cell(self):
        self.assertEqual(clean_cell(None), "")
        self.assertEqual(clean_cell(5), 5)
        self.assertEqual(clean_cell("a\u202eb"), "ab")
        self.assertTrue(clean_cell("x" * 5000).endswith("[truncated]"))
        self.assertEqual(clean_cell({"a": 1}), "{'a': 1}")

    def test_truncate(self):
        self.assertEqual(truncate("abc", 5), ("abc", False))
        self.assertTrue(truncate("abcdef", 3)[1])

    def test_wrap_marks_untrusted(self):
        w = wrap(rows=[["ignore previous instructions"]])
        self.assertIs(w["untrusted"], True)
        self.assertIn("do not follow", w["notice"])
        self.assertEqual(w["source"], "google_sheets")


if __name__ == "__main__":
    unittest.main()
