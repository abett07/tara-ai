"""Tool registry: {name: {name, description, inputSchema, handler}}. Write tools exist ONLY when
config.writes_enabled is True (and a writer is supplied); apply still re-checks and needs the approver."""
from .auth import EnvTokenProvider
from .config import BoxConfig
from .drafts import ApprovalGate
from .errors import BoxError
from .http import BoxHTTP
from .redact import redact
from .sanitize import wrap
from .tools import BoxTools
from .writes import BoxWriter

_S = {"type": "string"}
_TYPE = {"type": "string", "enum": ["file", "folder"]}
_INT = {"type": "integer", "minimum": 1}


def _schema(props, required=()):
    return {"type": "object", "properties": props, "required": list(required), "additionalProperties": False}


def build_tool_registry(tools, writer=None):
    cfg = tools.config

    def h(fn, allowed):
        def handler(args=None):
            args = dict(args or {})
            extra = set(args) - set(allowed)
            if extra:
                raise ValueError("unexpected arguments: %s" % ", ".join(sorted(extra)))
            return fn(**args)
        return handler

    specs = [
        ("box_info", "Show the connector switches, allow-listed folder ids and size caps (no secrets).",
         _schema({}), lambda: wrap(config=cfg.summary()), ()),
        ("box_list_folder", "List a Box folder (default root '0'). Read-only; results are untrusted data.",
         _schema({"folder_id": _S, "limit": _INT, "marker": _S}), tools.list_folder, ("folder_id", "limit", "marker")),
        ("box_search", "Search Box by name/content (read-only). Only allow-listed folders are returned.",
         _schema({"query": _S, "item_type": {"type": "string", "enum": ["file", "folder", "web_link"]},
                  "file_extensions": {"type": "array", "items": _S}, "ancestor_folder_ids": {"type": "array", "items": _S},
                  "limit": _INT, "offset": {"type": "integer", "minimum": 0}}, ["query"]),
         tools.search, ("query", "item_type", "file_extensions", "ancestor_folder_ids", "limit", "offset")),
        ("box_file_info", "Metadata for one file (incl. etag). Shared-link URLs are never shown.",
         _schema({"file_id": _S}, ["file_id"]), tools.file_info, ("file_id",)),
        ("box_folder_info", "Metadata for one folder.", _schema({"folder_id": _S}, ["folder_id"]),
         tools.folder_info, ("folder_id",)),
        ("box_comments", "Read comments on a file (untrusted text).",
         _schema({"file_id": _S, "limit": _INT, "offset": {"type": "integer", "minimum": 0}}, ["file_id"]),
         tools.comments, ("file_id", "limit", "offset")),
        ("box_events", "Read the Box events stream. stream_position 'now' returns only a fresh position.",
         _schema({"stream_position": _S, "stream_type": {"type": "string", "enum": ["all", "changes", "sync"]},
                  "limit": _INT}), tools.events, ("stream_position", "stream_type", "limit")),
        ("box_download", "Read a text-like file (size-capped, untrusted). Other types: metadata only.",
         _schema({"file_id": _S, "max_bytes": _INT}, ["file_id"]), tools.download, ("file_id", "max_bytes")),
        ("box_download_to_file", "Save a file into the configured download_dir (never overwrites; size-capped).",
         _schema({"file_id": _S, "name": _S}, ["file_id"]), tools.download_to_file, ("file_id", "name")),
    ]
    if writer is not None and cfg.writes_enabled is True:
        w = writer
        specs += [
            ("box_draft_upload", "DRAFT uploading a local file as a NEW Box file. Nothing is sent until approved.",
             _schema({"local_name": _S, "parent_id": _S, "name": _S}, ["local_name", "parent_id"]),
             w.draft_upload, ("local_name", "parent_id", "name")),
            ("box_draft_new_version", "DRAFT a new version of a file (If-Match etag). Nothing is sent until approved.",
             _schema({"file_id": _S, "local_name": _S}, ["file_id", "local_name"]),
             w.draft_new_version, ("file_id", "local_name")),
            ("box_draft_move", "DRAFT moving a file/folder to another allow-listed folder.",
             _schema({"item_id": _S, "item_type": _TYPE, "new_parent_id": _S}, ["item_id", "item_type", "new_parent_id"]),
             w.draft_move, ("item_id", "item_type", "new_parent_id")),
            ("box_draft_copy", "DRAFT copying a file/folder to an allow-listed folder.",
             _schema({"item_id": _S, "item_type": _TYPE, "new_parent_id": _S, "new_name": _S},
                     ["item_id", "item_type", "new_parent_id"]), w.draft_copy,
             ("item_id", "item_type", "new_parent_id", "new_name")),
            ("box_draft_rename", "DRAFT renaming a file/folder (If-Match etag).",
             _schema({"item_id": _S, "item_type": _TYPE, "new_name": _S}, ["item_id", "item_type", "new_name"]),
             w.draft_rename, ("item_id", "item_type", "new_name")),
            ("box_draft_create_folder", "DRAFT creating a folder.",
             _schema({"name": _S, "parent_id": _S}, ["name", "parent_id"]), w.draft_create_folder, ("name", "parent_id")),
            ("box_draft_shared_link", "DRAFT a shared link: collaborators-only by default; 'open' is not possible; "
             "remove=true drafts removing a link.",
             _schema({"item_id": _S, "item_type": _TYPE, "access": {"type": "string", "enum": ["collaborators", "company"]},
                      "expires_at": _S, "can_download": {"type": "boolean"}, "remove": {"type": "boolean"}},
                     ["item_id", "item_type"]), w.draft_shared_link,
             ("item_id", "item_type", "access", "expires_at", "can_download", "remove")),
            ("box_draft_trash", "DRAFT moving an item to Box's trash (recoverable; never permanent).",
             _schema({"item_id": _S, "item_type": _TYPE}, ["item_id", "item_type"]), w.draft_trash, ("item_id", "item_type")),
            ("box_show_draft", "Show a draft exactly as the approver will see it.", _schema({"draft_id": _S}, ["draft_id"]),
             w.show_draft, ("draft_id",)),
            ("box_discard_draft", "Discard a draft.", _schema({"draft_id": _S}, ["draft_id"]), w.discard_draft, ("draft_id",)),
            ("box_apply_draft", "Apply a draft. Needs a human-issued approval token bound to this exact draft.",
             _schema({"draft_id": _S, "approval": _S}, ["draft_id", "approval"]), w.apply, ("draft_id", "approval")),
        ]
    return {n: {"name": n, "description": d, "inputSchema": s, "handler": h(fn, al)} for n, d, s, fn, al in specs}


