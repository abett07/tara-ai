"""T.A.R.A. SR-120 Outlook (ASSUMED scope): opt-in, privacy-first Outlook mail + calendar connector over Microsoft
Graph v1.0 with delegated OAuth through a token provider. Stdlib only. Read-first; every write is a local draft plus an
approval-gated apply, disabled by default."""
import time

from .apply import DraftTools
from .calendar_tools import CalendarTools, norm_event
from .config import OutlookConfig, env_token_provider, file_token_provider, msal_token_provider
from .core import Core, wrap
from .drafts import ApprovalGate, DraftStore
from .errors import *  # noqa: F401,F403
from .errors import OutlookError, TransportError
from .http import GraphHTTP, match_endpoint, urllib_transport
from .mail_tools import MailTools, norm_message
from .query import build_filter, build_search
from .redact import install_log_redaction, redact
from .registry import build_tool_registry, call_tool, register_with_routines
from . import scopes, tz

__version__ = "0.1.0"


class Outlook:
    """Facade: .core, .http, .mail, .calendar, .drafts, .registry."""

    def __init__(self, core):
        self.core, self.http, self.cfg = core, core.http, core.cfg
        self.mail, self.calendar, self.drafts = MailTools(core), CalendarTools(core), DraftTools(core)
        self.registry = build_tool_registry(self)


def create_outlook(config=None, transport=None, sleep=time.sleep, rand=None, clock=time.time):
    """Wire config -> http -> core -> tools. transport is injectable (tests); default is stdlib urllib."""
    import random
    cfg = config or OutlookConfig()
    http = GraphHTTP(cfg, transport=transport, sleep=sleep, rand=rand or random.random, clock=clock)
    return Outlook(Core(cfg, http=http, clock=clock))
