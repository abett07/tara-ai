import os
import stat
import tempfile
import unittest
from decimal import Decimal

from tara_checkout import CheckoutConfig, KillSwitch
from tara_checkout.config import valid_domain
from tests.helpers import LIMITS, M


class ConfigTests(unittest.TestCase):
    def test_off_by_default_and_literal_true(self):
        c = CheckoutConfig()
        self.assertFalse(c.enabled or c.writes_enabled)
        for v in ("yes", 1, "True", [1]):
            c = CheckoutConfig(enabled=v, writes_enabled=v)
            self.assertFalse(c.enabled or c.writes_enabled)
        self.assertTrue(CheckoutConfig(enabled=True, writes_enabled=True).enabled)

    def test_limits_validation(self):
        c = CheckoutConfig(merchants=[M], limits=LIMITS)
        self.assertEqual(c.limits["USD"]["daily"], Decimal("150.00"))
        bad = [{"USD": {"per_order": "10", "daily": "5", "monthly": "50"}}, {"USD": {"per_order": "10"}},
               {"usd": {"per_order": "1", "daily": "1", "monthly": "1"}}, {"USD": {"per_order": "0", "daily": "1", "monthly": "1"}},
               {"USD": {"per_order": 1.5, "daily": "2", "monthly": "3"}}, {"USD": "x"},
               {"USD": {"per_order": "1", "daily": "1", "monthly": "1", "yearly": "9"}}]
        for b in bad:
            with self.assertRaises((ValueError, Exception), msg=str(b)):
                CheckoutConfig(limits=b)

    def test_merchant_domain_rules(self):
        for d in ("127.0.0.1", "localhost", "printer.local", "a", "x.test", "", None, "bad domain.com"):
            self.assertFalse(valid_domain(d), d)
            with self.assertRaises(ValueError):
                CheckoutConfig(merchants=[d])
        c = CheckoutConfig(merchants=[M])
        self.assertTrue(c.host_allowed("www." + M))
        self.assertFalse(c.host_allowed("evil" + M))
        self.assertFalse(c.host_allowed(M + ".evil.example"))

    def test_caps(self):
        c = CheckoutConfig(approval_ttl=99999, draft_ttl=10 ** 9, max_items=10 ** 6)
        self.assertEqual((c.approval_ttl, c.max_items), (600, 100))
        self.assertLessEqual(c.draft_ttl, 86400)
        with self.assertRaises(ValueError):
            CheckoutConfig(price_tolerance="0.5")
        with self.assertRaises(ValueError):
            CheckoutConfig(price_tolerance="-0.1")


class KillSwitchTests(unittest.TestCase):
    def test_flag(self):
        k = KillSwitch()
        self.assertFalse(k.engaged)
        k.engage("test")
        self.assertTrue(k.engaged)
        for bad in (None, 1, "yes", False):
            with self.assertRaises(ValueError):
                k.release(bad)
        self.assertTrue(k.engaged)
        self.assertTrue(k.release(confirm=True))

    def test_file_engages_and_is_chmod_600(self):
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "kill")
            k = KillSwitch(p)
            self.assertFalse(k.engaged)
            open(p, "w").close()                       # a human touches the file
            self.assertTrue(k.engaged)
            os.remove(p)
            k.engage("x")
            self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
            k.release(confirm=True)
            self.assertFalse(os.path.exists(p) or k.engaged)

    def test_unreadable_path_fails_closed(self):
        self.assertTrue(KillSwitch("/etc/passwd/not-a-dir/kill").engaged)


if __name__ == "__main__":
    unittest.main()
