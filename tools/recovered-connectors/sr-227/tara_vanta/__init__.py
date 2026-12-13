"""T.A.R.A. SR-227 Vanta (ASSUMED scope): opt-in, privacy-first, read-first Vanta compliance connector over the Vanta REST
API with OAuth client-credentials through a token provider. Stdlib only. Every write is a local draft plus an
approval-gated apply, disabled by default."""
import time

from .apply import DraftTools
from .auth import client_credentials_provider
from .config import VantaConfig, env_secret, env_token_provider, file_secret, file_token_provider
from .core import Core, wrap
from .digest import Digest
from .drafts import ApprovalGate, DraftStore
from .errors import *  # noqa: F401,F403
from .errors import TransportError, VantaError
from .http import VantaHTTP, match_endpoint, urllib_transport
from .read_tools import ReadTools
from .redact import install_log_redaction, redact
from .registry import build_tool_registry, call_tool, register_with_routines
from . import norm, scopes

__version__ = "0.1.0"


class Vanta:
    """Facade: .core, .http, .read, .digest, .drafts, .registry."""

    def __init__(self, core):
        self.core, self.http, self.cfg = core, core.http, core.cfg
        self.read, self.digest, self.drafts = ReadTools(core), Digest(core), DraftTools(core)
        self.registry = build_tool_registry(self)


def create_vanta(config=None, transport=None, sleep=time.sleep, rand=None, clock=time.time):
    """Wire config -> http -> core -> tools. transport is injectable (tests); default is stdlib urllib."""
    import random
    cfg = config or VantaConfig()
    http = VantaHTTP(cfg, transport=transport, sleep=sleep, rand=rand or random.random, clock=clock)
    return Vanta(Core(cfg, http=http, clock=clock))
