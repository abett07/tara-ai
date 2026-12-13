"""T.A.R.A. SR-105 Agent email (ASSUMED scope): the agent's OWN dedicated mailbox (not the user's personal inbox) over
IMAP-over-TLS (read-only) and SMTP over TLS. Stdlib only. Read-first; every outgoing mail is a local draft plus an
approval-gated apply, disabled by default. Inbound mail is untrusted data."""
import time

from .apply import DraftTools
from .config import AgentMailConfig, env_credential_provider, file_credential_provider
from .core import Core, wrap
from .drafts import ApprovalGate, DraftStore
from .errors import *  # noqa: F401,F403
from .errors import AgentMailError
from .imapclient import ImapReader, default_imap_factory
from .inbound import InboundConsumer, InboundSource, dispatch
from .mail_tools import MailTools
from .parse import InboundMessage, extract_attachment, parse_message
from .redact import RedactingFilter, install_log_redaction, redact
from .registry import build_tool_registry, call_tool, register_with_routines
from .smtpclient import SmtpSender, UnknownOutcome, default_smtp_factory
from .store import ProcessedStore

__version__ = "0.1.0"


class AgentMail:
    """Facade: .core, .mail, .drafts, .registry. add_consumer() plugs in an InboundConsumer."""

    def __init__(self, core):
        self.core, self.cfg = core, core.cfg
        self.mail, self.drafts = MailTools(core), DraftTools(core)
        self.registry = build_tool_registry(self)

    def add_consumer(self, consumer):
        if not (hasattr(consumer, "accepts") and hasattr(consumer, "handle")):
            raise TypeError("a consumer needs accepts(message) and handle(message)")
        self.core.consumers.append(consumer)

    def poll(self, limit=None):
        return self.mail.mail_poll(limit)

    def close(self):
        self.core.close()


def create_agentmail(config=None, imap_factory=None, smtp_factory=None, clock=time.time, sleep=time.sleep, store=None):
    """Wire config -> readers -> core -> tools. imap_factory / smtp_factory are injectable (tests); defaults are
    imaplib.IMAP4_SSL and smtplib.SMTP_SSL / SMTP+STARTTLS with a verifying SSL context."""
    cfg = config or AgentMailConfig()
    core = Core(cfg, imap=ImapReader(cfg, factory=imap_factory, sleep=sleep), smtp=SmtpSender(cfg, factory=smtp_factory),
                store=store, clock=clock, sleep=sleep)
    return AgentMail(core)
