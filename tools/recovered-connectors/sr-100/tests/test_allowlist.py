"""Endpoint allow-list, scope helpers and the 'no write path exists' guarantees."""
import os
import re
import unittest

from helpers import *  # noqa: F401,F403
from tara_slack import (DEFAULT_SCOPES, READ_ONLY_METHODS, DisallowedRequest, analyze_scopes,
                        build_tool_registry, check_request, required_scopes)
from tara_slack.allowlist import METHODS, WRITE_SCOPE_RE

B = "https://slack.com/api/"


class AllowList(unittest.TestCase):
    def test_every_read_method_passes_as_get(self):
        for name in READ_ONLY_METHODS:
            check_request("GET", B + name)

    def test_allow_list_is_exactly_the_seven_reads(self):
        self.assertEqual(set(READ_ONLY_METHODS), {
            "auth.test", "conversations.list", "conversations.info", "conversations.history",
            "conversations.replies", "users.info", "chat.getPermalink"})

    def test_no_method_name_looks_like_a_write(self):
        bad = re.compile(r"(?i)(post|update|delete|create|archive|invite|kick|join|open|close|mark|set|upload|add|remove|rename|leave|schedule|ephemeral|me[Mm]essage)")
        for name in READ_ONLY_METHODS:
            self.assertIsNone(bad.search(name.split(".", 1)[1]), name)

    def test_non_get_refused(self):
        for m in ("POST", "PUT", "DELETE", "PATCH"):
            with self.assertRaises(DisallowedRequest):
                check_request(m, B + "conversations.history")

    def test_write_and_unlisted_methods_refused(self):
        for name in ("chat.postMessage", "chat.postEphemeral", "chat.update", "chat.delete", "chat.meMessage",
                     "chat.scheduleMessage", "conversations.join", "conversations.open", "conversations.mark",
                     "conversations.invite", "conversations.archive", "conversations.create", "conversations.leave",
                     "conversations.kick", "files.upload", "files.delete", "reactions.add", "pins.add",
                     "users.list", "users.profile.set", "search.messages", "admin.users.remove", "oauth.v2.access",
                     "auth.revoke", "apps.connections.open", "files.completeUploadExternal", "dnd.setSnooze"):
            with self.assertRaises(DisallowedRequest, msg=name):
                check_request("GET", B + name)

    def test_path_tricks_refused(self):
        for p in ("conversations.history/", "conversations.history/../chat.postMessage", "conversations.historyx",
                  "Conversations.history", "conversations.history%2f..%2fchat.postMessage", "", "chat.postMessage/x"):
            with self.assertRaises(DisallowedRequest, msg=p):
                check_request("GET", B + p)
        with self.assertRaises(DisallowedRequest):
            check_request("GET", "https://slack.com/other/auth.test")

    def test_host_scheme_userinfo_fragment_refused(self):
        for url in ("http://slack.com/api/auth.test", "https://evil.example/api/auth.test",
                    "https://slack.com.evil.example/api/auth.test", "https://hooks.slack.com/api/auth.test",
                    "https://api.slack.com/api/auth.test", "https://u:p@slack.com/api/auth.test",
                    "https://slack.com@evil.example/api/auth.test", "https://slack.com/api/auth.test#x",
                    "https://slack.com:8443/api/auth.test"):
            with self.assertRaises(DisallowedRequest, msg=url):
                check_request("GET", url)

    def test_params_checked_and_token_in_query_refused(self):
        check_request("GET", B + "conversations.history?channel=C1&limit=5&oldest=1.0&latest=2.0&cursor=abc&inclusive=true")
        for q in ("token=xoxb-1", "channel=C1&token=xoxb-1", "channel=C1&as_user=true", "text=hi", "ts=1.0"):
            with self.assertRaises(DisallowedRequest, msg=q):
                check_request("GET", B + "conversations.history?" + q)
        with self.assertRaises(DisallowedRequest):
            check_request("GET", B + "auth.test?channel=C1")

    def test_method_params_tables(self):
        self.assertEqual(METHODS["users.info"], frozenset(("user",)))
        self.assertIn("ts", METHODS["conversations.replies"])
        self.assertNotIn("ts", METHODS["conversations.history"])


