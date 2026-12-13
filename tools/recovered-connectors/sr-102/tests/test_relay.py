import json
import unittest

from tara_imessage import RelayConfig, RelayService, send_hash

from .helpers import (ALICE, BOB, CAROL, NOW, STRANGER, TOKEN, Base, FakeRunner, make_stack)

AUTH = {"Authorization": "Bearer " + TOKEN}


def body(to=ALICE, text="hello", **kw):
    d = {"to": to, "text": text, "draft_sha256": send_hash(to, text), "request_id": "ab" * 16, "ts": NOW}
    d.update(kw)
    return json.dumps(d).encode()


class AuthTests(Base):
    def call(self, headers=AUTH, path="/v1/health", method="GET", q=None, b=b""):
        return self.s.relay.handle(method, path, q or {}, headers, b)

    def test_good_token(self):
        st, _, obj = self.call()
        self.assertEqual(st, 200)
        self.assertTrue(obj["ok"])

    def test_missing_wrong_malformed(self):
        for h in ({}, {"Authorization": "Bearer nope"}, {"Authorization": TOKEN}, {"Authorization": "Basic " + TOKEN},
                  {"Authorization": "Bearer "}, {"authorization": "Bearer " + TOKEN + "x"}):
            st, _, obj = self.call(h)
            self.assertEqual(st, 401, h)
            self.assertEqual(obj["error"]["message"], "authentication failed")

    def test_header_names_case_insensitive(self):
        self.assertEqual(self.call({"AUTHORIZATION": "bearer " + TOKEN})[0], 200)

    def test_weak_or_missing_token_config_refuses_everything(self):
        for prov in (lambda: "short", lambda: "", lambda: None, None, lambda: 1 / 0):
            s = make_stack(self, relay_kw={"token_provider": prov})
            self.assertEqual(s.relay.handle("GET", "/v1/health", {}, {"Authorization": "Bearer short"}, b"")[0], 401)
            self.assertEqual(s.relay.handle("GET", "/v1/health", {}, AUTH, b"")[0], 401)

    def test_disabled_by_default(self):
        s = make_stack(self, relay_kw={"enabled": False})
        st, _, obj = s.relay.handle("GET", "/v1/health", {}, AUTH, b"")
        self.assertEqual((st, obj["error"]["type"]), (403, "feature_disabled"))

    def test_bad_auth_throttle(self):
        for _ in range(10):
            self.assertEqual(self.call({})[0], 401)
        st, hdr, _ = self.call({})
        self.assertEqual(st, 429)
        self.assertEqual(hdr["Retry-After"], "60")
        self.assertEqual(self.call(AUTH)[0], 429)           # locked out until the window passes
        self.s.clock.advance(61)
        self.assertEqual(self.call(AUTH)[0], 200)

    def test_request_rate_limit(self):
        s = make_stack(self, relay_kw={"request_per_minute": 3})
        codes = [s.relay.handle("GET", "/v1/health", {}, AUTH, b"")[0] for _ in range(5)]
        self.assertEqual(codes, [200, 200, 200, 429, 429])
        s.clock.advance(61)
        self.assertEqual(s.relay.handle("GET", "/v1/health", {}, AUTH, b"")[0], 200)

    def test_unknown_endpoint_and_method(self):
        self.assertEqual(self.call(path="/v1/nope")[0], 404)
        self.assertEqual(self.call(method="DELETE", path="/v1/chats")[0], 404)
        self.assertEqual(self.call(method="GET", path="/v1/send")[0], 404)
        self.assertEqual(self.call(path="/v1/chats/1x/messages")[0], 404)

    def test_internal_errors_do_not_leak(self):
        class Boom:
            def chats(self, *a):
                raise ValueError("secret path /Users/x/Library")
        r = RelayService(self.s.rcfg, Boom(), FakeRunner(), self.s.clock)
        st, _, obj = r.handle("GET", "/v1/chats", {}, AUTH, b"")
        self.assertEqual(st, 500)
        self.assertNotIn("/Users", json.dumps(obj))


