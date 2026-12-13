import os
import stat
import tempfile
import unittest

from tara_crm import (AuthRequired, CrmConfig, PII_FIELDS, env_token_provider, file_token_provider)


class TestConfig(unittest.TestCase):
    def test_off_by_default(self):
        c = CrmConfig()
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)

    def test_flags_need_literal_true(self):
        c = CrmConfig(enabled="1", writes_enabled=1)
        self.assertFalse(c.enabled)
        self.assertFalse(c.writes_enabled)

    def test_repr_hides_token(self):
        c = CrmConfig(token_provider=lambda: "pat-na1-SECRETSECRETSECRET")
        self.assertNotIn("SECRET", repr(c))
        self.assertIn("HIDDEN", repr(c))

    def test_default_fields_have_no_pii(self):
        c = CrmConfig()
        for t in ("contact", "company", "deal", "note"):
            self.assertFalse(set(c.fields_for(t)) & PII_FIELDS, t)

    def test_pii_opt_in_applies_to_contact_and_company_only(self):
        c = CrmConfig(pii_fields=["email"])
        self.assertIn("email", c.fields_for("contact"))
        self.assertIn("email", c.fields_for("company"))
        self.assertNotIn("email", c.fields_for("deal"))
        self.assertNotIn("email", c.fields_for("note"))
        self.assertTrue(c.allow_email)
        self.assertFalse(c.allow_phone)

    def test_phone_flag(self):
        self.assertTrue(CrmConfig(pii_fields=["mobilephone"]).allow_phone)

    def test_extra_fields(self):
        c = CrmConfig(fields={"deal": ["hs_priority"]})
        self.assertIn("hs_priority", c.fields_for("deal"))
        self.assertEqual(len(c.fields_for("deal")), len(set(c.fields_for("deal"))))

    def test_pii_in_extra_fields_rejected(self):
        with self.assertRaises(ValueError):
            CrmConfig(fields={"contact": ["email"]})
        CrmConfig(fields={"contact": ["email"]}, pii_fields=["email"])   # explicit opt-in is fine

    def test_bad_field_names_rejected(self):
        for bad in ("Email", "a b", "x;drop", "", "1abc"):
            with self.assertRaises(ValueError):
                CrmConfig(fields={"deal": [bad]})
        with self.assertRaises(ValueError):
            CrmConfig(pii_fields=["Bad Name"])

    def test_notes_fields_cannot_be_extended(self):
        with self.assertRaises(ValueError):
            CrmConfig(fields={"note": ["x"]})
        with self.assertRaises(ValueError):
            CrmConfig(fields={"owner": ["x"]})

    def test_allowed_objects_validated(self):
        with self.assertRaises(ValueError):
            CrmConfig(allowed_objects=["contact", "owner"])

    def test_write_allowed_ids_validated(self):
        with self.assertRaises(ValueError):
            CrmConfig(write_allowed_ids={"note": ["1"]})
        with self.assertRaises(ValueError):
            CrmConfig(write_allowed_ids={"deal": ["../x"]})
        c = CrmConfig(write_allowed_ids={"deal": [12, "13"]})
        self.assertEqual(c.write_allowed_ids["deal"], frozenset(["12", "13"]))

    def test_limits_are_clamped(self):
        c = CrmConfig(max_results=10 ** 6, max_response_bytes=10 ** 12, max_draft_note_chars=10 ** 9)
        self.assertEqual(c.max_results, 100)
        self.assertEqual(c.max_response_bytes, 16 * 1024 * 1024)
        self.assertEqual(c.max_draft_note_chars, 20000)

    def test_from_env(self):
        c = CrmConfig.from_env({"TARA_CRM_ENABLED": "1"})
        self.assertTrue(c.enabled)
        self.assertFalse(c.writes_enabled)
        c = CrmConfig.from_env({"TARA_CRM_ENABLED": "1", "TARA_CRM_WRITES": "1"})
        self.assertTrue(c.writes_enabled)
        self.assertFalse(CrmConfig.from_env({}).enabled)

    def test_env_token_provider(self):
        self.assertEqual(env_token_provider({"TARA_CRM_TOKEN": "abc"})(), "abc")
        self.assertEqual(env_token_provider({})(), "")
        self.assertEqual(env_token_provider({"X": "y"}, name="X")(), "y")


class TestFileToken(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.path = os.path.join(self.dir.name, "tok")

    def _write(self, text="pat-na1-FAKE\n", mode=0o600):
        with open(self.path, "w") as f:
            f.write(text)
        os.chmod(self.path, mode)

    def test_reads_600_file(self):
        self._write()
        self.assertEqual(file_token_provider(self.path)(), "pat-na1-FAKE")

    def test_refuses_group_or_other_access(self):
        for mode in (0o640, 0o644, 0o604, 0o660):
            self._write(mode=mode)
            with self.assertRaises(AuthRequired):
                file_token_provider(self.path)()

    def test_refuses_missing_symlink_dir_and_big(self):
        with self.assertRaises(AuthRequired):
            file_token_provider(self.path)()
        self._write()
        link = os.path.join(self.dir.name, "lnk")
        os.symlink(self.path, link)
        with self.assertRaises(AuthRequired):
            file_token_provider(link)()
        with self.assertRaises(AuthRequired):
            file_token_provider(self.dir.name)()
        self._write("x" * 5000)
        with self.assertRaises(AuthRequired):
            file_token_provider(self.path)()

    def test_error_message_has_no_token(self):
        self._write("pat-na1-SECRETVALUE", mode=0o644)
        try:
            file_token_provider(self.path)()
        except AuthRequired as e:
            self.assertNotIn("SECRETVALUE", str(e))
