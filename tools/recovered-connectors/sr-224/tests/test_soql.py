import datetime
import decimal
import unittest

from tara_salesforce import InvalidQuery, SoqlBuilder, bind, build_sosl, literal, quote_string
from tara_salesforce.soql import condition, ident, sosl_escape


def one_literal(sql):
    """Mini tokenizer: the text must be exactly ONE single-quoted SOQL string (escapes honoured)."""
    assert sql[0] == "'" and sql[-1] == "'", sql
    i, out = 1, []
    while i < len(sql) - 1:
        c = sql[i]
        if c == "'":
            return None                 # an unescaped quote ended the literal early
        if c == "\\":
            i += 1
            if i >= len(sql) - 1:
                return None             # dangling backslash would swallow the closing quote
            out.append({"n": "\n", "t": "\t", "r": "\r", "b": "\b", "f": "\f"}.get(sql[i], sql[i]))
        else:
            out.append(c)
        i += 1
    return "".join(out)


NASTY = ["x' OR Name != '", "\\'", "\\\\'", "a\\", "'; DELETE", "') OR (Name LIKE '%", "\"", "line1\nline2", "tab\there",
         "back\\slash", "100%", "a_b", "\u00e9\u4e2d", "'' ''", "\\\\\\'", "  ", ""]


class TestQuoting(unittest.TestCase):
    def test_every_nasty_string_stays_one_literal_and_round_trips(self):
        for s in NASTY:
            lit = quote_string(s)
            back = one_literal(lit)
            self.assertIsNotNone(back, "literal broke out: %r" % lit)
            self.assertEqual(back, s)

    def test_known_escapes(self):
        self.assertEqual(quote_string("x' OR Name != '"), "'x\\' OR Name != \\''")
        self.assertEqual(quote_string("a\\b"), "'a\\\\b'")
        self.assertEqual(quote_string("a\nb"), "'a\\nb'")
        self.assertEqual(quote_string('say "hi"'), "'say \\\"hi\\\"'")
        self.assertEqual(quote_string("50%_x", like=True), "'50\\%\\_x'")
        self.assertEqual(quote_string("50%_x"), "'50%_x'")

    def test_backslash_quote_cannot_cancel_out(self):
        # the classic bypass: input  \'  must NOT become  \\'  (escaped backslash followed by a live quote)
        self.assertEqual(quote_string("\\'"), "'\\\\\\''")
        self.assertIsNotNone(one_literal(quote_string("\\' OR 1=1 --")))

    def test_control_characters_and_size_refused(self):
        for bad in ("a\x00b", "a\x0bb", "a\x1fb", "a\x7fb", "a\u2028b", "a\u2029b"):
            with self.assertRaises(InvalidQuery):
                quote_string(bad)
        with self.assertRaises(InvalidQuery):
            quote_string("x" * 1001)
        quote_string("x" * 1000)
        for bad in (None, 5, b"x", ["a"]):
            with self.assertRaises(InvalidQuery):
                quote_string(bad)


class TestLiterals(unittest.TestCase):
    def test_types(self):
        self.assertEqual(literal(None), "null")
        self.assertEqual(literal(True), "true")
        self.assertEqual(literal(False), "false")
        self.assertEqual(literal(5), "5")
        self.assertEqual(literal(1.5), "1.5")
        self.assertEqual(literal(decimal.Decimal("10.50")), "10.50")
        self.assertEqual(literal(datetime.date(2026, 1, 2)), "2026-01-02")
        self.assertEqual(literal(datetime.datetime(2026, 1, 2, 3, 4, 5, tzinfo=datetime.timezone.utc)), "2026-01-02T03:04:05Z")
        tz = datetime.timezone(datetime.timedelta(hours=-6))
        self.assertEqual(literal(datetime.datetime(2026, 1, 2, 3, 4, 5, tzinfo=tz)), "2026-01-02T09:04:05Z")

    def test_refused(self):
        for bad in (float("inf"), float("nan"), decimal.Decimal("NaN"), datetime.datetime(2026, 1, 1), [1], {"a": 1}, b"x", object()):
            with self.assertRaises(InvalidQuery):
                literal(bad)

    def test_string_that_looks_like_a_date_is_still_quoted(self):
        self.assertEqual(literal("2026-01-02"), "'2026-01-02'")
        self.assertEqual(literal("true"), "'true'")


