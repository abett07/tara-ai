"""Tool registry layer: dict of tool specs (name, description, inputSchema, handler)."""
from .errors import PushError
from .redact import redact

_S = {"type": "string"}
_PRIO = {"type": "string", "enum": ["min", "low", "default", "high", "urgent"], "default": "default"}


def _schema(props, required=()):
    return {"type": "object", "properties": props, "required": list(required), "additionalProperties": False}


def build_tool_registry(tools):
    def h(fn, allowed):
        def handler(args=None):
            args = dict(args or {})
            extra = set(args) - set(allowed)
            if extra:
                raise ValueError("unexpected arguments: %s" % ", ".join(sorted(extra)))
            return fn(**args)
        return handler

    T = tools
    specs = [
        ("push_info", "Show push settings: backend host, limits, quiet hours, categories (no secrets).", _schema({}), T.info, ()),
        ("push_notify", "Send (or queue) a MINIMAL phone notification: a fixed label for the category plus 'Open T.A.R.A. "
         "for details'. Off unless enabled and writes_enabled. Free text is not accepted; use push_draft_detail.",
         _schema({"category": _S, "priority": _PRIO, "dedup_key": _S, "ref": _S}, ["category"]), T.notify,
         ("category", "priority", "dedup_key", "ref")),
        ("push_flush_digest", "Send one summary notification for queued (digest, quiet-hours, rate-limited) items.",
         _schema({}), T.flush_digest, ()),
        ("push_draft_detail", "Create a LOCAL draft of a detailed notification (text is redacted). Nothing is sent. "
         "Sending needs push_apply_draft with a user approval token.",
         _schema({"title": _S, "body": _S, "category": _S, "priority": _PRIO, "ref": _S}, ["title", "body"]),
         T.draft_detail, ("title", "body", "category", "priority", "ref")),
        ("push_apply_draft", "Send an approved detailed notification draft. Needs an approval token from the user's "
         "approval UI (a notification tap cannot approve).", _schema({"draft_id": _S, "approval": _S}, ["draft_id", "approval"]),
         T.apply_draft, ("draft_id", "approval")),
        ("push_discard_draft", "Discard a local draft.", _schema({"draft_id": _S}, ["draft_id"]), T.discard_draft, ("draft_id",)),
        ("push_delivery_log", "Show the local delivery log (statuses only, no text).",
         _schema({"limit": {"type": "integer", "minimum": 1, "maximum": 500, "default": 50}}), T.delivery_log, ("limit",)),
        ("push_forget_log", "Delete the delivery log and pending queue (needs confirm=true).",
         _schema({"confirm": {"type": "boolean"}}), T.forget_log, ("confirm",)),
    ]
    return {n: {"name": n, "description": d, "inputSchema": s, "handler": h(fn, al)} for n, d, s, fn, al in specs}


def call_tool(registry, name, arguments=None):
    """Invoke a tool; map errors to {"isError": True, "error": {...}} (no raw exceptions/secrets)."""
    spec = registry.get(name)
    if spec is None:
        return {"isError": True, "error": {"type": "unknown_tool", "message": "unknown tool"}}
    try:
        return {"isError": False, "result": spec["handler"](arguments)}
    except PushError as e:
        err = {"type": e.code, "message": redact(str(e))}
        if getattr(e, "retry_after", None) is not None:
            err["retry_after"] = e.retry_after
        return {"isError": True, "error": err}
    except (ValueError, TypeError) as e:
        return {"isError": True, "error": {"type": "invalid_arguments", "message": redact(str(e))}}
