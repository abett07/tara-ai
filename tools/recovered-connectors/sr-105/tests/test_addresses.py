import unittest

from tests.helpers import AGENT  # noqa: F401
from tara_agentmail.addresses import address_list, domain_of, parse_header_addresses, valid_address, valid_host
from tara_agentmail.errors import BadRequest


class Addr(unittest.TestCase):
    def test_valid_lowercased(self):
        self.assertEqual(valid_address(" Bob@Example.TEST "), "bob@example.test")

    def test_plus_and_dots(self):
        self.assertEqual(valid_address("a.b+tag@sub.example.test"), "a.b+tag@sub.example.test")

    def test_rejects_display_name_and_brackets(self):
        for bad in ("Bob <bob@example.test>", "<bob@example.test>", "bob@example.test, eve@example.test"):
            with self.subTest(bad=bad):
                with self.assertRaises(BadRequest):
                    valid_address(bad)

    def test_rejects_header_injection(self):
        for bad in ("bob@example.test\r\nBcc: eve@example.test", "bob@example.test\nX: y", "bo\tb@example.test"):
            with self.subTest(bad=bad):
                with self.assertRaises(BadRequest):
                    valid_address(bad)

    def test_rejects_malformed(self):
        for bad in ("", "nodomain", "@example.test", "a@b", "a@@b.test", "a b@example.test", 5, None, "x" * 300 + "@a.test"):
            with self.subTest(bad=bad):
                with self.assertRaises(BadRequest):
                    valid_address(bad)

    def test_list_dedupes_and_caps(self):
        self.assertEqual(address_list(["A@x.test", "a@x.test", "b@x.test"]), ["a@x.test", "b@x.test"])
        with self.assertRaises(BadRequest):
            address_list(["a%d@x.test" % i for i in range(30)], 5)

    def test_list_must_be_list(self):
        with self.assertRaises(BadRequest):
            address_list("a@x.test")

    def test_host_validation(self):
        self.assertEqual(valid_host("IMAP.Example.test"), "imap.example.test")
        for bad in ("a b", "http://x.test", "x.test/path", "x.test:993", "", "-x.test"):
            with self.subTest(bad=bad):
                with self.assertRaises(BadRequest):
                    valid_host(bad)

    def test_parse_header_drops_invalid(self):
        addrs, names = parse_header_addresses(['Bob <bob@example.test>, garbage, "x" <not valid@x>'])
        self.assertEqual(addrs, ["bob@example.test"])
        self.assertEqual(names, ["Bob"])

    def test_parse_header_never_raises(self):
        addrs, names = parse_header_addresses([None, 5])
        self.assertEqual(addrs, [])

    def test_domain_of(self):
        self.assertEqual(domain_of("a@b.test"), "b.test")


if __name__ == "__main__":
    unittest.main()
