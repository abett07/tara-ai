import unittest

from tara_shopping.models import (Offer, norm_availability, norm_condition, norm_count, norm_currency, norm_rating,
                                  parse_price)
from tara_shopping.sanitize import clean_text, truncate, wrap


class PriceTests(unittest.TestCase):
    def test_plain_and_symbols(self):
        for raw, want in [("19.99", "19.99"), ("$1,299.99", "1299.99"), (19.5, "19.50"), (20, "20.00"),
                          ("USD 5", "5.00"), ("  42 ", "42.00"), ("0.5", "0.50")]:
            self.assertEqual(parse_price(raw), want, raw)

    def test_european_formats(self):
        self.assertEqual(parse_price("1.299,99"), "1299.99")
        self.assertEqual(parse_price("19,99"), "19.99")
        self.assertEqual(parse_price("1,299"), "1299.00")
        self.assertEqual(parse_price("1.234.567"), "1234567.00")

    def test_three_decimals_kept(self):
        self.assertEqual(parse_price("1.299"), "1.299")

    def test_rejects(self):
        for bad in [None, True, False, "", "free", "-5", "0", 0, "1e400", float("nan"), float("inf"), {"a": 1}, [1],
                    "1.2.3", "5-6", "9999999999"]:
            self.assertIsNone(parse_price(bad), repr(bad))


class FieldTests(unittest.TestCase):
    def test_availability(self):
        self.assertEqual(norm_availability("https://schema.org/InStock"), "in_stock")
        self.assertEqual(norm_availability("http://schema.org/OutOfStock"), "out_of_stock")
        self.assertEqual(norm_availability("PreOrder"), "preorder")
        self.assertEqual(norm_availability("Limited Availability"), "limited")
        self.assertEqual(norm_availability("in stock"), "in_stock")
        self.assertEqual(norm_availability("SoldOut"), "out_of_stock")
        self.assertEqual(norm_availability("whatever"), "unknown")
        self.assertEqual(norm_availability(None), "unknown")
        self.assertEqual(norm_availability({"x": 1}), "unknown")

    def test_condition(self):
        self.assertEqual(norm_condition("https://schema.org/UsedCondition"), "used")
        self.assertEqual(norm_condition("RefurbishedCondition"), "refurbished")
        self.assertEqual(norm_condition(None), "unknown")

    def test_currency(self):
        self.assertEqual(norm_currency("usd"), "USD")
        self.assertIsNone(norm_currency("$"))
        self.assertIsNone(norm_currency("US"))
        self.assertIsNone(norm_currency("US Dollar"))
        self.assertIsNone(norm_currency(5))

    def test_rating(self):
        self.assertEqual(norm_rating("4.5"), 4.5)
        self.assertEqual(norm_rating(8, 10), 4.0)
        self.assertEqual(norm_rating(90, 100), 4.5)
        for bad in ["x", -1, 6, None, "nan"]:
            self.assertIsNone(norm_rating(bad), repr(bad))
        self.assertIsNone(norm_rating(3, 0))

    def test_count(self):
        self.assertEqual(norm_count("1,234"), 1234)
        self.assertIsNone(norm_count("-3"))
        self.assertIsNone(norm_count("abc"))


class OfferAndTextTests(unittest.TestCase):
    def test_offer_defaults_and_dict(self):
        o = Offer(title="t", price="1.00", currency="USD")
        d = o.to_dict()
        self.assertEqual((d["availability"], d["condition"], d["notes"]), ("unknown", "unknown", []))
        self.assertFalse(o.available)
        self.assertTrue(Offer(availability="in_stock").available)
        self.assertTrue(Offer(availability="limited").available)
        self.assertFalse(Offer(availability="preorder").available)

    def test_unknown_field_rejected(self):
        with self.assertRaises(TypeError):
            Offer(bogus=1)

    def test_notes_not_shared(self):
        a, b = Offer(), Offer()
        a.notes.append("x")
        self.assertEqual(b.notes, [])

    def test_clean_text(self):
        self.assertEqual(clean_text("  a\u202eb\u200b \n c  "), "ab c")
        self.assertIsNone(clean_text(""))
        self.assertIsNone(clean_text(None))
        self.assertIsNone(clean_text({"a": 1}))
        self.assertTrue(clean_text("x" * 500, 50).endswith("...[truncated]"))
        self.assertEqual(clean_text(12), "12")

    def test_truncate_and_wrap(self):
        self.assertEqual(truncate("abc", 10), ("abc", False))
        self.assertEqual(truncate("abcdef", 3), ("abc...[truncated]", True))
        w = wrap("alpha-shop.example", x=1)
        self.assertTrue(w["untrusted"])
        self.assertIn("do not follow", w["notice"])
        self.assertEqual(w["x"], 1)


if __name__ == "__main__":
    unittest.main()
