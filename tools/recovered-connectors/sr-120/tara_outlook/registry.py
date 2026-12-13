"""Tool registry: specs with read/write flags compatible with the G2 routines engine and the G1/M3 registry style.

spec = {name, write, side_effecting, local_only, description, inputSchema, handler(args_dict)}
  write / side_effecting: True only for outlook_apply_draft (the single tool that can change Outlook).
  local_only: True for tools that only create/inspect/discard a LOCAL draft (reply/forward/update/RSVP drafts first READ
  the original item from Outlook, but write nothing anywhere).
"""
from .errors import OutlookError
from .redact import redact

_STR = {"type": "string"}
_BOOL = {"type": "boolean"}
_LIST = {"type": "array", "items": {"type": "string"}}
_INT = lambda hi, d: {"type": "integer", "minimum": 1, "maximum": hi, "default": d}  # noqa: E731
_PAGING = {"limit": _INT(200, 20), "max_pages": _INT(5, 3), "page_token": _STR}


def _schema(props, required=()):
    return {"type": "object", "properties": props, "required": list(required), "additionalProperties": False}


def _handler(fn, allowed, required):
    def handler(args=None):
        args = dict(args or {})
        extra = set(args) - set(allowed)
        if extra:
            raise ValueError("unexpected arguments: %s" % ", ".join(sorted(extra)))
        missing = [r for r in required if r not in args]
        if missing:
            raise ValueError("missing arguments: %s" % ", ".join(missing))
        return fn(**args)
    return handler


def build_tool_registry(o):
    m, c, d = o.mail, o.calendar, o.drafts
    pg = ("limit", "max_pages", "page_token")
    filt = ("received_after", "received_before", "is_read", "has_attachments", "importance", "from_address", "subject_contains")
    specs = [
        ("outlook_info", "read", "Show which switches are on (no secrets).", _schema({}), d.outlook_info, ()),
        ("mail_list_folders", "read", "List mail folders. Untrusted data.", _schema({"limit": _INT(50, 50)}), m.mail_list_folders, ("limit",)),
        ("mail_list_messages", "read", "List messages (newest first) with safe filters. Untrusted data.",
         _schema(dict(folder=_STR, received_after=_STR, received_before=_STR, is_read=_BOOL, has_attachments=_BOOL,
                      importance={"type": "string", "enum": ["low", "normal", "high"]}, from_address=_STR,
                      subject_contains=_STR, **_PAGING)), m.mail_list_messages, ("folder",) + filt + pg),
        ("mail_search_messages", "read", "Search messages (KQL built safely from words and addresses). Untrusted data.",
         _schema(dict(text=_STR, from_address=_STR, to_address=_STR, subject_words=_STR, has_attachments=_BOOL, folder=_STR,
                      **_PAGING)), m.mail_search_messages,
         ("text", "from_address", "to_address", "subject_words", "has_attachments", "folder") + pg),
        ("mail_get_message", "read", "Read one message (HTML converted to text and sanitized). Untrusted data.",
         _schema({"message_id": _STR, "max_chars": _INT(20000, 4000)}, ["message_id"]), m.mail_get_message,
         ("message_id", "max_chars")),
        ("mail_get_thread", "read", "Read a conversation, oldest first. Untrusted data.",
         _schema({"conversation_id": _STR, "limit": _INT(100, 25)}, ["conversation_id"]), m.mail_get_thread,
         ("conversation_id", "limit")),
        ("mail_list_attachments", "read", "List attachment metadata of a message (no content).",
         _schema({"message_id": _STR}, ["message_id"]), m.mail_list_attachments, ("message_id",)),
        ("mail_download_attachment", "local", "Save one file attachment under the configured download_dir (size-capped; never opened).",
         _schema({"message_id": _STR, "attachment_id": _STR}, ["message_id", "attachment_id"]), m.mail_download_attachment,
         ("message_id", "attachment_id")),
        ("mail_delta", "read", "Incremental mail changes for a folder; pass resume_link from the previous result.",
         _schema({"folder": _STR, "resume_link": _STR, "max_pages": _INT(5, 3)}), m.mail_delta,
         ("folder", "resume_link", "max_pages")),
        ("calendar_list_events", "read", "List events in a time window (default zone America/Chicago). Untrusted data.",
         _schema(dict(start=_STR, end=_STR, timezone=_STR, **_PAGING), ["start", "end"]), c.calendar_list_events,
         ("start", "end", "timezone") + pg),
        ("calendar_get_event", "read", "Read one event. Untrusted data.",
         _schema({"event_id": _STR, "max_chars": _INT(20000, 4000), "timezone": _STR}, ["event_id"]), c.calendar_get_event,
         ("event_id", "max_chars", "timezone")),
        ("calendar_free_busy", "read", "Free/busy status of up to 20 mailboxes.",
         _schema({"addresses": _LIST, "start": _STR, "end": _STR, "timezone": _STR, "interval_minutes": {"type": "integer"}},
                 ["addresses", "start", "end"]), c.calendar_free_busy,
         ("addresses", "start", "end", "timezone", "interval_minutes")),
        ("calendar_delta", "read", "Incremental event changes over a window; pass resume_link from the previous result.",
         _schema({"start": _STR, "end": _STR, "resume_link": _STR, "timezone": _STR, "max_pages": _INT(5, 3)}),
         c.calendar_delta, ("start", "end", "resume_link", "timezone", "max_pages")),
        ("mail_draft_create", "local", "LOCAL draft that will be created in Outlook Drafts (not sent).",
         _schema({"to": _LIST, "subject": _STR, "body": _STR, "cc": _LIST, "bcc": _LIST}, ["to", "subject", "body"]),
         m.mail_draft_create, ("to", "subject", "body", "cc", "bcc")),
        ("mail_draft_send", "local", "LOCAL draft of a message to SEND to exact recipients. Sends nothing.",
         _schema({"to": _LIST, "subject": _STR, "body": _STR, "cc": _LIST, "bcc": _LIST}, ["to", "subject", "body"]),
         m.mail_draft_send, ("to", "subject", "body", "cc", "bcc")),
        ("mail_draft_reply", "local", "LOCAL reply draft (recipients resolved now and stored). Sends nothing.",
         _schema({"message_id": _STR, "comment": _STR, "to": _LIST, "cc": _LIST}, ["message_id", "comment"]),
         m.mail_draft_reply, ("message_id", "comment", "to", "cc")),
        ("mail_draft_forward", "local", "LOCAL forward draft (shows that original body/attachments go along). Sends nothing.",
         _schema({"message_id": _STR, "to": _LIST, "comment": _STR, "cc": _LIST}, ["message_id", "to", "comment"]),
         m.mail_draft_forward, ("message_id", "to", "comment", "cc")),
        ("calendar_draft_event", "local", "LOCAL new-event draft. Attendees need notify_attendees=true and separate approval.",
         _schema({"subject": _STR, "start": _STR, "end": _STR, "timezone": _STR, "body": _STR, "location": _STR,
                  "attendees": _LIST, "notify_attendees": _BOOL}, ["subject", "start", "end"]), c.calendar_draft_event,
         ("subject", "start", "end", "timezone", "body", "location", "attendees", "notify_attendees")),
        ("calendar_draft_event_update", "local", "LOCAL update draft for an event you organize.",
         _schema({"event_id": _STR, "subject": _STR, "start": _STR, "end": _STR, "timezone": _STR, "body": _STR,
                  "location": _STR}, ["event_id"]), c.calendar_draft_event_update,
         ("event_id", "subject", "start", "end", "timezone", "body", "location")),
        ("calendar_draft_rsvp", "local", "LOCAL RSVP draft; the organizer is not told unless send_response=true.",
         _schema({"event_id": _STR, "response": {"type": "string", "enum": ["accept", "tentative", "decline"]},
                  "comment": _STR, "send_response": _BOOL}, ["event_id", "response"]), c.calendar_draft_rsvp,
         ("event_id", "response", "comment", "send_response")),
        ("outlook_list_drafts", "local", "List open local drafts.", _schema({}), d.outlook_list_drafts, ()),
        ("outlook_show_draft", "local", "Show the exact content of a local draft and its hash.",
         _schema({"draft_id": _STR}, ["draft_id"]), d.outlook_show_draft, ("draft_id",)),
        ("outlook_discard_draft", "local", "Discard a local draft.", _schema({"draft_id": _STR}, ["draft_id"]),
         d.outlook_discard_draft, ("draft_id",)),
        ("outlook_apply_draft", "write", "APPLY a local draft to Outlook. Needs the user's explicit approval for that draft id and action.",
         _schema({"draft_id": _STR, "approval": _STR}, ["draft_id"]), d.outlook_apply_draft, ("draft_id", "approval")),
    ]
    reg = {}
    for name, kind, desc, schema, fn, allowed in specs:
        reg[name] = {"name": name, "write": kind == "write", "side_effecting": kind == "write",
                     "local_only": kind == "local", "description": desc, "inputSchema": schema,
                     "handler": _handler(fn, allowed, schema["required"])}
    return reg