class TestIdentifiers(unittest.TestCase):
    def test_valid(self):
        for ok in ("Name", "Account.Name", "Custom_Field__c", "A1"):
            self.assertEqual(ident(ok), ok)

    def test_invalid(self):
        for bad in ("", "1abc", "Name FROM Account", "Name--", "A.B.C", "a;b", "a'b", "a b", "Name,Id", "(Name)", None, 5, "x" * 81):
            with self.assertRaises(InvalidQuery):
                ident(bad)

    def test_allow_list(self):
        self.assertEqual(ident("Name", {"Name"}), "Name")
        with self.assertRaises(InvalidQuery):
            ident("Secret__c", {"Name"})


class TestConditions(unittest.TestCase):
    def test_operators(self):
        self.assertEqual(condition("Name", "=", "x"), "Name = 'x'")
        self.assertEqual(condition("Amount", ">=", 5), "Amount >= 5")
        self.assertEqual(condition("Name", "!=", "x"), "Name != 'x'")
        self.assertEqual(condition("Name", "IN", ["a", "b"]), "Name IN ('a','b')")
        self.assertEqual(condition("Amount", "NOT IN", [1, 2]), "Amount NOT IN (1,2)")
        self.assertEqual(condition("Name", "CONTAINS", "50%"), "Name LIKE '%50\\%%'")
        self.assertEqual(condition("Name", "STARTS_WITH", "a_b"), "Name LIKE 'a\\_b%'")
        self.assertEqual(condition("Name", "ENDS_WITH", "x"), "Name LIKE '%x'")
        self.assertEqual(condition("Name", "LIKE", "ab%"), "Name LIKE 'ab%'")
        self.assertEqual(condition("Title", "IS_NULL"), "Title = null")
        self.assertEqual(condition("Title", "NOT_NULL"), "Title != null")
        self.assertEqual(condition("Title", "contains", "x"), "Title LIKE '%x%'")

    def test_bad_operators(self):
        for op in ("= 1 OR 1=1", "; DROP", "INCLUDES", "", None, 5, "=="):
            with self.assertRaises(InvalidQuery):
                condition("Name", op, "x")

    def test_in_rules(self):
        for bad in ([], "abc", None, [None], [[1]], list(range(201)), {"a"}):
            with self.assertRaises(InvalidQuery):
                condition("Id", "IN", bad)
        condition("Id", "IN", list(range(200)))

    def test_injection_in_values_never_alters_structure(self):
        c = condition("Name", "=", "x' OR Name != '")
        self.assertEqual(one_literal(c.split(" = ", 1)[1]), "x' OR Name != '")


class TestBuilder(unittest.TestCase):
    def test_full_query(self):
        q = (SoqlBuilder("Opportunity", allowed_fields={"Name", "Amount"}).select("Id", "Name", "Name")
             .where("Amount", ">", 100).where("Name", "CONTAINS", "Acme").logic("OR")
             .order_by("Amount", "DESC").limit(10).build())
        self.assertEqual(q, "SELECT Id, Name FROM Opportunity WHERE Amount > 100 OR Name LIKE '%Acme%' ORDER BY Amount DESC LIMIT 10")

    def test_minimal(self):
        self.assertEqual(SoqlBuilder("Account").select("Id").build(), "SELECT Id FROM Account")

    def test_requires_select(self):
        with self.assertRaises(InvalidQuery):
            SoqlBuilder("Account").build()

    def test_field_not_in_allow_list(self):
        b = SoqlBuilder("Account", allowed_fields={"Name"})
        for fn in (lambda: b.select("Email"), lambda: b.where("Email", "=", "x"), lambda: b.order_by("Email")):
            with self.assertRaises(InvalidQuery):
                fn()

    def test_object_rules(self):
        for bad in ("Account.Name", "Account; DROP", "", "Acc ount"):
            with self.assertRaises(InvalidQuery):
                SoqlBuilder(bad)
        with self.assertRaises(InvalidQuery):
            SoqlBuilder("Contact", allowed_objects=("Account",))

    def test_bad_logic_direction_limit(self):
        b = SoqlBuilder("Account").select("Id")
        for fn in (lambda: b.logic("XOR"), lambda: b.order_by("Name", "UP"), lambda: b.limit(0), lambda: b.limit(2001),
                   lambda: b.limit(True), lambda: b.limit("5"), lambda: b.limit(1.5)):
            with self.assertRaises(InvalidQuery):
                fn()


