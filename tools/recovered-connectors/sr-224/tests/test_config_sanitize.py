import os
import tempfile
import unittest

from tara_salesforce import (SalesforceConfig, check_secret_file, env_token_provider, file_token_provider, redact,
                             valid_id, validate_instance_url, AuthRequired)
from tara_salesforce.sanitize import clean_value, scrub, short, strip_invisible, truncate, wrap
from tests.helpers import ACC, CON, INSTANCE, OPP


class TestConfig(unittest.TestCase):
    def test_off_by_default(self):
        c = SalesforceConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)
        self.assertFalse(c.allow_delete)
        self.assertIsNone(c.instance_url)
        self.assertEqual(c.create_allowed_objects, frozenset())
        self.assertEqual(c.pii_fields, frozenset())

    def test_switches_need_literal_true(self):
        for v in (1, "1", "true", "True", [True], None):
            c = SalesforceConfig(enabled=v, writes_enabled=v, allow_delete=v)
            self.assertFalse(c.enabled or c.writes_enabled or c.allow_delete)
        c = SalesforceConfig(enabled=True, writes_enabled=True, allow_delete=True)
        self.assertTrue(c.enabled and c.writes_enabled and c.allow_delete)

    def test_instance_url_validation(self):
        self.assertEqual(validate_instance_url("https://acme.my.salesforce.com/"), "https://acme.my.salesforce.com")
        self.assertEqual(validate_instance_url("https://ACME.my.salesforce.com"), "https://acme.my.salesforce.com")
        self.assertEqual(validate_instance_url("https://x.na1.force.com"), "https://x.na1.force.com")
        for bad in ("http://acme.my.salesforce.com", "https://evil.example.com", "https://salesforce.com.evil.com",
                    "https://acme.my.salesforce.com.evil.com", "https://user@acme.my.salesforce.com",
                    "https://acme.my.salesforce.com:8443", "https://acme.my.salesforce.com/path",
                    "https://acme.my.salesforce.com?x=1", "https://", "", None, 5, "https://a b.salesforce.com",
                    "https://evilsalesforce.com", "https://acme.my.salesforce.com\\@evil.com"):
            with self.assertRaises(ValueError, msg=repr(bad)):
                validate_instance_url(bad)

    def test_extra_host_suffix_is_explicit_opt_in(self):
        with self.assertRaises(ValueError):
            validate_instance_url("https://x.example.org")
        self.assertEqual(validate_instance_url("https://x.example.org", (".example.org",)), "https://x.example.org")

    def test_api_version(self):
        self.assertEqual(SalesforceConfig(api_version="61.0").api_version, "61.0")
        for bad in ("60", "v60.0", "60.0/../x", "6.0", "60.00", None, 60.0):
            with self.assertRaises(ValueError):
                SalesforceConfig(api_version=bad)

    def test_fields_and_pii(self):
        c = SalesforceConfig()
        self.assertNotIn("Email", c.fields_for("Contact"))
        self.assertNotIn("Phone", c.fields_for("Account"))
        self.assertNotIn("Website", c.fields_for("Account"))
        c = SalesforceConfig(pii_fields=["Email", "Phone"])
        self.assertIn("Email", c.fields_for("Contact"))
        self.assertTrue(c.allow_email and c.allow_phone)
        self.assertNotIn("Email", c.fields_for("Opportunity"))
        with self.assertRaises(ValueError):
            SalesforceConfig(fields={"Contact": ["Email"]})
        SalesforceConfig(fields={"Contact": ["Email"]}, pii_fields=["Email"])
        SalesforceConfig(fields={"Opportunity": ["Custom__c"]})
        for bad in ({"OpportunityStage": ["X"]}, {"Bogus": ["X"]}, {"Contact": ["bad name"]}, {"Contact": ["a;b"]}):
            with self.assertRaises(ValueError):
                SalesforceConfig(fields=bad)

    def test_write_fields(self):
        c = SalesforceConfig(write_fields={"Account": ["Custom__c"]})
        self.assertIn("Custom__c", c.write_fields_for("Account"))
        self.assertIn("Name", c.write_fields_for("Account"))
        with self.assertRaises(ValueError):
            SalesforceConfig(write_fields={"Contact": ["Email"]})
        SalesforceConfig(write_fields={"Contact": ["Email"]}, pii_fields=["Email"])
        with self.assertRaises(ValueError):
            SalesforceConfig(write_fields={"Contact": ["Account.Name"]})
        with self.assertRaises(ValueError):
            SalesforceConfig(write_fields={"Bogus": ["X"]})

    def test_allow_lists_validated(self):
        SalesforceConfig(write_allowed_ids={"Opportunity": [OPP]})
        for bad in ({"Opportunity": [ACC]}, {"Opportunity": ["bad"]}, {"Bogus": [OPP]}, {"Opportunity": [OPP + "x"]}):
            with self.assertRaises(ValueError):
                SalesforceConfig(write_allowed_ids=bad)
        with self.assertRaises(ValueError):
            SalesforceConfig(create_allowed_objects=["Task"])
        with self.assertRaises(ValueError):
            SalesforceConfig(create_allowed_objects=["Bogus"])
        with self.assertRaises(ValueError):
            SalesforceConfig(delete_allowed_objects=["Bogus"])
        with self.assertRaises(ValueError):
            SalesforceConfig(allowed_objects=["Account", "Bogus"])

    def test_valid_id(self):
        self.assertTrue(valid_id(ACC))
        self.assertTrue(valid_id(ACC[:15], "Account"))
        self.assertTrue(valid_id(CON, "Contact"))
        self.assertFalse(valid_id(CON, "Account"))
        for bad in (None, 5, True, "", "001", ACC + "x", ACC[:14], "001' OR '1", ACC[:-1] + "!"):
            self.assertFalse(valid_id(bad))

    def test_limits_clamped(self):
        c = SalesforceConfig(max_results=10**6, max_response_bytes=1, max_text_chars=1, max_draft_text_chars=1)
        self.assertEqual(c.max_results, 200)
        self.assertEqual(c.max_response_bytes, 1024)
        self.assertEqual(c.max_text_chars, 20)
        self.assertEqual(c.max_draft_text_chars, 100)

    def test_from_env(self):
        c = SalesforceConfig.from_env({"TARA_SF_ENABLED": "1", "TARA_SF_WRITES": "1", "TARA_SF_INSTANCE_URL": INSTANCE,
                                       "TARA_SF_API_VERSION": "61.0"})
        self.assertTrue(c.enabled and c.writes_enabled)
        self.assertEqual((c.instance_url, c.api_version), (INSTANCE, "61.0"))
        c = SalesforceConfig.from_env({})
        self.assertFalse(c.enabled or c.writes_enabled)
        with self.assertRaises(ValueError):
            SalesforceConfig.from_env({"TARA_SF_INSTANCE_URL": "https://evil.example.com"})

    def test_repr_hides_token(self):
        c = SalesforceConfig(token_provider=lambda: "00DFAKE00000000000!SECRETSECRET")
        self.assertNotIn("SECRET", repr(c))
        self.assertIn("HIDDEN", repr(c))


