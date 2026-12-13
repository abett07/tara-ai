import unittest

from tara_rcs import PayloadError, RcsConfig, content

from .helpers import HOST, make_cfg


class TextTests(unittest.TestCase):
    def setUp(self):
        self.cfg = make_cfg()

    def test_plain_text(self):
        s = content.build_text("  Hello there  ", None, self.cfg)
        self.assertEqual(s, {"kind": "text", "text": "Hello there", "suggestions": []})

    def test_invisible_chars_stripped(self):
        s = content.build_text("Hi\u200b\u202e there\x00", None, self.cfg)
        self.assertEqual(s["text"], "Hi there")

    def test_empty_rejected(self):
        for bad in ("", "   ", "\u200b"):
            with self.assertRaises(PayloadError):
                content.build_text(bad, None, self.cfg)

    def test_non_string_rejected(self):
        for bad in (None, 5, ["x"], b"x"):
            with self.assertRaises(PayloadError):
                content.build_text(bad, None, self.cfg)

    def test_too_long(self):
        content.build_text("a" * 3072, None, self.cfg)
        with self.assertRaises(PayloadError):
            content.build_text("a" * 3073, None, self.cfg)

    def test_configured_limit(self):
        cfg = make_cfg(max_text_chars=10)
        with self.assertRaises(PayloadError):
            content.build_text("a" * 11, None, cfg)

    def test_newlines_allowed_in_body(self):
        self.assertEqual(content.build_text("a\nb", None, self.cfg)["text"], "a\nb")


class SuggestionTests(unittest.TestCase):
    def setUp(self):
        self.cfg = make_cfg()

    def one(self, item, limit=11):
        return content.clean_suggestions([item], self.cfg, limit)[0]

    def test_reply_default_postback_is_deterministic(self):
        a = self.one({"text": "Yes"})
        b = self.one({"type": "reply", "text": "Yes"})
        self.assertEqual(a, b)
        self.assertTrue(a["postback"].startswith("tara:"))
        self.assertNotEqual(a["postback"], self.one({"text": "No"})["postback"])

    def test_reply_with_postback(self):
        self.assertEqual(self.one({"text": "Yes", "postback": "p1"})["postback"], "p1")

    def test_text_limit(self):
        self.one({"text": "a" * 25})
        with self.assertRaises(PayloadError):
            self.one({"text": "a" * 26})

    def test_single_line_only(self):
        with self.assertRaises(PayloadError):
            self.one({"text": "a\nb"})
        with self.assertRaises(PayloadError):
            self.one({"text": "ok", "postback": "a\nb"})

    def test_open_url_ok(self):
        s = self.one({"type": "open_url", "text": "Open", "url": "https://%s/x?y=1" % HOST})
        self.assertEqual(s["url"], "https://%s/x?y=1" % HOST)

    def test_open_url_rejections(self):
        for url in ("http://%s/x" % HOST, "https://evil.example.test/x", "https://u:p@%s/" % HOST,
                    "https://%s:8443/" % HOST, "javascript:alert(1)", "https://%s/a b" % HOST, "", None,
                    "https://" + HOST + "/" + "a" * 2100, "//%s/x" % HOST, "https://%s\n/x" % HOST):
            with self.assertRaises(PayloadError, msg=repr(url)):
                self.one({"type": "open_url", "text": "Open", "url": url})

    def test_urls_off_when_no_hosts_allowed(self):
        cfg = RcsConfig()
        with self.assertRaises(PayloadError):
            content.clean_suggestions([{"type": "open_url", "text": "x", "url": "https://%s/" % HOST}], cfg, 11)

    def test_dial(self):
        self.assertEqual(self.one({"type": "dial", "text": "Call", "phone": "+15551230009"})["phone"], "+15551230009")
        for bad in ("5551230009", "+0555", "call me", None):
            with self.assertRaises(PayloadError):
                self.one({"type": "dial", "text": "Call", "phone": bad})

    def test_unknown_type_and_fields(self):
        with self.assertRaises(PayloadError):
            self.one({"type": "share_location", "text": "x"})
        with self.assertRaises(PayloadError):
            self.one({"text": "x", "evil": 1})
        with self.assertRaises(PayloadError):
            self.one({"type": "reply", "text": "x", "url": "https://%s/" % HOST})

    def test_not_a_list_or_item(self):
        with self.assertRaises(PayloadError):
            content.clean_suggestions("yes", self.cfg, 11)
        with self.assertRaises(PayloadError):
            content.clean_suggestions(["yes"], self.cfg, 11)
        self.assertEqual(content.clean_suggestions(None, self.cfg, 11), [])

    def test_count_limits(self):
        items = [{"text": "s%d" % i} for i in range(12)]
        content.clean_suggestions(items[:11], self.cfg, 11)
        with self.assertRaises(PayloadError):
            content.clean_suggestions(items, self.cfg, 11)
        with self.assertRaises(PayloadError):
            content.clean_suggestions(items[:5], self.cfg, 4)


