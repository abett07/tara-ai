import base64
import json
import unittest

from tara_rcs import WebhookProcessor, sign, verify_signature
from tara_rcs.webhook import parse_time

from .helpers import (AGENT, CLIENT_TOKEN, NOW, NUM, NUM2, OTHER, SECRET, Base, envelope, ev_text, iso, make_cfg,
                      make_stack, post)


class SignatureTests(unittest.TestCase):
    def test_valid(self):
        self.assertTrue(verify_signature(SECRET, b"{}", sign(SECRET, b"{}")))

    def test_sign_accepts_str(self):
        self.assertEqual(sign(SECRET, "{}"), sign(SECRET, b"{}"))

    def test_wrong_secret(self):
        self.assertFalse(verify_signature(SECRET, b"{}", sign("other-secret", b"{}")))

    def test_tampered_body(self):
        self.assertFalse(verify_signature(SECRET, b'{"a":2}', sign(SECRET, b'{"a":1}')))

    def test_missing_or_malformed_header(self):
        good = sign(SECRET, b"{}")
        for h in (None, "", "sha512=" + good, good[:-2], good + "A", "!" * 88, 123, good.replace("=", "")):
            self.assertFalse(verify_signature(SECRET, b"{}", h), h)

    def test_empty_secret_fails_closed(self):
        self.assertFalse(verify_signature("", b"{}", sign("", b"{}")))
        self.assertFalse(verify_signature(None, b"{}", sign(SECRET, b"{}")))

    def test_str_body_rejected(self):
        self.assertFalse(verify_signature(SECRET, "{}", sign(SECRET, b"{}")))

    def test_surrounding_whitespace_tolerated(self):
        self.assertTrue(verify_signature(SECRET, b"{}", " " + sign(SECRET, b"{}") + "\n"))


