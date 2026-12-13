"""Card data must never be accepted, stored, logged or returned. These tests scan the SQLite dump, every log line, errors,
receipts and the package source."""
import json
import os
import re
import unittest

from tara_checkout import (CardDataRejected, CheckoutService, MockPaymentProvider, PaymentRequest, ProviderDeclined, build_tool_registry,
                           call_tool, CheckoutTools, contains_card_data, install_log_redaction, redact)
from tests.helpers import CARD, M, Env, LogCapture, dump_db, items

PKG = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "tara_checkout")
NUM = CARD.replace(" ", "")


def src(name):
    with open(os.path.join(PKG, name)) as f:
        return f.read()


class PrivacyScanTests(unittest.TestCase):
    def assertClean(self, text, what):
        self.assertFalse(contains_card_data(text), what + " contains card-like data")
        self.assertNotIn(NUM, text.replace(" ", "").replace("-", ""), what)

    def test_full_lifecycle_leaves_no_card_data_in_db_logs_or_results(self):
        install_log_redaction()
        with LogCapture() as logs:
            e = Env(script=["succeeded", "declined", "timeout", "raise_declined", "error"])
            seen = []
            for n in range(5):
                d = e.draft(return_policy="Returns within 30 days")
                seen.append(json.dumps(d))
                try:
                    seen.append(json.dumps(e.svc.apply(d["order_id"], e.approve(d))))
                except Exception as ex:
                    seen.append(str(ex))
            unknown = [o for o in e.svc.store.list(50, "unknown")][0]
            seen.append(json.dumps(e.svc.reconcile(unknown.order_id, "succeeded", e.gate.grant(
                unknown.order_id, unknown.order_hash, unknown.total, "reconcile"), "bank-ref-1")))
            seen.append(json.dumps(e.svc.list_orders()))
            for o in e.svc.store.list(50):
                seen.append(json.dumps(e.svc.order_log(o.order_id)))
        for text, what in ((dump_db(e.svc), "db dump"), ("\n".join(logs.lines), "logs"), ("\n".join(seen), "results")):
            self.assertClean(text, what)
        self.assertGreater(len(logs.lines), 5)
        self.assertNotIn("appr_", dump_db(e.svc))                       # approval tokens are never persisted
        self.assertNotIn("appr_", "\n".join(logs.lines))
        self.assertNotIn("Widget", "\n".join(logs.lines))               # item text is not logged at all

    def test_smuggling_card_numbers_through_every_field_is_rejected_cleanly(self):
        e = Env()
        reg = build_tool_registry(CheckoutTools(e.svc))
        base = dict(merchant=M, currency="USD", items=items())

        def attempt(**kw):
            args = dict(base, **kw)
            return call_tool(reg, "checkout_create_order_draft", args)
        bad_items = []
        for fld in ("title", "sku", "seller", "url"):
            it = items(); it[0][fld] = "https://alpha-shop.example/p?x=" + NUM if fld == "url" else "pay " + CARD
            bad_items.append(it)
        results = [attempt(items=it) for it in bad_items]
        results += [attempt(return_policy="use card " + CARD), attempt(idempotency_key=NUM), attempt(payment_ref=NUM),
                    attempt(source_url="https://alpha-shop.example/x?card=" + NUM)]
        for r in results:
            self.assertTrue(r["isError"], r)
            self.assertEqual(r["error"]["type"], "card_data_rejected", r)
            self.assertClean(json.dumps(r), "tool error")
        self.assertEqual(e.svc.store.list(10), [])
        self.assertClean(dump_db(e.svc), "db dump")

    def test_provider_error_text_with_card_number_is_redacted(self):
        install_log_redaction()
        for step in (lambda r: (_ for _ in ()).throw(ProviderDeclined("declined " + CARD + " cvv: 123")),
                     lambda r: (_ for _ in ()).throw(RuntimeError("boom " + NUM))):
            with LogCapture() as logs:
                e = Env()
                e.provider.charge = step
                d = e.draft()
                try:
                    e.svc.apply(d["order_id"], e.approve(d))
                except Exception as ex:
                    err = str(ex)
                self.assertClean(err, "error text")
                self.assertClean(dump_db(e.svc), "db")
                self.assertClean("\n".join(logs.lines), "logs")
                self.assertNotIn("cvv: 123", dump_db(e.svc))

    def test_reconcile_reference_with_card_number_is_redacted(self):
        e = Env(script=["timeout"])
        d = e.draft()
        try:
            e.svc.apply(d["order_id"], e.approve(d))
        except Exception:
            pass
        r = e.svc.reconcile(d["order_id"], "succeeded", e.approve(d, "reconcile"), "ref " + CARD)
        self.assertClean(json.dumps(r), "receipt")
        self.assertClean(dump_db(e.svc), "db")

    def test_redact_function(self):
        for raw in ("card 4111 1111 1111 1111 ok", "4111-1111-1111-1111", NUM, "cvv=737", "CVC: 4242", "exp: 12/29"):
            out = redact(raw)
            self.assertFalse(contains_card_data(out), out)
        self.assertEqual(redact("order 1234567890123456789012 total 26.60"), "order 1234567890123456789012 total 26.60")
        self.assertIn("[REDACTED]", redact("Authorization: Bearer abc.def.ghi"))
        self.assertNotIn("a@b.example", redact("mail a@b.example"))
        self.assertEqual(redact("https://alpha-shop.example/p/1?token=zzz#f"), "https://alpha-shop.example/p/1")

    def test_payment_request_has_no_card_fields(self):
        self.assertEqual(set(PaymentRequest.__slots__), {"order_id", "idempotency_key", "amount", "currency", "merchant",
                                                         "payment_ref", "description"})
        e = Env()
        e.buy()
        for call in e.provider.calls:
            self.assertClean(json.dumps(call), "provider request")

    def test_db_schema_has_no_card_columns(self):
        e = Env()
        cols = []
        for (t,) in e.svc.store.db.execute("SELECT name FROM sqlite_master WHERE type='table'").fetchall():
            cols += [r[1].lower() for r in e.svc.store.db.execute("PRAGMA table_info(%s)" % t)]
        for forbidden in ("card", "cvv", "cvc", "pan", "number", "expiry", "exp", "token", "secret", "password"):
            self.assertNotIn(forbidden, cols)

    def test_source_has_no_network_or_card_fields(self):
        names = [n for n in os.listdir(PKG) if n.endswith(".py")]
        bad_imports = re.compile(r"^\s*(import|from)\s+(socket|ssl|urllib\.request|urllib3|http\.client|http\.server|requests|"
                                 r"subprocess|ftplib|smtplib|webbrowser|ctypes)\b", re.M)
        card_ident = re.compile(r"(?i)\b(card_number|cardnumber|cvv|cvc|card_cvv|expiry_date)\w*\s*=(?!=)|def \w*(card_number|cvv)")
        for n in names:
            text = src(n)
            self.assertIsNone(bad_imports.search(text), n)
            self.assertIsNone(card_ident.search(text), n)
            self.assertNotRegex(text, r"(?i)\b(os\.system|eval\(|exec\()", n)
            self.assertTrue(text.isascii(), n)

    def test_db_file_permissions_600(self):
        import stat
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            p = os.path.join(d, "orders.db")
            e = Env(db=p)
            e.buy()
            self.assertEqual(stat.S_IMODE(os.stat(p).st_mode), 0o600)
            e.svc.store.close()


if __name__ == "__main__":
    unittest.main()
