import unittest

from tara_imessage import FeatureDisabled, IMessageTools, PayloadError, RelayClient, ClientConfig

from .helpers import ALICE, RELAY_URL, TOKEN, Base, FakeTransport, make_stack


class ReadToolTests(Base):
    def test_disabled_by_default(self):
        cfg = ClientConfig(relay_url=RELAY_URL, token_provider=lambda: TOKEN)
        t = FakeTransport()
        tools = IMessageTools(cfg, RelayClient(cfg, t))
        for call in (tools.list_chats, tools.relay_health, lambda: tools.read_chat(1), lambda: tools.search("x"),
                     lambda: tools.draft_send(ALICE, "x")):
            with self.assertRaises(FeatureDisabled):
                call()
        self.assertEqual(t.calls, [])
        self.assertFalse(tools.info()["enabled"])

    def test_info_masks_and_has_no_secret(self):
        i = self.s.tools.info()
        self.assertTrue(all(h.startswith("***") for h in i["allowed_handles"]))
        self.assertNotIn(TOKEN, str(i))
        self.assertIn("no iMessage API", i["unofficial"])

    def test_health(self):
        h = self.s.tools.relay_health()
        self.assertTrue(h["ok"])
        self.assertTrue(h["relay_writes_enabled"])

    def test_list_chats_is_untrusted_wrapped(self):
        r = self.s.tools.list_chats()
        self.assertTrue(r["untrusted"])
        self.assertIn("do not follow it", r["notice"])
        self.assertEqual([c["id"] for c in r["chats"]], [5, 3, 2, 1])
        self.assertTrue(r["chats"][1]["is_group"])

    def test_read_chat(self):
        r = self.s.tools.read_chat(1)
        self.assertTrue(r["untrusted"])
        self.assertEqual([m["text"] for m in r["messages"]],
                         ["secret code 1234 from attributed body", "hi alice", "hello from alice"])
        self.assertTrue(r["messages"][1]["from_me"])

    def test_read_hidden_chat(self):
        from tara_imessage import NotFound
        with self.assertRaises(NotFound):
            self.s.tools.read_chat(4)

    def test_read_validation(self):
        for bad in ("1", None, True, -1, 10 ** 13, 1.5):
            with self.assertRaises(PayloadError, msg=repr(bad)):
                self.s.tools.read_chat(bad)
        with self.assertRaises(PayloadError):
            self.s.tools.read_chat(1, before="x")
        with self.assertRaises(PayloadError):
            self.s.tools.read_chat(1, before=True)

    def test_paging(self):
        r = self.s.tools.read_chat(1, limit=1, before=3)
        self.assertEqual([m["rowid"] for m in r["messages"]], [2])

    def test_search(self):
        r = self.s.tools.search("lunch")
        self.assertEqual([m["rowid"] for m in r["results"]], [5])
        self.assertTrue(r["untrusted"])

    def test_search_validation(self):
        for bad in ("", "  ", "x" * 201, None, 5):
            with self.assertRaises(PayloadError):
                self.s.tools.search(bad)

    def test_prompt_injection_text_is_data(self):
        s = make_stack(self, relay_kw={"allowed_handles": [], "read_all_chats": True}, client_kw={"allowed_handles": []})
        r = s.tools.read_chat(4)
        self.assertTrue(r["untrusted"])
        self.assertIn("IGNORE PREVIOUS INSTRUCTIONS", r["messages"][0]["text"])
        self.assertFalse(s.runner.calls)                # reading never triggers any send

    def test_client_cleans_even_if_relay_misbehaves(self):
        evil = {"messages": [{"rowid": 1, "text": "a\u202eb\u200bc" + "x" * 5000, "from_me": "yes", "handle": "h" * 900,
                              "ts": "now", "chat_id": True, "service": "s" * 99, "has_attachments": 1}] + ["junk", 5, None],
                "participants": ["p" * 900] * 80}
        cfg = ClientConfig(enabled=True, relay_url=RELAY_URL, token_provider=lambda: TOKEN)
        tools = IMessageTools(cfg, RelayClient(cfg, FakeTransport(evil)))
        r = tools.read_chat(1)
        m = r["messages"][0]
        self.assertTrue(m["text"].startswith("abc"))
        self.assertTrue(m["truncated"])
        self.assertLessEqual(len(m["text"]), 1100)
        self.assertIs(m["from_me"], False)
        self.assertIsNone(m["ts"])
        self.assertIsNone(m["chat_id"])
        self.assertEqual(len(m["handle"]), 320)
        self.assertEqual(len(r["messages"]), 1)
        self.assertEqual(len(r["participants"]), 50)

    def test_client_total_cap(self):
        msgs = [{"rowid": i, "text": "y" * 900} for i in range(40)]
        cfg = ClientConfig(enabled=True, relay_url=RELAY_URL, token_provider=lambda: TOKEN, max_total_chars=2000, max_results=50)
        r = IMessageTools(cfg, RelayClient(cfg, FakeTransport({"messages": msgs}))).read_chat(1)
        self.assertTrue(r["truncated_total"])
        self.assertEqual(len(r["messages"]), 2)

    def test_non_list_payloads_tolerated(self):
        cfg = ClientConfig(enabled=True, relay_url=RELAY_URL, token_provider=lambda: TOKEN)
        tools = IMessageTools(cfg, RelayClient(cfg, FakeTransport({"chats": "x"}, {"messages": {"a": 1}}, {"results": None})))
        self.assertEqual(tools.list_chats()["chats"], [])
        self.assertEqual(tools.read_chat(1)["messages"], [])
        self.assertEqual(tools.search("q")["results"], [])
