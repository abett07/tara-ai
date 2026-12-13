import unittest

from tara_sheets import (A1Error, Range, cell_count, col_to_index, dims, format_a1, index_to_col, parse_a1,
                         quote_sheet, validate_sheet_title)


class TestColumns(unittest.TestCase):
    def test_roundtrip(self):
        for n in (1, 2, 26, 27, 52, 53, 702, 703, 18278):
            self.assertEqual(col_to_index(index_to_col(n)), n)

    def test_known(self):
        self.assertEqual(col_to_index("A"), 1)
        self.assertEqual(col_to_index("aa"), 27)
        self.assertEqual(index_to_col(28), "AB")
        self.assertEqual(index_to_col(18278), "ZZZ")

    def test_invalid(self):
        for bad in ("", "A1", "ABCD", "1", None, 5):
            with self.assertRaises(A1Error):
                col_to_index(bad)
        for bad in (0, -1, 18279, True, "A"):
            with self.assertRaises(A1Error):
                index_to_col(bad)


class TestParse(unittest.TestCase):
    def test_cell(self):
        self.assertEqual(parse_a1("B2"), Range(None, 2, 2, 2, 2))

    def test_range_with_sheet(self):
        self.assertEqual(parse_a1("Data!A1:C10"), Range("Data", 1, 1, 3, 10))

    def test_quoted_sheet(self):
        self.assertEqual(parse_a1("'My Sheet'!A1:B2").sheet, "My Sheet")

    def test_quoted_with_apostrophe(self):
        r = parse_a1("'Bob''s data'!A1")
        self.assertEqual(r.sheet, "Bob's data")

    def test_whole_columns_and_rows(self):
        self.assertEqual(parse_a1("Data!A:C"), Range("Data", 1, None, 3, None))
        self.assertEqual(parse_a1("Data!2:5"), Range("Data", None, 2, None, 5))

    def test_whole_sheet(self):
        self.assertEqual(parse_a1("Data"), Range("Data", None, None, None, None))
        self.assertEqual(parse_a1("'My Sheet'"), Range("My Sheet", None, None, None, None))
        self.assertEqual(parse_a1("Data!"), Range("Data", None, None, None, None))

    def test_normalises_reversed(self):
        self.assertEqual(parse_a1("C5:A1"), Range(None, 1, 1, 3, 5))

    def test_absolute_refs(self):
        self.assertEqual(parse_a1("$A$1:$B$2"), Range(None, 1, 1, 2, 2))

    def test_lowercase(self):
        self.assertEqual(parse_a1("data!a1:b2"), Range("data", 1, 1, 2, 2))

    def test_invalid(self):
        for bad in ("", "  ", None, "A1:B2:C3", "A1:B", "1:B2", "Data!A1:", "My Sheet!A1", "'unterminated!A1",
                    "'a'b!A1", "''!A1", "A1\nB2", "Data!ZZZZ1", "Data!A0", "Data!A99999999999", "5", "A1:" + "9" * 20,
                    "x" * 300, "Data!A1;B2", "Data!AAAA1", "'x'!A", "!A1"):
            with self.assertRaises(A1Error, msg=repr(bad)):
                parse_a1(bad)

    def test_column_beyond_zzz_rejected(self):
        with self.assertRaises(A1Error):
            parse_a1("A1:ZZZZ1")

    def test_bare_col_is_a_sheet_name(self):
        self.assertEqual(parse_a1("AB").sheet, "AB")


class TestFormat(unittest.TestCase):
    def test_roundtrip(self):
        for t in ("Data!A1:C10", "A1", "Data!A:C", "Data!2:5", "'My Sheet'!B2", "Data", "'Bob''s'!A1:B2"):
            self.assertEqual(format_a1(parse_a1(t)), t)

    def test_quote_sheet(self):
        self.assertEqual(quote_sheet("Data"), "Data")
        self.assertEqual(quote_sheet("My Sheet"), "'My Sheet'")
        self.assertEqual(quote_sheet("A1"), "'A1'")
        self.assertEqual(quote_sheet("it's"), "'it''s'")
        self.assertEqual(quote_sheet("1abc"), "'1abc'")

    def test_dims(self):
        r = parse_a1("Data!B2:D5")
        self.assertEqual(dims(r), (4, 3))
        self.assertEqual(cell_count(r), 12)
        with self.assertRaises(A1Error):
            dims(parse_a1("Data!A:C"))
        with self.assertRaises(A1Error):
            dims(parse_a1("Data"))


class TestTitle(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate_sheet_title("Q1 Budget"), "Q1 Budget")

    def test_bad(self):
        for bad in ("", " x", "x ", "a[b", "a:b", "a/b", "a\\b", "a?b", "a*b", "x" * 101, "a\nb", None, 5, "'q", "q'"):
            with self.assertRaises(A1Error, msg=repr(bad)):
                validate_sheet_title(bad)


if __name__ == "__main__":
    unittest.main()
