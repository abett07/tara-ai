"""Tool registry: specs with read/write flags compatible with the G2 routines engine and the G1/M3 registry style.

spec = {name, write, side_effecting, local_only, description, inputSchema, handler(args_dict)}
  write / side_effecting: True only for vanta_apply_draft (the single tool that can change Vanta).
  local_only: True for tools that only create/inspect/discard a LOCAL draft (the upload draft reads the local file).
"""
from .errors import VantaError
from .redact import redact

_STR = {"type": "string"}
_BOOL = {"type": "boolean"}
_INT = lambda hi, d: {"type": "integer", "minimum": 1, "maximum": hi, "default": d}  # noqa: E731
_PAGING = {"limit": _INT(500, 25), "max_pages": _INT(5, 3), "page_token": _STR}
_PG = ("limit", "max_pages", "page_token")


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
    r, g, d = o.read, o.digest, o.drafts

    def listing(name, desc, fn, extra=None, req=()):
        props = dict(extra or {}, **_PAGING)
        return (name, "read", desc + " Untrusted data.", _schema(props, req), fn, tuple(extra or {}) + _PG)

    def one(name, desc, fn, arg):
        return (name, "read", desc + " Untrusted data.", _schema({arg: _STR}, [arg]), fn, (arg,))

    specs = [
        ("vanta_info", "read", "Show which switches are on (no secrets).", _schema({}), d.vanta_info, ()),
        listing("vanta_list_frameworks", "List compliance frameworks (SOC 2, ISO 27001, ...) with control/test progress.", r.vanta_list_frameworks),
        one("vanta_get_framework", "Read one framework and its progress.", r.vanta_get_framework, "framework_id"),
        listing("vanta_list_framework_controls", "List the controls of a framework.", r.vanta_list_framework_controls,
                {"framework_id": _STR}, ["framework_id"]),
        listing("vanta_list_controls", "List controls (optionally for one framework).", r.vanta_list_controls, {"framework_id": _STR}),
        one("vanta_get_control", "Read one control.", r.vanta_get_control, "control_id"),
        listing("vanta_list_control_tests", "List the tests behind a control.", r.vanta_list_control_tests, {"control_id": _STR}, ["control_id"]),
        listing("vanta_list_tests", "List tests with pass/fail result.", r.vanta_list_tests,
                {"status": {"type": "string", "enum": ["passing", "failing", "in_progress", "deactivated", "na"]},
                 "framework_id": _STR, "category": _STR}),
        one("vanta_get_test", "Read one test (description, failure text, remediation).", r.vanta_get_test, "test_id"),
        listing("vanta_list_test_entities", "Failing-test details: the resources a test flags.", r.vanta_list_test_entities,
                {"test_id": _STR, "failing_only": _BOOL}, ["test_id"]),
        listing("vanta_list_vulnerabilities", "List vulnerabilities with SLA due dates; optional overdue/due-soon filter.",
                r.vanta_list_vulnerabilities,
                {"severity": {"type": "string", "enum": ["low", "medium", "high", "critical"]}, "fix_available": _BOOL,
                 "overdue_only": _BOOL, "due_within_days": {"type": "integer", "minimum": 0, "maximum": 365}}),
        listing("vanta_list_people", "List people and their compliance task status (e-mail omitted unless enabled).", r.vanta_list_people),
        listing("vanta_list_computers", "List monitored devices and their compliance checks.", r.vanta_list_computers),
        listing("vanta_list_vendors", "List vendors with risk level and review dates.", r.vanta_list_vendors),
        listing("vanta_list_documents", "List compliance documents with due dates.", r.vanta_list_documents),
        one("vanta_get_document", "Read one document.", r.vanta_get_document, "document_id"),
        listing("vanta_list_document_uploads", "List upload metadata of a document (no file content).",
                r.vanta_list_document_uploads, {"document_id": _STR}, ["document_id"]),
        listing("vanta_list_audits", "List audits.", r.vanta_list_audits),
        listing("vanta_list_evidence_requests", "List evidence requests of an audit.", r.vanta_list_evidence_requests,
                {"audit_id": _STR}, ["audit_id"]),
        ("vanta_posture_digest", "read", "Compliance posture digest: failing tests, overdue vulnerabilities, upcoming due items. Untrusted data.",
         _schema({"due_within_days": {"type": "integer", "minimum": 1, "maximum": 90, "default": 14}, "max_pages": _INT(5, 3),
                  "include_people_devices": _BOOL}), g.vanta_posture_digest,
         ("due_within_days", "max_pages", "include_people_devices")),
        ("vanta_draft_upload_document", "local", "LOCAL draft: upload an evidence file (allow-listed local dir, size-capped). Sends nothing.",
         _schema({"document_id": _STR, "file_path": _STR}, ["document_id", "file_path"]), d.vanta_draft_upload_document,
         ("document_id", "file_path")),
        ("vanta_draft_comment", "local", "LOCAL draft: add a comment to a document or test. Sends nothing.",
         _schema({"target_type": {"type": "string", "enum": ["document", "test"]}, "target_id": _STR, "text": _STR},
                 ["target_type", "target_id", "text"]), d.vanta_draft_comment, ("target_type", "target_id", "text")),
        ("vanta_list_drafts", "local", "List open local drafts.", _schema({}), d.vanta_list_drafts, ()),
        ("vanta_show_draft", "local", "Show the exact content of a local draft and its hash.", _schema({"draft_id": _STR}, ["draft_id"]),
         d.vanta_show_draft, ("draft_id",)),
        ("vanta_discard_draft", "local", "Discard a local draft.", _schema({"draft_id": _STR}, ["draft_id"]), d.vanta_discard_draft,
         ("draft_id",)),
        ("vanta_apply_draft", "write", "APPLY a local draft to Vanta. Needs the user's explicit approval for that draft id and action.",
         _schema({"draft_id": _STR, "approval": _STR}, ["draft_id"]), d.vanta_apply_draft, ("draft_id", "approval")),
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
    except VantaError as e:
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
    step without retries; retryable ones (rate limit, 5xx, network) are re-raised as-is. Nothing is idempotent."""
    names = []
    for name, spec in registry.items():
        def make(spec):
            def h(args, call):
                try:
                    return spec["handler"](args)
                except VantaError as e:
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