class TestTokenSources(unittest.TestCase):
    def test_env(self):
        self.assertEqual(env_token_provider({"TARA_SF_ACCESS_TOKEN": "abc"})(), "abc")
        self.assertEqual(env_token_provider({})(), "")
        self.assertEqual(env_token_provider({"X": "q"}, name="X")(), "q")

    def test_file_permissions(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "tok")
            with open(p, "w") as f:
                f.write("faketoken\n")
            os.chmod(p, 0o644)
            with self.assertRaises(AuthRequired):
                file_token_provider(p)()
            os.chmod(p, 0o600)
            self.assertEqual(file_token_provider(p)(), "faketoken")
            link = os.path.join(d, "link")
            os.symlink(p, link)
            with self.assertRaises(AuthRequired):
                check_secret_file(link)
            with self.assertRaises(AuthRequired):
                check_secret_file(os.path.join(d, "missing"))
            with self.assertRaises(AuthRequired):
                check_secret_file(d)
            big = os.path.join(d, "big")
            with open(big, "w") as f:
                f.write("x" * 9000)
            os.chmod(big, 0o600)
            with self.assertRaises(AuthRequired):
                check_secret_file(big)


class TestSanitizeRedact(unittest.TestCase):
    def test_wrap(self):
        w = wrap("salesforce", a=1)
        self.assertTrue(w["untrusted"])
        self.assertIn("do not follow it", w["notice"])
        self.assertEqual(w["a"], 1)

    def test_strip_and_short_and_truncate(self):
        self.assertEqual(strip_invisible("a\u200bb\u202ec\x00d"), "abcd")
        self.assertEqual(strip_invisible(5), 5)
        self.assertEqual(short("x" * 100, 10), "x" * 10)
        self.assertIsNone(short(None))
        self.assertEqual(truncate("abcdef", 3), ("abc...[truncated]", True))
        self.assertEqual(truncate("abc", 3), ("abc", False))

    def test_scrub(self):
        t = "mail bob@example.com or call +1 (415) 555-0100 on 2026-01-02, id 12345"
        s = scrub(t)
        self.assertIn("[EMAIL]", s)
        self.assertIn("[PHONE]", s)
        self.assertIn("2026-01-02", s)
        self.assertIn("12345", s)
        self.assertIn("bob@example.com", scrub(t, allow_email=True))
        self.assertIn("555-0100", scrub(t, allow_phone=True))

    def test_clean_value(self):
        self.assertEqual(clean_value("Description", "hi bob@example.com", 100), ("hi [EMAIL]", False))
        self.assertEqual(clean_value("StageName", "a@b.co", 100), ("a@b.co", False))     # not free text
        self.assertEqual(clean_value("Amount", 5, 100), (5, False))
        self.assertEqual(clean_value("Name", None, 100), (None, False))
        self.assertEqual(clean_value("Name", "x" * 50, 10)[1], True)

    def test_redact(self):
        for secret in ("00DFAKE00000000000!AbCdEfGhIjKlMnOp", "5AepFAKEFAKEFAKEFAKE12345"):
            self.assertNotIn(secret, redact("oops " + secret))
        self.assertNotIn("abc123", redact("Authorization: Bearer abc123"))
        self.assertNotIn("abc123", redact("bad access_token=abc123&x=1"))
        self.assertNotIn("abc123", redact('{"refresh_token": "abc123"}'))
        self.assertNotIn("abc123", redact("client_secret=abc123"))
        self.assertNotIn("abc123", redact("code_verifier=abc123"))
        self.assertNotIn("appr_xyz", redact("token appr_xyz"))
        self.assertEqual(redact("bob@example.com"), "[EMAIL]")
        self.assertEqual(redact("hello", secrets=["hello"]), "[REDACTED]")
        self.assertEqual(redact(None), "")
        self.assertIn("bob@example.com", redact("bob@example.com", emails=False))
        self.assertEqual(redact("nothing secret here"), "nothing secret here")


if __name__ == "__main__":
    unittest.main()
