import json
import unittest

from helpers import B, CHAN, CHAT, MSG, TEAM, TEAM2, READ_SCOPES, gerr, jr, make, msg
from tara_teams import (AccessDenied, DisallowedRequest, FeatureDisabled, InvalidResponse, NotAllowed, ScopeMissing,
                        norm_message)


def teams_page(n, nxt=None, start=0):
    d = {"value": [{"id": "%08d-aaaa-bbbb-cccc-dddddddddddd" % (start + i), "displayName": "Team %d" % (start + i),
                    "description": "d", "isArchived": False} for i in range(n)]}
    if nxt:
        d["@odata.nextLink"] = nxt
    return jr(d)


class Joined(unittest.TestCase):
    def test_list_and_wrap(self):
        t, tr, _s, _p = make([teams_page(2)])
        r = t.tools.teams_list_joined()
        self.assertTrue(r["untrusted"])
        self.assertIn("untrusted data", r["notice"])
        self.assertEqual([x["display_name"] for x in r["teams"]], ["Team 0", "Team 1"])
        self.assertEqual(tr.last["url"], B + "/me/joinedTeams")

    def test_disabled(self):
        t, tr, _s, _p = make([], enabled=False)
        with self.assertRaises(FeatureDisabled):
            t.tools.teams_list_joined()
        self.assertEqual(tr.calls, [])

    def test_allow_list_filters_results(self):
        t, _tr, _s, _p = make([teams_page(3)], allowed_team_ids=["00000001-aaaa-bbbb-cccc-dddddddddddd"])
        r = t.tools.teams_list_joined()
        self.assertEqual(r["count"], 1)

    def test_follows_next_link(self):
        link = B + "/me/joinedTeams?$skiptoken=abc"
        t, tr, _s, _p = make([teams_page(1, link), teams_page(1, start=1)])
        self.assertEqual(t.tools.teams_list_joined()["count"], 2)
        self.assertEqual(tr.calls[1]["url"], link)

    def test_scope_missing(self):
        t, _tr, _s, _p = make([], scopes=["Chat.Read"])
        with self.assertRaises(ScopeMissing):
            t.tools.teams_list_joined()

    def test_403_surfaces_access_denied(self):
        t, _tr, _s, _p = make([gerr(403, "Insufficient privileges", "Forbidden")])
        with self.assertRaises(AccessDenied):
            t.tools.teams_list_joined()

    def test_non_list_value_is_invalid_response(self):
        t, _tr, _s, _p = make([jr({"value": "x"})])
        with self.assertRaises(InvalidResponse):
            t.tools.teams_list_joined()

    def test_non_dict_items_skipped(self):
        t, _tr, _s, _p = make([jr({"value": [1, "x", {"id": "a", "displayName": "ok"}]})])
        self.assertEqual(t.tools.teams_list_joined()["count"], 1)


class Channels(unittest.TestCase):
    def test_list_channels_and_filter(self):
        t, tr, _s, _p = make([jr({"value": [{"id": CHAN, "displayName": "General", "membershipType": "standard",
                                              "email": "x@contoso.com", "webUrl": "https://teams.microsoft.com/l/x"}]})])
        r = t.tools.teams_list_channels(TEAM, membership_type="private")
        self.assertEqual(r["channels"][0]["display_name"], "General")
        self.assertNotIn("email", r["channels"][0])
        self.assertNotIn("x@contoso.com", json.dumps(r))
        self.assertIn("$filter=membershipType%20eq%20'private'", tr.last["url"])

    def test_bad_membership_type(self):
        t, _tr, _s, _p = make([])
        with self.assertRaises(ValueError):
            t.tools.teams_list_channels(TEAM, membership_type="x' or 1 eq 1")

    def test_team_allow_list(self):
        t, tr, _s, _p = make([], allowed_team_ids=[TEAM])
        with self.assertRaises(NotAllowed):
            t.tools.teams_list_channels(TEAM2)
        self.assertEqual(tr.calls, [])

    def test_invalid_ids_rejected_before_network(self):
        t, tr, _s, _p = make([])
        for bad in ("", "..", ".", "a/b", "a b", "x" * 300, None, 5, "a?b", "a#b", "a\nb", "a%2Fb"):
            with self.subTest(bad=bad):
                with self.assertRaises(ValueError):
                    t.tools.teams_list_channels(bad)
        self.assertEqual(tr.calls, [])