class CardTests(unittest.TestCase):
    def setUp(self):
        self.cfg = make_cfg()

    def test_needs_something(self):
        with self.assertRaises(PayloadError):
            content.build_card("", "", None, None, None, self.cfg)
        with self.assertRaises(PayloadError):
            content.build_card(None, None, None, None, None, self.cfg)

    def test_title_only(self):
        c = content.build_card("Title", None, None, None, None, self.cfg)
        self.assertEqual((c["title"], c["description"], c["media"]), ("Title", "", None))

    def test_limits(self):
        content.build_card("t" * 200, "d" * 2000, None, None, None, self.cfg)
        with self.assertRaises(PayloadError):
            content.build_card("t" * 201, None, None, None, None, self.cfg)
        with self.assertRaises(PayloadError):
            content.build_card("t", "d" * 2001, None, None, None, self.cfg)

    def test_title_single_line(self):
        with self.assertRaises(PayloadError):
            content.build_card("a\nb", None, None, None, None, self.cfg)

    def test_media(self):
        c = content.build_card(None, None, "https://%s/p.jpg" % HOST, "TALL", None, self.cfg)
        self.assertEqual(c["media"], {"url": "https://%s/p.jpg" % HOST, "height": "TALL"})
        c = content.build_card("t", None, "https://%s/p.jpg" % HOST, None, None, self.cfg)
        self.assertEqual(c["media"]["height"], "MEDIUM")

    def test_media_rejections(self):
        with self.assertRaises(PayloadError):
            content.build_card("t", None, "https://evil.test/p.jpg", None, None, self.cfg)
        with self.assertRaises(PayloadError):
            content.build_card("t", None, "https://%s/p.jpg" % HOST, "HUGE", None, self.cfg)

    def test_card_suggestion_limit_is_four(self):
        sug = [{"text": "s%d" % i} for i in range(5)]
        content.build_card("t", None, None, None, sug[:4], self.cfg)
        with self.assertRaises(PayloadError):
            content.build_card("t", None, None, None, sug, self.cfg)


class BodyTests(unittest.TestCase):
    def setUp(self):
        self.cfg = make_cfg()

    def test_text_body(self):
        s = content.build_text("Hi", None, self.cfg)
        self.assertEqual(content.to_rbm_body(s), {"contentMessage": {"text": "Hi"}})

    def test_text_with_suggestions(self):
        s = content.build_text("Hi", [
            {"text": "Yes", "postback": "y"},
            {"type": "open_url", "text": "Site", "postback": "s", "url": "https://%s/" % HOST},
            {"type": "dial", "text": "Call", "postback": "c", "phone": "+15551230009"}], self.cfg)
        sug = content.to_rbm_body(s)["contentMessage"]["suggestions"]
        self.assertEqual(sug[0], {"reply": {"text": "Yes", "postbackData": "y"}})
        self.assertEqual(sug[1], {"action": {"text": "Site", "postbackData": "s",
                                             "openUrlAction": {"url": "https://%s/" % HOST}}})
        self.assertEqual(sug[2], {"action": {"text": "Call", "postbackData": "c",
                                             "dialAction": {"phoneNumber": "+15551230009"}}})

    def test_card_body(self):
        s = content.build_card("T", "D", "https://%s/p.jpg" % HOST, "SHORT", [{"text": "Go", "postback": "g"}], self.cfg)
        card = content.to_rbm_body(s)["contentMessage"]["richCard"]["standaloneCard"]
        self.assertEqual(card["cardOrientation"], "VERTICAL")
        cc = card["cardContent"]
        self.assertEqual((cc["title"], cc["description"]), ("T", "D"))
        self.assertEqual(cc["media"], {"height": "SHORT", "contentInfo": {"fileUrl": "https://%s/p.jpg" % HOST,
                                                                          "forceRefresh": False}})
        self.assertEqual(cc["suggestions"], [{"reply": {"text": "Go", "postbackData": "g"}}])

    def test_card_omits_empty_fields(self):
        cc = content.to_rbm_body(content.build_card("T", None, None, None, None, self.cfg))[
            "contentMessage"]["richCard"]["standaloneCard"]["cardContent"]
        self.assertEqual(cc, {"title": "T"})

    def test_plain_text_of(self):
        self.assertEqual(content.plain_text_of(content.build_text("Hi", [{"text": "x"}], self.cfg)), "Hi")
        self.assertEqual(content.plain_text_of(content.build_card("T", "D", None, None, None, self.cfg)), "T\nD")


if __name__ == "__main__":
    unittest.main()