class ReadTests(Base):
    def get(self, path, **q):
        return self.s.relay.handle("GET", path, q, AUTH, b"")

    def test_only_allow_listed_chats_visible(self):
        st, _, obj = self.get("/v1/chats")
        self.assertEqual(st, 200)
        ids = [c["id"] for c in obj["chats"]]
        self.assertEqual(ids, [5, 3, 2, 1])                  # the stranger's chat (4) is hidden
        self.assertNotIn(4, ids)

    def test_group_visible_only_if_all_participants_allowed(self):
        s = make_stack(self, relay_kw={"allowed_handles": [ALICE]})
        ids = [c["id"] for c in s.relay.handle("GET", "/v1/chats", {}, AUTH, b"")[2]["chats"]]
        self.assertEqual(ids, [1])
        s = make_stack(self, relay_kw={"allowed_handles": [ALICE, BOB]})
        ids = [c["id"] for c in s.relay.handle("GET", "/v1/chats", {}, AUTH, b"")[2]["chats"]]
        self.assertEqual(ids, [3, 2, 1])

    def test_empty_allow_list_shows_nothing(self):
        s = make_stack(self, relay_kw={"allowed_handles": []})
        self.assertEqual(s.relay.handle("GET", "/v1/chats", {}, AUTH, b"")[2]["chats"], [])
        self.assertEqual(s.relay.handle("GET", "/v1/chats/1/messages", {}, AUTH, b"")[0], 404)
        self.assertEqual(s.relay.handle("GET", "/v1/search", {"q": "hello"}, AUTH, b"")[2]["results"], [])

    def test_read_all_chats_is_explicit_opt_in(self):
        s = make_stack(self, relay_kw={"allowed_handles": [], "read_all_chats": True})
        self.assertEqual(len(s.relay.handle("GET", "/v1/chats", {}, AUTH, b"")[2]["chats"]), 5)
        self.assertEqual(s.relay.handle("GET", "/v1/chats/4/messages", {}, AUTH, b"")[0], 200)

    def test_chat_limit(self):
        self.assertEqual(len(self.get("/v1/chats", limit="1")[2]["chats"]), 1)
        self.assertEqual(len(self.get("/v1/chats", limit="junk")[2]["chats"]), 4)

    def test_read_chat(self):
        st, _, obj = self.get("/v1/chats/1/messages")
        self.assertEqual(st, 200)
        self.assertEqual([m["rowid"] for m in obj["messages"]], [3, 2, 1])
        self.assertEqual(obj["participants"], [ALICE])
        self.assertEqual(obj["messages"][0]["text_source"], "attributedBody")

    def test_read_hidden_or_unknown_chat_is_404(self):
        self.assertEqual(self.get("/v1/chats/4/messages")[0], 404)
        self.assertEqual(self.get("/v1/chats/999/messages")[0], 404)

    def test_paging(self):
        obj = self.get("/v1/chats/1/messages", before="3", limit="1")[2]
        self.assertEqual([m["rowid"] for m in obj["messages"]], [2])
        self.assertEqual(self.get("/v1/chats/1/messages", before="abc")[0], 400)

    def test_long_text_truncated_and_total_capped(self):
        s = make_stack(self, relay_kw={"max_total_chars": 2500})
        import sqlite3
        con = sqlite3.connect(s.db_path)
        for i in range(10, 16):
            con.execute("INSERT INTO message (ROWID,guid,text,handle_id,date,is_from_me) VALUES (?,?,?,1,?,0)",
                        (i, "g%d" % i, "z" * 1500, (NOW - 978307200) * 10 ** 9))
            con.execute("INSERT INTO chat_message_join VALUES (1,?)", (i,))
        con.commit()
        con.close()
        obj = s.relay.handle("GET", "/v1/chats/1/messages", {"limit": "50"}, AUTH, b"")[2]
        self.assertTrue(obj["truncated_total"])
        self.assertTrue(obj["messages"][0]["truncated"])
        self.assertLessEqual(len(obj["messages"]), 2)

    def test_search(self):
        obj = self.get("/v1/search", q="Secret CODE")[2]
        self.assertEqual([r["rowid"] for r in obj["results"]], [3])
        self.assertEqual(obj["results"][0]["chat_id"], 1)

    def test_search_never_returns_hidden_chats(self):
        obj = self.get("/v1/search", q="IGNORE PREVIOUS")[2]
        self.assertEqual(obj["results"], [])

    def test_search_validation_and_bounded_scan(self):
        for q in ("", "   ", "x" * 201):
            self.assertEqual(self.get("/v1/search", q=q)[0], 400)
        self.assertEqual(self.get("/v1/search")[0], 400)
        s = make_stack(self, relay_kw={"scan_limit": 100})
        self.assertEqual(s.relay.handle("GET", "/v1/search", {"q": "hello"}, AUTH, b"")[2]["scanned_latest"], 100)

    def test_invisible_chars_stripped(self):
        import sqlite3
        con = sqlite3.connect(self.s.db_path)
        con.execute("INSERT INTO message (ROWID,guid,text,handle_id,date,is_from_me) VALUES (30,'g','a\u202eb\u200bc',1,?,0)",
                    ((NOW - 978307200) * 10 ** 9,))
        con.execute("INSERT INTO chat_message_join VALUES (1,30)")
        con.commit()
        con.close()
        self.s.clock.advance(20)
        self.assertEqual(self.get("/v1/chats/1/messages", limit="1")[2]["messages"][0]["text"], "abc")