class ParseTimeTests(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(parse_time("2027-01-15T07:59:30Z", NOW), NOW - 30)
        self.assertEqual(parse_time("2027-01-15T07:59:30.123456Z", NOW), NOW - 30)

    def test_future_clamped(self):
        self.assertEqual(parse_time("2099-01-01T00:00:00Z", NOW), NOW)

    def test_bad_values(self):
        for bad in (None, 5, "", "yesterday", "2027-13-45T99:99:99Z", "2027-01-15 07:59:30", "1970-01-01T00:00:00Z"):
            self.assertEqual(parse_time(bad, NOW), NOW, bad)


class IngestTests(Base):
    def test_enveloped_event_stored(self):
        st, body, _ = post(self.s.proc, ev_text("m1", text="hello"))
        self.assertEqual((st, body), (200, "ok"))
        m = self.s.store.get_message("m1")
        self.assertEqual((m["text"], m["direction"], m["number"], m["mtype"]), ("hello", "in", NUM, "text"))
        self.assertEqual(m["ts"], NOW - 30)

    def test_bare_event(self):
        self.assertEqual(post(self.s.proc, ev_text("m1"), wrap=False)[0], 200)
        self.assertIsNotNone(self.s.store.get_message("m1"))

    def test_duplicate_is_noop_but_200(self):
        post(self.s.proc, ev_text("m1", text="first"))
        st, _b, _c = post(self.s.proc, ev_text("m1", text="second"))
        self.assertEqual(st, 200)
        self.assertEqual(self.s.store.count(), 1)
        self.assertEqual(self.s.store.get_message("m1")["text"], "first")
        self.assertEqual(self.s.proc.stats["duplicates"], 1)

    def test_unlisted_number_dropped(self):
        post(self.s.proc, ev_text("m1", number=OTHER))
        self.assertEqual(self.s.store.count(), 0)
        self.assertEqual(self.s.proc.stats["dropped_unlisted"], 1)
        self.assertIsNone(self.s.store.contact(OTHER))

    def test_wrong_agent_ignored(self):
        post(self.s.proc, ev_text("m1", agent="someone_else@rbm.goog"))
        self.assertEqual(self.s.store.count(), 0)
        self.assertEqual(self.s.proc.stats["ignored"], 1)

    def test_no_agent_configured_accepts_any(self):
        s = make_stack(self, agent_id=None)
        post(s.proc, ev_text("m1", agent="x@rbm.goog"))
        self.assertEqual(s.store.count(), 1)

    def test_bad_sender_or_id_ignored(self):
        for ev in (ev_text("m1", number="not-a-number"), ev_text("m1", number=None), ev_text("a b"), ev_text(""),
                   ev_text(None), ev_text("m" * 300)):
            self.assertEqual(post(self.s.proc, ev)[0], 200)
        self.assertEqual(self.s.store.count(), 0)

    def test_future_timestamp_clamped(self):
        post(self.s.proc, ev_text("m1", ts=NOW + 10 ** 7))
        self.assertEqual(self.s.store.get_message("m1")["ts"], NOW)

    def test_missing_time_uses_now(self):
        ev = ev_text("m1")
        del ev["sendTime"]
        post(self.s.proc, ev)
        self.assertEqual(self.s.store.get_message("m1")["ts"], NOW)

    def test_invisible_chars_and_length(self):
        post(self.s.proc, ev_text("m1", text="a\u202eb\u200bc" + "x" * 9000))
        t = self.s.store.get_message("m1")["text"]
        self.assertTrue(t.startswith("abcx"))
        self.assertTrue(t.endswith("...[truncated]"))
        self.assertLess(len(t), 4200)

    def test_suggestion_response(self):
        ev = ev_text("m1")
        del ev["text"]
        ev["suggestionResponse"] = {"text": "Yes please", "postbackData": "y", "type": "REPLY"}
        post(self.s.proc, ev)
        m = self.s.store.get_message("m1")
        self.assertEqual((m["mtype"], m["text"]), ("suggestion_response", "Yes please"))

    def test_file_is_placeholder_only(self):
        ev = ev_text("m1")
        del ev["text"]
        ev["userFile"] = {"payload": {"mimeType": "image/jpeg", "fileSizeBytes": 10, "fileUri": "https://x.test/f"},
                          "thumbnail": {}}
        post(self.s.proc, ev)
        m = self.s.store.get_message("m1")
        self.assertEqual(m["mtype"], "file")
        self.assertNotIn("x.test", m["text"])
        self.assertIn("image/jpeg", m["text"])

    def test_location_not_stored(self):
        ev = ev_text("m1")
        del ev["text"]
        ev["location"] = {"latitude": 12.5, "longitude": 77.5}
        post(self.s.proc, ev)
        m = self.s.store.get_message("m1")
        self.assertNotIn("12.5", m["text"])
        self.assertEqual(m["mtype"], "location")

    def test_unknown_type(self):
        ev = ev_text("m1")
        del ev["text"]
        post(self.s.proc, ev)
        self.assertEqual(self.s.store.get_message("m1")["mtype"], "unknown")

    def test_status_events(self):
        self.s.store.add_message("tara-1", NUM, "out", "text", "x", NOW, "accepted")
        for kind, want in (("DELIVERED", "delivered"), ("READ", "read"), ("DELIVERED", "read")):
            post(self.s.proc, {"agentId": AGENT, "senderPhoneNumber": NUM, "messageId": "tara-1", "eventType": kind,
                               "eventId": "e1", "sendTime": iso(NOW)})
            self.assertEqual(self.s.store.get_message("tara-1")["status"], want)
        self.assertEqual(self.s.proc.stats["statuses"], 2)

    def test_typing_and_unknown_events_ignored(self):
        for kind in ("IS_TYPING", "SOMETHING_NEW"):
            post(self.s.proc, {"agentId": AGENT, "senderPhoneNumber": NUM, "messageId": "t1", "eventType": kind})
        self.assertEqual(self.s.store.count(), 0)
        self.assertEqual(self.s.proc.stats["ignored"], 2)

    def test_bad_envelope_data(self):
        for data in ("!!!notbase64", base64.b64encode(b"not json").decode(), base64.b64encode(b"[1]").decode(), 5, None):
            raw = json.dumps({"message": {"data": data}}).encode()
            st, _b, _c = self.s.proc.handle_post(raw, sign(SECRET, raw))
            self.assertEqual(st, 200, data)
        self.assertEqual(self.s.store.count(), 0)

    def test_signed_non_object_json(self):
        raw = b"[1,2,3]"
        self.assertEqual(self.s.proc.handle_post(raw, sign(SECRET, raw))[0], 400)

    def test_signed_invalid_json(self):
        raw = b"{nope"
        self.assertEqual(self.s.proc.handle_post(raw, sign(SECRET, raw))[0], 400)

    def test_storage_failure_returns_500_and_retry_works(self):
        real = self.s.store.add_message
        calls = []

        def flaky(*a, **k):
            calls.append(1)
            if len(calls) == 1:
                raise RuntimeError("disk full at /secret/path")
            return real(*a, **k)
        self.s.store.add_message = flaky
        with self.assertLogs("tara_rcs", level="ERROR") as cm:
            self.assertEqual(post(self.s.proc, ev_text("m1"))[0], 500)
        self.assertNotIn("/secret/path", "\n".join(cm.output))
        self.assertEqual(post(self.s.proc, ev_text("m1"))[0], 200)
        self.assertEqual(self.s.store.count(), 1)


class ConsentKeywordTests(Base):
    def test_optout_recorded_and_withdraws_optin(self):
        self.s.store.set_optin(NUM, "form")
        post(self.s.proc, ev_text("m1", text="STOP!"))
        self.assertTrue(self.s.store.is_opted_out(NUM))
        self.assertFalse(self.s.store.is_opted_in(NUM))
        self.assertEqual(self.s.proc.stats["optouts"], 1)

    def test_optout_honoured_for_unlisted_number_without_content(self):
        post(self.s.proc, ev_text("m1", number=OTHER, text="unsubscribe"))
        self.assertTrue(self.s.store.is_opted_out(OTHER))
        self.assertEqual(self.s.store.count(), 0)

    def test_optout_keyword_variants(self):
        for i, t in enumerate(("stop", "Stop All", "  UNSUBSCRIBE ", "opt-out", "cancel.", "QUIT")):
            number = "+1555123100%d" % i
            post(self.s.proc, ev_text("k%d" % i, number=number, text=t))
            self.assertTrue(self.s.store.is_opted_out(number), t)

    def test_sentence_containing_stop_is_not_optout(self):
        post(self.s.proc, ev_text("m1", text="please do not stop the delivery"))
        self.assertFalse(self.s.store.is_opted_out(NUM))

    def test_optin_keyword_clears_optout_and_records_optin(self):
        post(self.s.proc, ev_text("m1", text="stop"))
        post(self.s.proc, ev_text("m2", text="START"))
        self.assertFalse(self.s.store.is_opted_out(NUM))
        self.assertTrue(self.s.store.is_opted_in(NUM))
        self.assertEqual(self.s.store.contact(NUM)["optin_source"], "inbound keyword")

    def test_optin_keyword_from_unlisted_number_ignored(self):
        post(self.s.proc, ev_text("m1", number=OTHER, text="stop"))
        post(self.s.proc, ev_text("m2", number=OTHER, text="start"))
        self.assertTrue(self.s.store.is_opted_out(OTHER))

    def test_optout_via_suggestion_response(self):
        ev = ev_text("m1")
        del ev["text"]
        ev["suggestionResponse"] = {"text": "Stop", "postbackData": "x"}
        post(self.s.proc, ev)
        self.assertTrue(self.s.store.is_opted_out(NUM))

    def test_optout_in_file_caption_not_matched(self):
        ev = ev_text("m1")
        del ev["text"]
        ev["userFile"] = {"payload": {"mimeType": "stop"}}
        post(self.s.proc, ev)
        self.assertFalse(self.s.store.is_opted_out(NUM))

    def test_logs_mask_numbers(self):
        with self.assertLogs("tara_rcs", level="INFO") as cm:
            post(self.s.proc, ev_text("m1", text="stop"))
        text = "\n".join(cm.output)
        self.assertNotIn("15551230001", text)
        self.assertIn("***0001", text)


class AuthGateTests(Base):
    def raw(self, ev=None):
        return json.dumps(envelope(ev or ev_text("m1"))).encode()

    def test_bad_signature_rejected_and_nothing_stored(self):
        raw = self.raw()
        st, _b, _c = self.s.proc.handle_post(raw, sign("wrong", raw))
        self.assertEqual(st, 401)
        self.assertEqual(self.s.store.count(), 0)
        self.assertEqual(self.s.proc.stats["bad_signature"], 1)

    def test_missing_signature_rejected(self):
        self.assertEqual(self.s.proc.handle_post(self.raw(), None)[0], 401)

    def test_no_secret_configured_fails_closed(self):
        s = make_stack(self, webhook_secret_provider=None)
        raw = self.raw()
        self.assertEqual(s.proc.handle_post(raw, sign("", raw))[0], 401)
        self.assertEqual(s.store.count(), 0)

    def test_secret_provider_raising_fails_closed(self):
        def boom():
            raise RuntimeError("leaky")
        s = make_stack(self, webhook_secret_provider=boom)
        raw = self.raw()
        self.assertEqual(s.proc.handle_post(raw, sign(SECRET, raw))[0], 401)

    def test_body_signature_does_not_cover_other_body(self):
        raw = self.raw()
        other = self.raw(ev_text("m2", text="evil"))
        self.assertEqual(self.s.proc.handle_post(other, sign(SECRET, raw))[0], 401)

    def test_data_mode(self):
        s = make_stack(self, signature_mode="data")
        env = envelope(ev_text("m1"))
        raw = json.dumps(env).encode()
        self.assertEqual(s.proc.handle_post(raw, sign(SECRET, env["message"]["data"]))[0], 200)
        self.assertEqual(s.proc.handle_post(raw, sign(SECRET, raw))[0], 401)
        bare = json.dumps(ev_text("m2")).encode()
        self.assertEqual(s.proc.handle_post(bare, sign(SECRET, bare))[0], 401)

    def test_disabled(self):
        s = make_stack(self, enabled=False)
        self.assertEqual(s.proc.handle_post(self.raw(), None)[0], 404)

    def test_too_large(self):
        s = make_stack(self, max_webhook_bytes=1024)
        self.assertEqual(s.proc.handle_post(b"x" * 2000, None)[0], 413)

    def test_rate_limit(self):
        s = make_stack(self, webhook_per_minute=3)
        codes = [s.proc.handle_post(b"{}", None)[0] for _ in range(5)]
        self.assertEqual(codes, [401, 401, 401, 429, 429])
        s.clock.advance(61)
        self.assertEqual(s.proc.handle_post(b"{}", None)[0], 401)


class HandshakeTests(Base):
    def body(self, **kw):
        d = {"clientToken": CLIENT_TOKEN, "secret": "abc-123_XYZ"}
        d.update(kw)
        return json.dumps(d).encode()

    def test_ok(self):
        st, body, ctype = self.s.proc.handle_post(self.body(), None)
        self.assertEqual((st, json.loads(body), ctype), (200, {"secret": "abc-123_XYZ"}, "application/json"))
        self.assertEqual(self.s.proc.stats["handshakes"], 1)

    def test_wrong_client_token(self):
        self.assertEqual(self.s.proc.handle_post(self.body(clientToken="nope"), None)[0], 401)

    def test_missing_client_token(self):
        raw = json.dumps({"secret": "abc"}).encode()
        self.assertEqual(self.s.proc.handle_post(raw, None)[0], 401)

    def test_no_client_token_configured(self):
        s = make_stack(self, client_token_provider=None)
        self.assertEqual(s.proc.handle_post(self.body(clientToken=""), None)[0], 401)

    def test_echo_charset_restricted(self):
        for bad in ("<script>", "a b", "x" * 200, "", 5, None, "a\r\nSet-Cookie: x"):
            self.assertEqual(self.s.proc.handle_post(self.body(secret=bad), None)[0], 401, bad)

    def test_event_shaped_bodies_are_not_handshakes(self):
        raw = self.body(message={"data": "x"})
        self.assertEqual(self.s.proc.handle_post(raw, None)[0], 401)
        raw = self.body(senderPhoneNumber=NUM)
        self.assertEqual(self.s.proc.handle_post(raw, None)[0], 401)

    def test_handshake_stores_nothing(self):
        self.s.proc.handle_post(self.body(), None)
        self.assertEqual(self.s.store.count(), 0)

    def test_disabled(self):
        s = make_stack(self, enabled=False)
        self.assertEqual(s.proc.handle_post(self.body(), None)[0], 404)


class HandleRoutingTests(Base):
    def test_path_and_method(self):
        raw = json.dumps(envelope(ev_text("m1"))).encode()
        hdr = {"X-Goog-Signature": sign(SECRET, raw)}
        self.assertEqual(self.s.proc.handle("POST", "/rcs/webhook", {}, hdr, raw)[0], 200)
        self.assertEqual(self.s.proc.handle("POST", "/other", {}, hdr, raw)[0], 404)
        self.assertEqual(self.s.proc.handle("GET", "/rcs/webhook", {}, hdr, b"")[0], 405)
        self.assertEqual(self.s.proc.handle("DELETE", "/rcs/webhook", {}, hdr, b"")[0], 405)
        self.assertEqual(self.s.proc.handle("POST", "/rcs/webhook", {}, {}, raw)[0], 401)

    def test_header_case_insensitive(self):
        raw = json.dumps(envelope(ev_text("m1"))).encode()
        self.assertEqual(self.s.proc.handle("POST", "/rcs/webhook", {}, {"x-goog-signature": sign(SECRET, raw)}, raw)[0], 200)

    def test_custom_path(self):
        s = make_stack(self, webhook_path="/hooks/r")
        self.assertEqual(s.proc.handle("POST", "/rcs/webhook", {}, {}, b"{}")[0], 404)
        self.assertEqual(s.proc.handle("POST", "/hooks/r", {}, {}, b"{}")[0], 401)

    def test_response_is_ascii(self):
        st, ctype, body = self.s.proc.handle("POST", "/rcs/webhook", {}, {}, b"{}")
        self.assertIsInstance(body, bytes)
        body.decode("ascii")


if __name__ == "__main__":
    unittest.main()
