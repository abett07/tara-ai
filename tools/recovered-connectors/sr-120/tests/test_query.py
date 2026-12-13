import unittest

from tests.helpers import ALICE
from tara_outlook.query import build_filter, build_search, odata_str, utc_time, valid_address


class Filter(unittest.TestCase):
    def test_quote_escaping(self):
        self.assertEqual(odata_str("O'Brien"), "'O''Brien'")
        self.assertEqual(odata_str("a' or 1 eq 1 or 'b"), "'a'' or 1 eq 1 or ''b'")

    def test_rejects_control_and_empty(self):
        for bad in ("", "a\nb", "x\x00", None, 5, "x" * 300):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                odata_str(bad)

    def test_subject_injection_stays_inside_literal(self):
        f, _o = build_filter(subject_contains="x') or (isRead eq true")
        self.assertEqual(f.count("contains(subject,'x'') or (isRead eq true')"), 1)

    def test_orderby_needs_received_filter_first(self):
        f, o = build_filter(is_read=False)
        self.assertEqual(o, "receivedDateTime desc")
        self.assertTrue(f.startswith("receivedDateTime ge 1900-01-01T00:00:00Z and isRead eq false"))

    def test_time_clauses_first_in_order(self):
        f, o = build_filter(received_after="2026-12-01", received_before="2026-12-05T00:00:00Z", has_attachments=True)
        self.assertEqual(f, "receivedDateTime ge 2026-12-01T00:00:00Z and receivedDateTime lt 2026-12-05T00:00:00Z and hasAttachments eq true")

    def test_conversation_filter_has_no_orderby(self):
        f, o = build_filter(conversation_id="AAQk=abc")
        self.assertEqual((f, o), ("conversationId eq 'AAQk=abc'", None))

    def test_no_orderby_when_not_newest_first(self):
        self.assertEqual(build_filter(newest_first=False), (None, None))

    def test_importance_and_from(self):
        f, _ = build_filter(importance="high", from_address=ALICE.upper())
        self.assertIn("importance eq 'high'", f)
        self.assertIn("from/emailAddress/address eq '%s'" % ALICE, f)
        with self.assertRaises(ValueError):
            build_filter(importance="high' or 1 eq 1")

    def test_bool_types(self):
        with self.assertRaises(ValueError):
            build_filter(is_read="false")

    def test_utc_time_validation(self):
        self.assertEqual(utc_time("2026-12-01"), "2026-12-01T00:00:00Z")
        for bad in ("2026-13-01", "2026-12-01T10:00:00", "2026-02-30", "tomorrow", None, "2026-12-01T10:00:00+01:00"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                utc_time(bad)


class Search(unittest.TestCase):
    def test_simple(self):
        self.assertEqual(build_search("quarterly report"), '"quarterly report"')

    def test_quotes_and_backslashes_cannot_escape(self):
        q = build_search('x" OR from:boss@example.test \\" y')
        inner = q[1:-1]
        self.assertTrue(q.startswith('"') and q.endswith('"'))
        self.assertNotIn('"', inner)
        self.assertNotIn("\\", inner)
        self.assertNotIn("from:", inner)       # the ':' is dropped, so no property operator is created
        self.assertIn("or", inner.split())     # operator lowercased: an ordinary word now

    def test_operators_neutralised(self):
        inner = build_search("a AND b OR c NOT d NEAR e")[1:-1].split()
        for op in ("AND", "OR", "NOT", "NEAR"):
            self.assertNotIn(op, inner)

    def test_leading_minus_plus_stripped(self):
        self.assertEqual(build_search("-secret +x"), '"secret x"')

    def test_parens_wildcards_removed(self):
        self.assertEqual(build_search("(a)* b~2"), '"a b 2"')

    def test_properties_validated(self):
        q = build_search(from_address=ALICE, to_address="Bob@Example.test", has_attachments=True, subject_words="Invoice Dec")
        self.assertEqual(q, '"from:%s to:bob@example.test subject:Invoice subject:Dec hasattachment:true"' % ALICE)
        with self.assertRaises(ValueError):
            build_search(from_address='a@b.test" OR x')
        with self.assertRaises(ValueError):
            build_search(from_address="Name <a@b.test>")

    def test_needs_a_term_and_length_cap(self):
        for kw in ({}, {"text": ""}, {"text": '"" \\'}, {"text": 5}):
            with self.subTest(kw=kw), self.assertRaises(ValueError):
                build_search(**kw)
        with self.assertRaises(ValueError):
            build_search(" ".join(["w" * 60] * 5), from_address=ALICE, subject_words="x " * 10 + "y" * 70)

    def test_word_limits(self):
        inner = build_search(" ".join("w%d" % i for i in range(40)))[1:-1].split()
        self.assertEqual(len(inner), 12)


class Address(unittest.TestCase):
    def test_valid(self):
        self.assertEqual(valid_address(" Alice.O'Neil+x@Example.TEST "), "alice.o'neil+x@example.test")

    def test_invalid(self):
        for bad in ("", "a", "a@b", "a@@b.com", "a b@c.com", "a@b.com\nbcc:x@y.com", "Al <a@b.com>", "a@b.com;c@d.com",
                    "a..b@c.com", "a@b.c", 5, None, "x" * 70 + "@a.com", "a@-.com\r"):
            with self.subTest(bad=bad), self.assertRaises(ValueError):
                valid_address(bad)


if __name__ == "__main__":
    unittest.main()
