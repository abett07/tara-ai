"""The small interface other T.A.R.A. mail modules plug into (for example SR-106 forwarded mail, SR-107 verified
instructions, SR-108 threads). This package does not import any of them.

  * Subclass InboundConsumer and register it with AgentMail.add_consumer(). It receives each NEW message as a read-only,
    sanitized InboundMessage (untrusted data) and may return a small JSON-able dict.
  * It gets no handle to the mailbox, SMTP or the drafts: a consumer cannot send or change anything through this
    interface. Anything it wants to send must go through the normal draft + approval path.
  * One consumer failing never stops the others or the poll; only the exception TYPE is reported.
  * A consumer can also be driven by hand: consumer.handle(parse_message(raw)). InboundSource below is the matching
    protocol for something that produces InboundMessage objects from elsewhere."""
import json

from .content import truncate

MAX_RESULT_CHARS = 2000


class InboundConsumer:
    name = "consumer"

    def accepts(self, message):
        """Cheap filter. Return True to receive this message."""
        return True

    def handle(self, message):
        """message: InboundMessage (read-only, untrusted). Return None or a small dict."""
        raise NotImplementedError


class InboundSource:
    """Anything that yields InboundMessage objects (this package's AgentMail.poll is one)."""

    def poll(self, limit=None):
        raise NotImplementedError


def dispatch(message, consumers):
    """Run every consumer that accepts the message. -> list of {consumer, status, result | error_type}."""
    out = []
    for c in list(consumers):
        name = str(getattr(c, "name", type(c).__name__))[:60]
        try:
            if not c.accepts(message):
                out.append({"consumer": name, "status": "skipped"})
                continue
            res = c.handle(message)
            if res is not None:
                text = json.dumps(res, sort_keys=True, default=str)
                res = res if len(text) <= MAX_RESULT_CHARS else {"truncated": truncate(text, MAX_RESULT_CHARS)}
            out.append({"consumer": name, "status": "ok", "result": res})
        except Exception as e:      # isolate: report the type only (messages may contain mail content)
            out.append({"consumer": name, "status": "error", "error_type": type(e).__name__})
    return out