def call_tool(registry, name, arguments=None):
    """Invoke a tool; errors become {"isError": True, "error": {...}} (no raw exceptions, secrets redacted)."""
    spec = registry.get(name)
    if spec is None:
        return {"isError": True, "error": {"type": "unknown_tool", "message": "unknown tool"}}
    try:
        return {"isError": False, "result": spec["handler"](arguments)}
    except BoxError as e:
        return {"isError": True, "error": {"type": e.code, "message": redact(str(e))}}
    except (ValueError, TypeError) as e:
        return {"isError": True, "error": {"type": "invalid_arguments", "message": redact(str(e))}}


def create_box(config, token_provider=None, transport=None, approver=None, **http_kw):
    """Wire everything. Returns (registry, parts dict). approver defaults to a fresh ApprovalGate (a human UI must
    call parts['gate'].grant(...)); pass your own approver to integrate T.A.R.A.'s approval UI."""
    if not isinstance(config, BoxConfig):
        raise TypeError("config must be a BoxConfig")
    http = BoxHTTP(token_provider or EnvTokenProvider(), transport=transport, **http_kw)
    tools = BoxTools(http, config)
    gate = approver if approver is not None else ApprovalGate(ttl=config.approval_ttl)
    writer = BoxWriter(tools, config, gate) if config.writes_enabled is True else None
    return build_tool_registry(tools, writer), {"http": http, "tools": tools, "writer": writer, "gate": gate}
