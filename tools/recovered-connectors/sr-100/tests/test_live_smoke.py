"""OPT-IN live smoke test: skipped unless TARA_SLACK_LIVE=1. Read-only calls only (auth.test + one history page).
Never runs in CI or by default; this package's own test run makes no network calls."""
import os
import unittest

from helpers import *  # noqa: F401,F403
from tara_slack import create_slack_tools, env_token_provider


@unittest.skipUnless(os.environ.get("TARA_SLACK_LIVE") == "1", "set TARA_SLACK_LIVE=1 (+ TARA_SLACK_TOKEN, TARA_SLACK_CHANNEL) for a live read")
class Live(unittest.TestCase):
    def test_auth_and_one_page(self):
        ch = os.environ["TARA_SLACK_CHANNEL"]            # a channel ID on a throwaway test workspace
        tools = create_slack_tools(env_token_provider(), allowed_channels=[ch], forbid_write_scopes=True)
        self.assertTrue(tools.auth_check()["scopes"]["least_privilege"])
        self.assertIn("messages", tools.history(ch, limit=1))


if __name__ == "__main__":
    unittest.main()
