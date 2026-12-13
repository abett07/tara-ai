"""T.A.R.A. SR-101 (ASSUMED scope): opt-in, privacy-first Microsoft Teams connector over Microsoft Graph v1.0.
Stdlib only. Read-first; sending is a local draft plus an approval-gated POST, disabled by default."""
import time

from .config import TeamsConfig, env_token_provider, file_token_provider
from .core import Core, wrap
from .drafts import ApprovalGate, DraftStore
from .errors import *  # noqa: F401,F403
from .errors import TeamsError, TransportError
from .http import GraphHTTP, match_endpoint, urllib_transport
from .redact import install_log_redaction, redact
from .registry import build_tool_registry, call_tool, register_with_routines
from .tools import TeamsTools, norm_message
from . import scopes

__version__ = "0.1.0"


class Teams:
    """Facade: .core, .http, .tools, .registry."""

    def __init__(self, core, tools):
        self.core, self.http, self.tools, self.cfg = core, core.http, tools, core.cfg
        self.registry = build_tool_registry(self)


def create_teams(config=None, transport=None, sleep=time.sleep, rand=None, clock=time.time):
    """Wire config -> http -> core -> tools. transport is injectable (tests); default is stdlib urllib."""
    import random
    cfg = config or TeamsConfig()
    http = GraphHTTP(cfg, transport=transport, sleep=sleep, rand=rand or random.random, clock=clock)
    core = Core(cfg, http=http, clock=clock)
    return Teams(core, TeamsTools(core))