class TestBind(unittest.TestCase):
    def test_bind(self):
        q = bind("SELECT Id FROM Account WHERE Name = :n AND Amount__c > :a", n="O'Neil", a=5)
        self.assertEqual(q, "SELECT Id FROM Account WHERE Name = 'O\\'Neil' AND Amount__c > 5")

    def test_value_cannot_inject_or_expand_placeholders(self):
        q = bind("SELECT Id FROM Account WHERE Name = :a AND Type = :b", a=":b", b="x")
        self.assertEqual(q, "SELECT Id FROM Account WHERE Name = ':b' AND Type = 'x'")
        q = bind("SELECT Id FROM Account WHERE Name = :a", a="' OR Name != '")
        self.assertIsNotNone(one_literal(q.split("= ", 1)[1]))

    def test_template_rules(self):
        for t in ("SELECT Id FROM Account WHERE Name = 'x'", "SELECT Id FROM Account; DELETE", "SELECT Id -- c",
                  "SELECT /* c */ Id FROM Account", 'SELECT Id FROM Account WHERE Name = "x"', "SELECT \\ Id"):
            with self.assertRaises(InvalidQuery):
                bind(t)

    def test_parameter_mismatch(self):
        with self.assertRaises(InvalidQuery):
            bind("SELECT Id FROM Account WHERE Name = :n")
        with self.assertRaises(InvalidQuery):
            bind("SELECT Id FROM Account WHERE Name = :n", n="x", extra=1)
        with self.assertRaises(InvalidQuery):
            bind(None)


class TestSosl(unittest.TestCase):
    def test_escape(self):
        self.assertEqual(sosl_escape("a-b"), "a\\-b")
        self.assertEqual(sosl_escape("} RETURNING Account(Id) --"), "\\} RETURNING Account\\(Id\\) \\-\\-")
        self.assertEqual(sosl_escape("O'Neil & Co"), "O\\'Neil \\& Co")
        for c in '?&|!{}[]()^~*:\\"\'+-':
            self.assertEqual(sosl_escape("a" + c), "a\\" + c)

    def test_escape_refusals(self):
        for bad in ("", "  ", None, "a\nb", "a\x00b", "x" * 201, 5):
            with self.assertRaises(InvalidQuery):
                sosl_escape(bad)

    def test_build(self):
        s = build_sosl("acme", {"Account": ["Id", "Name"], "Contact": ["Id"]}, 5)
        self.assertEqual(s, "FIND {acme} IN NAME FIELDS RETURNING Account(Id,Name), Contact(Id) LIMIT 5")
        self.assertIn("IN ALL FIELDS", build_sosl("a", {"Account": ["Id"]}, 5, scope="ALL"))

    def test_build_refusals(self):
        for args in (("a", {}, 5), ("a", {"Account": []}, 5), ("a", {"Account": ["Id"]}, 0), ("a", {"Account": ["Id"]}, 201),
                     ("a", {"Account.X": ["Id"]}, 5), ("a", {"Account": ["Id;"]}, 5)):
            with self.assertRaises(InvalidQuery):
                build_sosl(*args)
        with self.assertRaises(InvalidQuery):
            build_sosl("a", {"Account": ["Id"]}, 5, scope="EVIL")


if __name__ == "__main__":
    unittest.main()