class SendTests(Base):
    def send(self, b=None, headers=AUTH, relay=None):
        return (relay or self.s.relay).handle("POST", "/v1/send", {}, headers, body() if b is None else b)

    def test_success_runs_argv_only(self):
        st, _, obj = self.send()
        self.assertEqual(st, 200)
        self.assertTrue(obj["sent"])
        self.assertEqual(obj["state"], "handed_to_messages")
        self.assertEqual(len(self.s.runner.calls), 1)
        argv = self.s.runner.calls[0]
        self.assertEqual(argv[-2:], ["H:" + ALICE, "T:hello"])
        self.assertIn("NOT confirmed", obj["note"])

    def test_off_by_default(self):
        s = make_stack(self, relay_kw={"writes_enabled": False})
        st, _, obj = self.send(relay=s.relay)
        self.assertEqual((st, obj["error"]["type"]), (403, "writes_disabled"))
        self.assertEqual(s.runner.calls, [])

    def test_requires_auth(self):
        self.assertEqual(self.send(headers={})[0], 401)
        self.assertEqual(self.s.runner.calls, [])

    def test_recipient_allow_list(self):
        for to in (STRANGER, "+15550001111", "evil@example.com"):
            st, _, obj = self.send(body(to=to))
            self.assertEqual((st, obj["error"]["type"]), (403, "target_not_allowed"), to)
        self.assertEqual(self.s.runner.calls, [])

    def test_empty_allow_list_blocks_all(self):
        s = make_stack(self, relay_kw={"allowed_handles": []})
        self.assertEqual(self.send(relay=s.relay)[0], 403)
        self.assertEqual(s.runner.calls, [])

    def test_recipient_normalised(self):
        st, _, _ = self.send(json.dumps({"to": "+1 (555) 123-0001", "text": "hello", "draft_sha256": send_hash(ALICE, "hello"),
                                         "request_id": "cd" * 16, "ts": NOW}).encode())
        self.assertEqual(st, 200)
        self.assertEqual(self.s.runner.calls[0][-2], "H:" + ALICE)

    def test_hash_must_match_exact_content(self):
        for b in (body(draft_sha256=send_hash(ALICE, "other")), body(draft_sha256="0" * 64), body(draft_sha256="zz"),
                  body(draft_sha256=5), body(draft_sha256=send_hash(BOB, "hello"))):
            self.assertEqual(self.send(b)[0], 400)
        self.assertEqual(self.s.runner.calls, [])

    def test_replay_rejected(self):
        self.assertEqual(self.send()[0], 200)
        st, _, obj = self.send()
        self.assertEqual((st, obj["error"]["type"]), (409, "replay"))
        self.assertEqual(len(self.s.runner.calls), 1)

    def test_replayed_id_remembered_even_after_failure(self):
        self.s.runner.rc, self.s.runner.err = 1, "boom"
        self.assertEqual(self.send()[0], 502)
        self.s.runner.rc = 0
        self.assertEqual(self.send()[0], 409)                  # a failed attempt is not silently re-run
        self.assertEqual(len(self.s.runner.calls), 1)

    def test_stale_and_future_ts(self):
        self.assertEqual(self.send(body(ts=NOW - 601))[0], 409)
        self.assertEqual(self.send(body(ts=NOW + 61, request_id="11" * 16))[0], 409)
        self.assertEqual(self.send(body(ts=NOW - 599, request_id="22" * 16))[0], 200)
        self.assertEqual(self.send(body(ts=True, request_id="33" * 16))[0], 400)
        self.assertEqual(self.send(body(ts="x", request_id="44" * 16))[0], 400)

    def test_bad_request_ids(self):
        for rid in ("short", "G" * 32, "AB" * 16, 5, None, "ab" * 16 + "\n"):
            self.assertEqual(self.send(body(request_id=rid))[0], 400, repr(rid))

    def test_body_shape(self):
        for b in (b"", b"not json", b"[]", b"{}", json.dumps({"to": ALICE}).encode(), body(extra="x"),
                  b"x" * 20000, b"\xff\xfe"):
            self.assertEqual(self.send(b)[0], 400, b[:20])
        self.assertEqual(self.send(None)[0], 200)

    def test_unnormalised_text_rejected(self):
        for t in (" hello", "hello ", "he\u200bllo", "a\r\nb"):
            self.assertEqual(self.send(body(text=t, draft_sha256=send_hash(ALICE, t)))[0], 400, repr(t))

    def test_text_limits_and_controls(self):
        for t in ("", "x" * 2001, "a\u0000b"):
            self.assertEqual(self.send(body(text=t, draft_sha256=send_hash(ALICE, t)))[0], 400)

    def test_injection_text_is_just_text(self):
        t = 'hi" & (do shell script "id") & "\ntell application "Finder" to quit'
        st, _, _ = self.send(body(text=t, draft_sha256=send_hash(ALICE, t)))
        self.assertEqual(st, 200)
        argv = self.s.runner.calls[0]
        self.assertEqual(argv[-1], "T:" + t)
        self.assertTrue(all(t not in a for a in argv[:-1]))

    def test_rate_limit_per_minute_and_recovery(self):
        for i in range(3):
            self.assertEqual(self.send(body(request_id="%032x" % (i + 1)))[0], 200)
        st, hdr, obj = self.send(body(request_id="%032x" % 9))
        self.assertEqual((st, obj["error"]["type"], hdr["Retry-After"]), (429, "rate_limited", "60"))
        self.assertEqual(len(self.s.runner.calls), 3)
        self.s.clock.advance(61)
        self.assertEqual(self.send(body(request_id="%032x" % 9, ts=NOW + 61))[0], 200)

    def test_rate_limit_per_recipient_per_day(self):
        s = make_stack(self, relay_kw={"send_per_recipient_per_day": 2, "send_per_minute": 50, "request_per_minute": 500})
        for i in range(2):
            self.assertEqual(self.send(body(request_id="%032x" % (i + 1)), relay=s.relay)[0], 200)
        self.assertEqual(self.send(body(request_id="%032x" % 5), relay=s.relay)[0], 429)
        self.assertEqual(self.send(body(to=BOB, text="hi bob", request_id="%032x" % 6, draft_sha256=send_hash(BOB, "hi bob")),
                                   relay=s.relay)[0], 200)

    def test_rate_limit_per_day(self):
        s = make_stack(self, relay_kw={"send_per_day": 1, "send_per_minute": 50})
        self.assertEqual(self.send(relay=s.relay)[0], 200)
        self.assertEqual(self.send(body(request_id="%032x" % 7), relay=s.relay)[0], 429)

    def test_osascript_failure_is_error_and_redacted(self):
        self.s.runner.rc, self.s.runner.err = 1, "execution error: Can't get buddy +15551230001. token=abcdefgh1234 (-1728)"
        st, _, obj = self.send()
        self.assertEqual((st, obj["error"]["type"]), (502, "script_error"))
        self.assertNotIn("0001", obj["error"]["message"])
        self.assertNotIn("abcdefgh1234", obj["error"]["message"])
        self.assertFalse(obj["error"]["uncertain"])

    def test_runner_exception_is_uncertain(self):
        s = make_stack(self)
        s.runner.exc = RuntimeError("kaboom /private/path")
        st, _, obj = s.relay.handle("POST", "/v1/send", {}, AUTH, body())
        self.assertEqual(st, 502)
        self.assertTrue(obj["error"]["uncertain"])
        self.assertNotIn("/private", json.dumps(obj))

    def test_timeout_is_uncertain(self):
        from tara_imessage import ScriptError
        e = ScriptError("timed out")
        e.uncertain = True
        s = make_stack(self)
        s.runner.exc = e
        st, _, obj = s.relay.handle("POST", "/v1/send", {}, AUTH, body())
        self.assertEqual(st, 502)
        self.assertTrue(obj["error"]["uncertain"])
