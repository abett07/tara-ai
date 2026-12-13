"""Outgoing message validation and construction. Exactly To, Cc, Subject, Body (plain text) and, for replies,
In-Reply-To / References. No Bcc, no attachments, no HTML, no custom headers: what the approver sees is what is sent."""
import re
import unicodedata
from datetime import datetime, timezone
from email.message import EmailMessage
from email.policy import SMTP as SMTP_POLICY
from email.utils import format_datetime, make_msgid

from .addresses import address_list, domain_of, valid_address
from .errors import BadRequest

_MSGID = re.compile(r"^<[^<>\s]{1,250}>$")
MAX_SUBJECT = 200


def _bad_chars(text, allow_newlines):
    for ch in text:
        cat = unicodedata.category(ch)
        if ch in "\n\t" and allow_newlines:
            continue
        if cat in ("Cc", "Cf", "Co", "Cn", "Cs", "Zl", "Zp"):
            return True
    return False


def validate_outgoing(cfg, to, subject, body, cc=(), in_reply_to=None, references=()):
    """-> normalized payload dict (the exact content of a draft). Raises BadRequest on anything unusual."""
    to = address_list(to, cfg.max_recipients, "to")
    cc = address_list(list(cc or ()), cfg.max_recipients, "cc")
    cc = [a for a in cc if a not in to]
    if not to:
        raise BadRequest("at least one To recipient is required")
    if len(to) + len(cc) > cfg.max_recipients:
        raise BadRequest("too many recipients (max %d)" % cfg.max_recipients)
    if cfg.address and cfg.address in to + cc:
        raise BadRequest("the agent mailbox cannot be a recipient (mail loop)")
    if not isinstance(subject, str) or not subject.strip() or len(subject) > MAX_SUBJECT or _bad_chars(subject, False):
        raise BadRequest("subject must be 1-%d printable characters on one line" % MAX_SUBJECT)
    if not isinstance(body, str) or not body.strip() or len(body) > cfg.max_body_chars:
        raise BadRequest("body must be non-empty and at most %d characters" % cfg.max_body_chars)
    body = body.replace("\r\n", "\n").replace("\r", "\n")
    if _bad_chars(body, True):
        raise BadRequest("body contains control, zero-width or bidirectional characters")
    if in_reply_to is not None and not (isinstance(in_reply_to, str) and _MSGID.match(in_reply_to)):
        raise BadRequest("bad In-Reply-To")
    refs = []
    for r in references or ():
        if not (isinstance(r, str) and _MSGID.match(r)):
            raise BadRequest("bad References entry")
        refs.append(r)
    return {"from": cfg.address, "to": to, "cc": cc, "subject": subject.strip(), "body": body,
            "in_reply_to": in_reply_to, "references": refs[-20:]}


def all_recipients(p):
    return list(p["to"]) + list(p["cc"])


def build_message(p, now_ts):
    """EmailMessage from a validated payload. Header values cannot contain line breaks (validated and policy-checked)."""
    m = EmailMessage(policy=SMTP_POLICY)
    m["From"] = valid_address(p["from"])
    m["To"] = ", ".join(p["to"])
    if p["cc"]:
        m["Cc"] = ", ".join(p["cc"])
    m["Subject"] = p["subject"]
    m["Date"] = format_datetime(datetime.fromtimestamp(now_ts, timezone.utc))
    m["Message-ID"] = make_msgid(domain=domain_of(p["from"]))
    if p.get("in_reply_to"):
        m["In-Reply-To"] = p["in_reply_to"]
        refs = list(p.get("references") or []) + [p["in_reply_to"]]
        while len(" ".join(refs)) > 900 and len(refs) > 1:
            refs.pop(0)
        m["References"] = " ".join(refs)
    m.set_content(p["body"], cte="quoted-printable")
    return m
