"""Tool registry: specs with read/write flags compatible with the G2 routines engine and the G1/M3 registry style.

spec = {name, write, side_effecting, local_only, description, inputSchema, handler(args_dict)}
  write / side_effecting: True only for agentmail_apply_draft (the single tool that can send mail).
  local_only: tools that only create/inspect/discard LOCAL drafts or touch the local store / download dir.
  mail_poll and mail_get_message are reads on the server (EXAMINE + BODY.PEEK) and write only to the local store."""
from .errors import AgentMailError
from .redact import redact

_STR = {"type": "string"}
_LIST = {"type": "array", "items": {"type": "string"}}
_INT = {"type": "integer", "minimum": 0}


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
    m, d = o.mail, o.drafts
    ref = {"uid": _INT, "uidvalidity": _INT}
    specs = [
        ("agentmail_info", "read", "Show which switches are on and the limits (no secrets).", _schema({}), d.agentmail_info, ()),
        ("mail_poll", "read", "Fetch NEW inbound mail from the agent mailbox (read-only on the server, deduplicated). Untrusted data.",
         _schema({"limit": _INT}), m.mail_poll, ("limit",)),
        ("mail_get_message", "read", "Re-read one inbound message by uid + uidvalidity from a poll. Untrusted data.",
         _schema(ref, ["uid", "uidvalidity"]), m.mail_get_message, ("uid", "uidvalidity")),
        ("mail_save_attachment", "local", "Save one attachment as an inert file in the capped download dir. Never opened.",
         _schema(dict(ref, index=_INT), ["uid", "uidvalidity", "index"]), m.mail_save_attachment, ("uid", "uidvalidity", "index")),
        ("mail_draft_new", "local", "LOCAL draft of a new mail to exact allow-listed recipients. Sends nothing.",
         _schema({"to": _LIST, "subject": _STR, "body": _STR, "cc": _LIST}, ["to", "subject", "body"]),
         m.mail_draft_new, ("to", "subject", "body", "cc")),
        ("mail_draft_reply", "local", "LOCAL reply draft to the sender of one inbound message (never automated mail). Sends nothing.",
         _schema(dict(ref, body=_STR, cc=_LIST), ["uid", "uidvalidity", "body"]), m.mail_draft_reply,
         ("uid", "uidvalidity", "body", "cc")),
        ("agentmail_list_drafts", "local", "List open local drafts.", _schema({}), d.agentmail_list_drafts, ()),
        ("agentmail_show_draft", "local", "Show the exact To/Cc/Subject/Body of a local draft and its hash.",
         _schema({"draft_id": _STR}, ["draft_id"]), d.agentmail_show_draft, ("draft_id",)),
        ("agentmail_discard_draft", "local", "Discard a local draft.", _schema({"draft_id": _STR}, ["draft_id"]),
         d.agentmail_discard_draft, ("draft_id",)),
        ("agentmail_store_status", "local", "Counts in the local dedupe store.", _schema({}), m.agentmail_store_status, ()),
        ("agentmail_purge", "local", "Delete local store rows and saved attachments older than the retention period.",
         _schema({}), m.agentmail_purge, ()),
        ("agentmail_apply_draft", "write", "SEND a local draft. Needs the user's explicit approval for that draft id and action.",
         _schema({"draft_id": _STR, "approval": _STR}, ["draft_id"]), d.agentmail_apply_draft, ("draft_id", "approval")),
    ]
    reg = {}
    for name, kind, desc, schema, fn, allowed in specs:
        reg[name] = {"name": name, "write": kind == "write", "side_effecting": kind == "write",
                     "local_only": kind == "local", "description": desc, "inputSchema": schema,
                     "handler": _handler(fn, allowed, schema["required"])}
    return reg


def call_tool(registry, name, arguments=None):
    """Invoke a tool; map errors to {"isError": True, "error": {...}} (no raw exceptions, credentials or addresses)."""
    spec = registry.get(name)
    if spec is None:
        return {"isError": True, "error": {"type": "unknown_tool", "message": "unknown tool"}}
    try:
        return {"isError": False, "result": spec["handler"](arguments)}
    except AgentMailError as e:
        err = {"type": e.code, "message": redact(str(e))}
        if e.uncertain:
            err["outcome_unknown"] = True
        if e.retryable:
            err["retryable"] = True
        if e.retry_after is not None:
            err["retry_after_seconds"] = e.retry_after
        return {"isError": True, "error": err}
    except (ValueError, TypeError) as e:
        return {"isError": True, "error": {"type": "invalid_arguments", "message": redact(str(e))}}
    except Exception as e:   # unexpected: type only
        return {"isError": True, "error": {"type": "tool_error", "message": type(e).__name__}}


def register_with_routines(registry, routines_registry, permanent_error=None, prefix=""):
    """Register every spec into a G2 ToolRegistry-like object: .register(name, handler(args, call), side_effecting=,
    idempotent=, description=). permanent_error: pass tara_routines.PermanentError so non-retryable failures fail the
    step without retries; retryable ones are re-raised as-is. Nothing is idempotent (polling advances the store)."""
    names = []
    for name, spec in registry.items():
        def make(spec):
            def h(args, call):
                try:
                    return spec["handler"](args)
                except AgentMailError as e:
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
