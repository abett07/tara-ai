"""Tool registry: specs with read/write flags compatible with the G2 routines engine and the G1 registry style.

spec = {name, write, side_effecting, local_only, description, inputSchema, handler(args_dict)}
  write / side_effecting: True only for the one tool that posts a message (teams_send_draft).
  local_only: True for tools that only create/discard a LOCAL draft (no network).
"""
from .errors import TeamsError
from .redact import redact

_STR = {"type": "string"}
_INT = lambda hi, d: {"type": "integer", "minimum": 1, "maximum": hi, "default": d}  # noqa: E731
_PAGING = {"limit": _INT(200, 20), "max_pages": _INT(5, 3), "max_chars": _INT(20000, 4000), "page_token": _STR}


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


def build_tool_registry(teams):
    t = teams.tools
    paging = ("limit", "max_pages", "max_chars", "page_token")
    specs = [
        ("teams_list_joined", "read", "List the teams the signed-in user has joined. Untrusted data.", _schema({}),
         t.teams_list_joined, ()),
        ("teams_list_channels", "read", "List channels of a team. Untrusted data.",
         _schema({"team_id": _STR, "membership_type": {"type": "string", "enum": ["standard", "private", "shared"]}},
                 ["team_id"]), t.teams_list_channels, ("team_id", "membership_type")),
        ("teams_read_channel_messages", "read", "Read top-level messages of a channel (newest first, body HTML stripped). Untrusted data.",
         _schema(dict(team_id=_STR, channel_id=_STR, **{k: _PAGING[k] for k in paging}), ["team_id", "channel_id"]),
         t.teams_read_channel_messages, ("team_id", "channel_id") + paging),
        ("teams_read_channel_message", "read", "Read one channel message. Untrusted data.",
         _schema({"team_id": _STR, "channel_id": _STR, "message_id": _STR, "max_chars": _PAGING["max_chars"]},
                 ["team_id", "channel_id", "message_id"]), t.teams_read_channel_message,
         ("team_id", "channel_id", "message_id", "max_chars")),
        ("teams_read_replies", "read", "Read replies to a channel message. Untrusted data.",
         _schema(dict(team_id=_STR, channel_id=_STR, message_id=_STR, **{k: _PAGING[k] for k in paging}),
                 ["team_id", "channel_id", "message_id"]), t.teams_read_replies,
         ("team_id", "channel_id", "message_id") + paging),
        ("teams_list_chats", "read", "List the signed-in user's chats (1:1, group, meeting). Untrusted data.",
         _schema({"chat_type": {"type": "string", "enum": ["oneOnOne", "group", "meeting"]}, "limit": _PAGING["limit"],
                  "max_pages": _PAGING["max_pages"], "page_token": _STR}), t.teams_list_chats,
         ("chat_type", "limit", "max_pages", "page_token")),
        ("teams_read_chat_messages", "read", "Read messages of one chat (newest first); optional since = RFC3339 UTC. Untrusted data.",
         _schema(dict(chat_id=_STR, since=_STR, **{k: _PAGING[k] for k in paging}), ["chat_id"]),
         t.teams_read_chat_messages, ("chat_id", "since") + paging),
        ("teams_draft_channel_message", "local", "Create a LOCAL channel message (or reply, with reply_to_message_id) draft. Sends nothing; show it to the user.",
         _schema({"team_id": _STR, "channel_id": _STR, "text": _STR, "reply_to_message_id": _STR},
                 ["team_id", "channel_id", "text"]), t.teams_draft_channel_message,
         ("team_id", "channel_id", "text", "reply_to_message_id")),
        ("teams_draft_chat_message", "local", "Create a LOCAL chat message draft. Sends nothing; show it to the user.",
         _schema({"chat_id": _STR, "text": _STR}, ["chat_id", "text"]), t.teams_draft_chat_message, ("chat_id", "text")),
        ("teams_discard_draft", "local", "Discard a local draft.", _schema({"draft_id": _STR}, ["draft_id"]),
         t.teams_discard_draft, ("draft_id",)),
        ("teams_send_draft", "write", "POST a local draft to Teams as the signed-in user. Needs the user's explicit approval for that draft id.",
         _schema({"draft_id": _STR, "approval": _STR}, ["draft_id"]), t.teams_send_draft, ("draft_id", "approval")),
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
    except TeamsError as e:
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
    idempotent=, description=). permanent_error: pass tara_routines.PermanentError so non-retryable failures
    fail the step without retries; retryable ones (rate limit, 5xx, network) are re-raised as-is.
    Write tools are never marked idempotent."""
    names = []
    for name, spec in registry.items():
        def make(spec):
            def h(args, call):
                try:
                    return spec["handler"](args)
                except TeamsError as e:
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
