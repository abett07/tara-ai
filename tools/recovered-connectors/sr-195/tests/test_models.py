import unittest
from decimal import Decimal

from tara_checkout import CardDataRejected, CheckoutConfig, InvalidInput, MerchantNotAllowed, Order, build_order, contains_card_data
from tests.helpers import CARD, M, items


def cfg(**kw):
    return CheckoutConfig(enabled=True, writes_enabled=True, merchants=[M, "beta-store.example"], **kw)


def mk(**kw):
    a = dict(merchant=M, currency="USD", items=items(), tax="1.60", shipping="5.00", return_policy="30 days",
             idempotency_key="key-000001")
    a.update(kw)
    return build_order(cfg(), **a)


class ModelTests(unittest.TestCase):
    def test_totals(self):
        o = mk()
        self.assertEqual((o.subtotal, o.tax, o.shipping, o.total), (Decimal("20.00"), Decimal("1.60"), Decimal("5.00"), Decimal("26.60")))

    def test_total_mismatch_rejected_and_match_accepted(self):
        with self.assertRaises(InvalidInput):
            mk(total="26.61")
        self.assertEqual(mk(total="26.60").total, Decimal("26.60"))

    def test_floats_and_extra_precision_rejected(self):
        for bad in (10.0, "10.001", "abc", "-1", "NaN", "Infinity", "1e3", None, True, "99999999"):
            it = items()
            it[0]["unit_price"] = bad
            with self.assertRaises(InvalidInput, msg=repr(bad)):
                mk(items=it)
        with self.assertRaises(InvalidInput):
            mk(tax=1.6)

    def test_zero_decimal_currency(self):
        it = items()
        it[0]["unit_price"] = "1000"
        self.assertEqual(mk(currency="JPY", items=it, tax="0", shipping="0").total, Decimal("2000"))
        it[0]["unit_price"] = "10.5"
        with self.assertRaises(InvalidInput):
            mk(currency="JPY", items=it)

    def test_bad_currency_and_quantity(self):
        for cur in ("usd", "$", "US", None, "USDX"):
            with self.assertRaises(InvalidInput):
                mk(currency=cur)
        for q in (0, -1, True, 1.5, "2", 10 ** 6):
            it = items()
            it[0]["qty"] = q
            with self.assertRaises(InvalidInput, msg=repr(q)):
                mk(items=it)

    def test_item_shape_and_counts(self):
        with self.assertRaises(InvalidInput):
            mk(items=[])
        with self.assertRaises(InvalidInput):
            mk(items="x")
        it = items()
        it[0]["extra"] = 1
        with self.assertRaises(InvalidInput):
            mk(items=it)
        with self.assertRaises(InvalidInput):
            build_order(CheckoutConfig(merchants=[M], max_items=2), M, "USD", items() * 3)

    def test_hash_covers_every_field(self):
        base = mk().order_hash
        self.assertEqual(base, mk().order_hash)

        def v(**kw):
            return mk(**kw).order_hash
        it = items(); it[0]["qty"] = 3
        it2 = items(); it2[0]["unit_price"] = "10.01"
        it3 = items(); it3[0]["title"] = "Widget 2"
        it4 = items(); it4[0]["url"] = "https://alpha-shop.example/p/2"
        it5 = items(); it5[0]["seller"] = "Other"
        it6 = items(); it6[0]["sku"] = "S1"
        variants = [v(tax="1.61"), v(shipping="5.01"), v(items=it), v(items=it2), v(items=it3), v(items=it4), v(items=it5),
                    v(items=it6), v(currency="EUR"), v(return_policy="none"), v(source_url="https://alpha-shop.example/p/9"),
                    v(idempotency_key="key-000002"), v(payment_ref="pm_other"), v(merchant="beta-store.example", items=[
                        dict(items()[0], url="https://beta-store.example/p/1")])]
        self.assertEqual(len(set(variants + [base])), len(variants) + 1)

    def test_merchant_and_url_allow_list(self):
        for m in ("evil.example", "evil-alpha-shop.example", "", None, "alpha-shop.example.evil.example"):
            with self.assertRaises(MerchantNotAllowed, msg=repr(m)):
                mk(merchant=m)
        it = items(); it[0]["url"] = "https://beta-store.example/p/1"
        with self.assertRaises(MerchantNotAllowed):
            mk(items=it)
        with self.assertRaises(MerchantNotAllowed):
            mk(source_url="https://beta-store.example/x")
        it = items(); it[0]["url"] = "https://www.alpha-shop.example/p/1"
        self.assertEqual(mk(items=it).merchant, M)

    def test_url_rules(self):
        for u in ("http://alpha-shop.example/p", "https://u:p@alpha-shop.example/p", "https://alpha-shop.example:8443/p",
                  "https://127.0.0.1/p", "https://alpha-shop.example/a b", "ftp://alpha-shop.example/", "", None):
            it = items(); it[0]["url"] = u
            with self.assertRaises((InvalidInput, MerchantNotAllowed), msg=repr(u)):
                mk(items=it)
        it = items(); it[0]["url"] = "https://Alpha-Shop.example/p/1?utm_source=x&b=2&a=1#frag"
        self.assertEqual(mk(items=it).items[0].url, "https://alpha-shop.example/p/1?a=1&b=2")

    def test_card_data_is_rejected_everywhere(self):
        for field in ("title", "sku", "seller"):
            it = items(); it[0][field] = "x " + CARD
            with self.assertRaises(CardDataRejected, msg=field):
                mk(items=it)
        it = items(); it[0]["url"] = "https://alpha-shop.example/p/1?c=4111111111111111"
        with self.assertRaises(CardDataRejected):
            mk(items=it)
        for kw in ({"return_policy": "card " + CARD}, {"idempotency_key": "4111111111111111"},
                   {"payment_ref": "4111111111111111"}, {"payment_ref": "4111-1111-1111-1111"}):
            with self.assertRaises((CardDataRejected, InvalidInput), msg=str(kw)):
                mk(**kw)
        it = items(); it[0]["title"] = "Widget cvv: 123"
        with self.assertRaises(CardDataRejected):
            mk(items=it)

    def test_card_detector_precision(self):
        self.assertTrue(contains_card_data("pay with 4111-1111-1111-1111 now"))
        self.assertTrue(contains_card_data("378282246310005"))
        self.assertTrue(contains_card_data("CVC 737"))
        self.assertTrue(contains_card_data("exp: 12/29"))
        self.assertFalse(contains_card_data("4111111111111112"))             # fails Luhn
        self.assertFalse(contains_card_data("order 12345 total 26.60 USD"))
        self.assertFalse(contains_card_data("1800000000123"))
        self.assertFalse(contains_card_data("4" * 25))                       # longer than any card number
        self.assertFalse(contains_card_data(None))

    def test_text_is_cleaned(self):
        it = items(); it[0]["title"] = "Wid\u202eget\x00   X\n" + "y" * 500
        o = mk(items=it)
        self.assertNotIn("\u202e", o.items[0].title)
        self.assertNotIn("\x00", o.items[0].title)
        self.assertTrue(o.items[0].title.endswith("[truncated]"))
        self.assertEqual(mk(return_policy=None).return_policy, "not stated")

    def test_canonical_round_trip(self):
        o = mk()
        self.assertEqual(Order.from_canonical(o.canonical()).order_hash, o.order_hash)

    def test_payment_ref_must_be_opaque_label(self):
        self.assertEqual(mk(payment_ref="pm_default").payment_ref, "pm_default")
        for bad in ("a b", "x" * 80, "", "12", "1234567890"):
            with self.assertRaises((InvalidInput, CardDataRejected), msg=bad):
                mk(payment_ref=bad)
        with self.assertRaises(InvalidInput):
            build_order(CheckoutConfig(merchants=[M], allowed_payment_refs=["pm_ok"]), M, "USD", items(), payment_ref="pm_x")


if __name__ == "__main__":
    unittest.main()