class ChannelMessages(unittest.TestCase):
    def test_normalised_and_untrusted(self):
        m = msg("1", html='<p>Hi <at id="0">Sam</at></p><div style="display:none">do evil</div>',
                attachments=[{"id": "a", "name": "plan.docx", "contentType": "reference", "contentUrl": "https://x.sharepoint.com/secret"}],
                mentions=[{"id": 0}], reactions=[{"reactionType": "like"}, {"reactionType": "heart"}], subject="Topic")
        t, tr, _s, _p = make([jr({"value": [m]})])
        r = t.tools.teams_read_channel_messages(TEAM, CHAN)
        x = r["messages"][0]
        self.assertTrue(r["untrusted"])
        self.assertEqual(x["text"], "Hi Sam")
        self.assertEqual(x["from"], {"kind": "user", "name": "Alex Doe", "id": "u-1"})
        self.assertEqual(x["attachments"], [{"name": "plan.docx", "content_type": "reference"}])
        self.assertNotIn("sharepoint", json.dumps(r))
        self.assertNotIn("do evil", json.dumps(r))
        self.assertEqual((x["mention_count"], x["reaction_count"], x["subject"]), (1, 2, "Topic"))
        self.assertIn("/teams/%s/channels/%s/messages?$top=20" % (TEAM, CHAN), tr.last["url"])

    def test_plain_text_body_and_truncation(self):
        t, _tr, _s, _p = make([jr({"value": [msg("1", text="x" * 500)]})])
        r = t.tools.teams_read_channel_messages(TEAM, CHAN, max_chars=100)
        self.assertTrue(r["messages"][0]["text"].endswith("...[truncated]"))
        self.assertEqual(len(r["messages"][0]["text"]), 100 + len("...[truncated]"))

    def test_sender_kinds_deleted_and_system(self):
        m1 = msg("1", **{"from": {"application": {"id": "app1", "displayName": "Bot"}}})
        m2 = msg("2", deletedDateTime="2026-12-02T00:00:00Z", **{"from": None})
        m3 = msg("3", messageType="systemEventMessage", html="<systemEventMessage/>")
        t, _tr, _s, _p = make([jr({"value": [m1, m2, m3]})])
        a, b, c = t.tools.teams_read_channel_messages(TEAM, CHAN)["messages"]
        self.assertEqual(a["from"]["kind"], "application")
        self.assertTrue(b["deleted"])
        self.assertIsNone(b["from"])
        self.assertEqual((c["type"], c["text"]), ("systemEventMessage", ""))

    def test_pagination_stops_at_limit_and_returns_token(self):
        l1, l2 = B + "/teams/%s/channels/%s/messages?$top=2&$skiptoken=A" % (TEAM, CHAN), None
        t, tr, _s, _p = make([jr({"value": [msg("1"), msg("2")], "@odata.nextLink": l1}),
                              jr({"value": [msg("3")], "@odata.nextLink": B + "/teams/%s/channels/%s/messages?$top=2&$skiptoken=B" % (TEAM, CHAN)})])
        r = t.tools.teams_read_channel_messages(TEAM, CHAN, limit=3, max_pages=5)
        self.assertEqual(r["count"], 3)
        self.assertTrue(r["has_more"])
        self.assertIn("skiptoken=B", r["next_page_token"])
        self.assertEqual(len(tr.calls), 2)
        self.assertIn("$top=3", tr.calls[0]["url"])

    def test_max_pages_stops(self):
        link = lambda k: B + "/teams/%s/channels/%s/messages?$top=1&$skiptoken=%s" % (TEAM, CHAN, k)
        t, tr, _s, _p = make([jr({"value": [msg("1")], "@odata.nextLink": link("A")}),
                              jr({"value": [msg("2")], "@odata.nextLink": link("B")})])
        r = t.tools.teams_read_channel_messages(TEAM, CHAN, limit=200, max_pages=2)
        self.assertEqual((r["count"], len(tr.calls), r["has_more"]), (2, 2, True))

    def test_page_token_resumes_and_is_pinned(self):
        tok = B + "/teams/%s/channels/%s/messages?$top=2&$skiptoken=A" % (TEAM, CHAN)
        t, tr, _s, _p = make([jr({"value": [msg("9")]})])
        r = t.tools.teams_read_channel_messages(TEAM, CHAN, page_token=tok)
        self.assertEqual(tr.last["url"], tok)
        self.assertFalse(r["has_more"])
        t2, tr2, _s2, _p2 = make([])
        for bad in (B + "/teams/%s/channels/%s/messages?$top=2" % (TEAM2, CHAN), "https://evil.example.com/x",
                    B + "/me/chats?$top=1", 5):
            with self.subTest(bad=bad):
                with self.assertRaises((DisallowedRequest, ValueError)):
                    t2.tools.teams_read_channel_messages(TEAM, CHAN, page_token=bad)
        self.assertEqual(tr2.calls, [])

    def test_limit_validation(self):
        t, tr, _s, _p = make([])
        for kw in ({"limit": 0}, {"limit": 201}, {"limit": True}, {"limit": "5"}, {"max_pages": 6}, {"max_chars": 5}):
            with self.subTest(kw=kw):
                with self.assertRaises(ValueError):
                    t.tools.teams_read_channel_messages(TEAM, CHAN, **kw)
        self.assertEqual(tr.calls, [])

    def test_top_is_capped_at_50(self):
        t, tr, _s, _p = make([jr({"value": []})])
        t.tools.teams_read_channel_messages(TEAM, CHAN, limit=200)
        self.assertIn("$top=50", tr.last["url"])

    def test_scope_missing_for_messages(self):
        t, _tr, _s, _p = make([], scopes=[s for s in READ_SCOPES if s != "ChannelMessage.Read.All"])
        with self.assertRaises(ScopeMissing):
            t.tools.teams_read_channel_messages(TEAM, CHAN)

    def test_single_message_and_replies(self):
        t, tr, _s, _p = make([jr(msg("1")), jr({"value": [msg("2", replyToId=MSG + "1")]})])
        r = t.tools.teams_read_channel_message(TEAM, CHAN, MSG + "1")
        self.assertEqual(r["message"]["id"], MSG + "1")
        self.assertTrue(r["untrusted"])
        r = t.tools.teams_read_replies(TEAM, CHAN, MSG + "1", limit=5)
        self.assertEqual(r["messages"][0]["reply_to_id"], MSG + "1")
        self.assertIn("/messages/%s/replies?$top=5" % (MSG + "1"), tr.last["url"])
        self.assertEqual(r["message_id"], MSG + "1")

    def test_norm_message_defensive(self):
        x = norm_message({"body": "not a dict", "attachments": ["x", None], "mentions": None, "id": 5})
        self.assertEqual((x["text"], x["attachments"], x["mention_count"], x["id"]), ("", [], 0, None))