class Scopes(unittest.TestCase):
    def test_design_minimum_scopes(self):
        self.assertEqual(set(DEFAULT_SCOPES), {"channels:history", "channels:read", "users:read"})
        self.assertEqual(required_scopes(("public_channel",)), tuple(sorted(DEFAULT_SCOPES)))

    def test_required_scopes_by_type(self):
        s = required_scopes(("public_channel", "private_channel"), users=False)
        self.assertEqual(set(s), {"channels:history", "channels:read", "groups:history", "groups:read"})
        self.assertIn("im:history", required_scopes(("im",)))
        self.assertIn("mpim:read", required_scopes(("mpim",)))

    def test_no_default_scope_is_write(self):
        for s in DEFAULT_SCOPES + required_scopes(("public_channel", "private_channel", "mpim", "im")):
            self.assertIsNone(WRITE_SCOPE_RE.search(s), s)

    def test_write_scope_detection(self):
        for s in ("chat:write", "chat:write.public", "chat:write.customize", "files:write", "reactions:write",
                  "channels:manage", "channels:join", "im:write", "groups:write", "admin", "admin.users:write",
                  "incoming-webhook", "commands", "pins:write"):
            self.assertTrue(WRITE_SCOPE_RE.search(s), s)
        for s in ("channels:history", "channels:read", "users:read", "users:read.email", "groups:history", "search:read"):
            self.assertIsNone(WRITE_SCOPE_RE.search(s), s)

    def test_analyze_scopes(self):
        a = analyze_scopes(["users:read", "channels:read", "chat:write"], DEFAULT_SCOPES)
        self.assertEqual(a["write_scopes"], ["chat:write"])
        self.assertFalse(a["least_privilege"])
        self.assertEqual(a["missing_read_scopes"], ["channels:history"])
        b = analyze_scopes(DEFAULT_SCOPES, DEFAULT_SCOPES)
        self.assertTrue(b["least_privilege"])
        self.assertEqual(b["missing_read_scopes"], [])
        self.assertEqual(analyze_scopes(None)["granted"], [])


class NoWritePathInCode(unittest.TestCase):
    PKG = os.path.join(os.path.dirname(__file__), "..", "tara_slack")

    def _source(self):
        out = {}
        for fn in os.listdir(self.PKG):
            if fn.endswith(".py"):
                with open(os.path.join(self.PKG, fn), encoding="utf-8") as f:
                    out[fn] = f.read()
        return out

    def test_package_never_names_a_write_method(self):
        pat = re.compile(r"chat\.(post|update|delete|me|schedule)|conversations\.(join|open|mark|invite|archive|create|kick|leave)"
                         r"|files\.(upload|delete)|reactions\.(add|remove)|search\.messages|\"POST\"|'POST'|\.post\(")
        for fn, src in self._source().items():
            self.assertIsNone(pat.search(src), fn)

    def test_only_get_is_ever_sent(self):
        for fn, src in self._source().items():
            for m in re.finditer(r"transport\(\s*\"(\w+)\"", src):
                self.assertEqual(m.group(1), "GET", fn)

    def test_no_telemetry_or_extra_hosts(self):
        hosts = set()
        for fn, src in self._source().items():
            if fn == "redact.py":      # holds the webhook-URL redaction regex, not a destination
                continue
            hosts.update(re.findall(r"https?://([A-Za-z0-9.\-]+)", src))
        self.assertLessEqual(hosts, {"slack.com"})

    def test_tool_objects_have_no_write_methods(self):
        from tara_slack import SlackTools
        for name in dir(SlackTools):
            self.assertIsNone(re.search(r"(?i)(send|post|draft|delete|update|join|react|upload)", name), name)
        self.assertEqual(sorted(READ_ONLY_METHODS), sorted(METHODS))
