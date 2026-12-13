"""Tool registry: specs with read/write flags compatible with the G2 routines engine and the G1 registry style.

spec = {name, write, side_effecting, local_only, description, inputSchema, handler(args_dict)}
  write:          True only for onedrive_apply_draft (the one tool that can change OneDrive/SharePoint).
  side_effecting: True for the write tool AND for the tools that change LOCAL state (download writes a file, delta moves the
                  stored token): a routines engine must not blindly retry them. idempotent is never claimed.
  local_only:     True for tools that make no network call at all (status and the draft tools).
"""
from .errors import OneDriveError
from .redact import redact

_STR = {"type": "string"}
_BOOL = {"type": "boolean"}
_INT = lambda hi, d: {"type": "integer", "minimum": 1, "maximum": hi, "default": d}  # noqa: E731
_PAGING = {"limit": _INT(500, 50), "max_pages": _INT(5, 3), "page_token": _STR}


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


def build_tool_registry(od):
    t = od.tools
    pg = ("limit", "max_pages", "page_token")
    drive = {"drive_id": _STR}
    specs = [
        ("onedrive_status", "local", "Show the integration's switches and allow-lists (no network).", _schema({}), t.onedrive_status, ()),
        ("onedrive_list_drives", "read", "List the user's drives (OneDrive) or the document libraries of a SharePoint site. Untrusted data.",
         _schema(dict(site_id=_STR, **{k: _PAGING[k] for k in pg})), t.onedrive_list_drives, ("site_id",) + pg),
        ("onedrive_find_sites", "read", "Search SharePoint sites by keyword (work/school accounts only). Untrusted data.",
         _schema(dict(query=_STR, **{k: _PAGING[k] for k in pg}), ["query"]), t.onedrive_find_sites, ("query",) + pg),
        ("onedrive_site_drive", "read", "Default document library of a SharePoint site. Untrusted data.",
         _schema({"site_id": _STR}, ["site_id"]), t.onedrive_site_drive, ("site_id",)),
        ("onedrive_list_children", "read", "List a folder (default: the drive root). drive_id is 'me' or a drive id. Untrusted data.",
         _schema(dict(drive, folder_id=_STR, **{k: _PAGING[k] for k in pg}), ["drive_id"]), t.onedrive_list_children,
         ("drive_id", "folder_id") + pg),
        ("onedrive_get_item", "read", "Metadata of one file or folder (no content, no download URL). Untrusted data.",
         _schema(dict(drive, item_id=_STR), ["drive_id", "item_id"]), t.onedrive_get_item, ("drive_id", "item_id")),
        ("onedrive_search", "read", "Search file names/content in a drive (Graph search; not a full index). Untrusted data.",
         _schema(dict(drive, query=_STR, **{k: _PAGING[k] for k in pg}), ["drive_id", "query"]), t.onedrive_search,
         ("drive_id", "query") + pg),
        ("onedrive_download", "local_effect", "Save one file into the configured download directory (size-capped, never overwrites, content not opened).",
         _schema(dict(drive, item_id=_STR), ["drive_id", "item_id"]), t.onedrive_download, ("drive_id", "item_id")),
        ("onedrive_delta", "local_effect", "Changes since the last committed delta token (first call enumerates the drive). Untrusted data.",
         _schema(dict(drive, from_now=_BOOL, reset=_BOOL, limit=_INT(5000, 500), max_pages=_INT(20, 5), commit=_BOOL)),
         t.onedrive_delta, ("drive_id", "from_now", "reset", "limit", "max_pages", "commit")),
        ("onedrive_delta_commit", "local_effect", "Commit a staged delta token (after onedrive_delta with commit=false).",
         _schema(dict(drive)), t.onedrive_delta_commit, ("drive_id",)),
        ("onedrive_draft_upload", "local", "Create a LOCAL draft: upload a file from upload_dir as a NEW file. Changes nothing remote.",
         _schema(dict(drive, parent_id=_STR, local_path=_STR, name=_STR), ["drive_id", "parent_id", "local_path"]),
         t.onedrive_draft_upload, ("drive_id", "parent_id", "local_path", "name")),
        ("onedrive_draft_create_folder", "local", "Create a LOCAL draft: new folder. Changes nothing remote.",
         _schema(dict(drive, parent_id=_STR, name=_STR), ["drive_id", "parent_id", "name"]), t.onedrive_draft_create_folder,
         ("drive_id", "parent_id", "name")),
        ("onedrive_draft_rename", "local", "Create a LOCAL draft: rename an item. Changes nothing remote.",
         _schema(dict(drive, item_id=_STR, new_name=_STR), ["drive_id", "item_id", "new_name"]), t.onedrive_draft_rename,
         ("drive_id", "item_id", "new_name")),
        ("onedrive_draft_move", "local", "Create a LOCAL draft: move an item to another folder of the same drive.",
         _schema(dict(drive, item_id=_STR, new_parent_id=_STR, new_name=_STR), ["drive_id", "item_id", "new_parent_id"]),
         t.onedrive_draft_move, ("drive_id", "item_id", "new_parent_id", "new_name")),
        ("onedrive_draft_share_link", "local", "Create a LOCAL draft: sharing link (default view + organization only; anonymous needs config, acknowledgement and an expiry).",
         _schema(dict(drive, item_id=_STR, link_type={"type": "string", "enum": ["view", "edit"]},
                      scope={"type": "string", "enum": ["organization", "anonymous"]}, expires_days={"type": "integer", "minimum": 1, "maximum": 365},
                      acknowledge_anonymous=_BOOL), ["drive_id", "item_id"]),
         t.onedrive_draft_share_link, ("drive_id", "item_id", "link_type", "scope", "expires_days", "acknowledge_anonymous")),
        ("onedrive_draft_delete", "local", "Create a LOCAL draft: move an item to the recycle bin (never permanent).",
         _schema(dict(drive, item_id=_STR), ["drive_id", "item_id"]), t.onedrive_draft_delete, ("drive_id", "item_id")),
        ("onedrive_show_draft", "local", "Show a local draft with its content hash.", _schema({"draft_id": _STR}, ["draft_id"]),
         t.onedrive_show_draft, ("draft_id",)),
        ("onedrive_discard_draft", "local", "Discard a local draft.", _schema({"draft_id": _STR}, ["draft_id"]),
         t.onedrive_discard_draft, ("draft_id",)),
        ("onedrive_apply_draft", "write", "Apply a local draft to OneDrive/SharePoint as the signed-in user. Needs the user's explicit approval for that draft id and content hash.",
         _schema({"draft_id": _STR, "approval": _STR}, ["draft_id"]), t.onedrive_apply_draft, ("draft_id", "approval")),
    ]
    reg = {}
    for name, kind, desc, schema, fn, allowed in specs:
        reg[name] = {"name": name, "write": kind == "write", "side_effecting": kind in ("write", "local_effect"),
                     "local_only": kind == "local", "description": desc, "inputSchema": schema,
                     "handler": _handler(fn, allowed, schema["required"])}
    return reg


def call_tool(registry, name, arguments=None):
    """Invoke a tool; map errors to {"isError": True, "error": {...}} (no raw exceptions, tokens, URLs or addresses)."""
    spec = registry.get(name)
    if spec is None:
        return {"isError": True, "error": {"type": "unknown_tool", "message": "unknown tool"}}
    try:
        return {"isError": False, "result": spec["handler"](arguments)}
    except OneDriveError as e:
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
    idempotent=, description=). permanent_error: pass tara_routines.PermanentError so non-retryable failures fail the step
    without retries; retryable ones (rate limit, 5xx, network) are re-raised as-is. Nothing is marked idempotent."""
    names = []
    for name, spec in registry.items():
        def make(spec):
            def h(args, call):
                try:
                    return spec["handler"](args)
                except OneDriveError as e:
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