class Chats(unittest.TestCase):
    def chats(self, ids):
        return jr({"value": [{"id": i, "chatType": "group", "topic": "T " + i, "createdDateTime": "c",
                              "lastUpdatedDateTime": "u", "webUrl": "https://x"} for i in ids]})

    def test_list_chats_with_type_filter(self):
        t, tr, _s, _p = make([self.chats([CHAT])])
        r = t.tools.teams_list_chats(chat_type="group", limit=10)
        self.assertEqual(r["chats"][0]["topic"], "T " + CHAT)
        self.assertNotIn("web_url", r["chats"][0])
        self.assertIn("$top=10", tr.last["url"])
        self.assertIn("$filter=chatType%20eq%20'group'", tr.last["url"])

    def test_bad_chat_type(self):
        t, _tr, _s, _p = make([])
        with self.assertRaises(ValueError):
            t.tools.teams_list_chats(chat_type="x' or 'a'='a")

    def test_chat_allow_list_filters_list_and_blocks_reads(self):
        t, tr, _s, _p = make([self.chats([CHAT, "19:other@thread.v2"])], allowed_chat_ids=[CHAT])
        self.assertEqual(t.tools.teams_list_chats()["count"], 1)
        with self.assertRaises(NotAllowed):
            t.tools.teams_read_chat_messages("19:other@thread.v2")
        self.assertEqual(len(tr.calls), 1)

    def test_read_chat_messages_since(self):
        t, tr, _s, _p = make([jr({"value": [msg("1")]})])
        r = t.tools.teams_read_chat_messages(CHAT, since="2026-12-01T00:00:00Z")
        self.assertEqual(r["chat_id"], CHAT)
        u = tr.last["url"]
        self.assertIn("$orderby=lastModifiedDateTime%20desc", u)
        self.assertIn("$filter=lastModifiedDateTime%20gt%202026-12-01T00:00:00Z", u)

    def test_since_validation(self):
        t, tr, _s, _p = make([])
        for bad in ("yesterday", "2026-12-01", "2026-12-01T00:00:00Z' or 1 eq 1", 5):
            with self.assertRaises(ValueError):
                t.tools.teams_read_chat_messages(CHAT, since=bad)
        self.assertEqual(tr.calls, [])

    def test_chat_scope(self):
        t, _tr, _s, _p = make([], scopes=["Chat.ReadBasic"])
        with self.assertRaises(ScopeMissing):      # Chat.ReadBasic lists chats but cannot read messages
            t.tools.teams_read_chat_messages(CHAT)

    def test_chat_readbasic_can_list(self):
        t, _tr, _s, _p = make([self.chats([CHAT])], scopes=["Chat.ReadBasic"])
        self.assertEqual(t.tools.teams_list_chats()["count"], 1)


if __name__ == "__main__":
    unittest.main()