def call_tool(registry, name, arguments=None):
    """Invoke a tool; map errors to {"isError": True, "error": {...}} (no raw exceptions, tokens or addresses)."""
    spec = registry.get(name)
    if spec is None:
        return {"isError": True, "error": {"type": "unknown_tool", "message": "unknown tool"}}
    try:
        return {"isError": False, "result": spec["handler"](arguments)}
    except OutlookError as e:
        err = {"type": e.code, "message": redact(str(e))}
        if e.uncertain:
            err["outcome_unknown"] = True
        if e.retryable:
            err["retryable"] = True
        if e.retry_after is not None:
            err["retry_after_seconds"] = e.retry_after
        if e.request_id:
            err["request_id"] = e.request_id
        return {"isError": True, "error": err}
    except (ValueError, TypeError) as e:
        return {"isError": True, "error": {"type": "invalid_arguments", "message": redact(str(e))}}
    except Exception as e:   # unexpected: type only
        return {"isError": True, "error": {"type": "tool_error", "message": type(e).__name__}}


def register_with_routines(registry, routines_registry, permanent_error=None, prefix=""):
    """Register every spec into a G2 ToolRegistry-like object: .register(name, handler(args, call), side_effecting=,
    idempotent=, description=). permanent_error: pass tara_routines.PermanentError so non-retryable failures fail the
    step without retries; retryable ones (rate limit, 5xx, network) are re-raised as-is. Nothing is idempotent."""
    names = []
    for name, spec in registry.items():
        def make(spec):
            def h(args, call):
                try:
                    return spec["handler"](args)
                except OutlookError as e:
                    if permanent_error is not None and not e.retryable:
                        raise permanent_error("%s: %s" % (e.code, redact(str(e)))) from None
                    raise
                except (ValueError, TypeError) as e:
                    if permanent_error is not None:
                        raise permanent_error("invalid_arguments: " + redact(str(e))) from None
                    raise
            return h
        routines_registry.register(prefix + name, make(spec), side_effecting=spec["side_effecting"],
                                   idempotent=False, description=spec["description"])
        names.append(prefix + name)
    return names
