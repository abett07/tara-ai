"""Endpoint allow-list for Microsoft Graph v1.0 (OneDrive / SharePoint document libraries) + the DELEGATED permissions
each one accepts.

Permission names come from the Graph API reference pages read on 2026-12-13 (drive get/list, driveItem get/list children/
search/delta/get content/put content/create folder/update-move/delete/createLink, site search). A permission list here is
"any of": the consent needs at least one. Admin-consent rules, tenant sharing policy and licensing are NOT verified
(see README "Graph caveats"). Only delegated (signed-in user) access is modelled.
"""
import re

GRAPH_HOST = "graph.microsoft.com"
PREFIX = "/v1.0"
_DRV = r"[A-Za-z0-9!_.\-=,]{1,256}"
_ID = _DRV                                   # item ids look like 01ABCDEF... or A1B2C3!123
_ID_NOT_ROOT = r"(?!root(?:/|$))" + _DRV           # writes never address the drive root
_NAME = r"[^/\\:*?\"<>|%\x00-\x1f]{1,255}"
_BASE = r"(?:/me/drive|/drives/(" + _DRV + r"))"
_ITEM = r"(?:/root|/items/(" + _ID + r"))"

READ_SCOPES = ("Files.Read", "Files.Read.All", "Files.ReadWrite", "Files.ReadWrite.All", "Sites.Read.All",
               "Sites.ReadWrite.All")
WRITE_SCOPES = ("Files.ReadWrite", "Files.ReadWrite.All", "Sites.ReadWrite.All")
SITE_SCOPES = ("Sites.Read.All", "Sites.ReadWrite.All")
CONFLICT_PARAM = "@microsoft.graph.conflictBehavior"


class Endpoint:
    def __init__(self, name, method, path_re, params, scopes, side_effect=False, values=None, redirect=False):
        self.name, self.method, self.host = name, method, GRAPH_HOST
        self.pattern = re.compile("^" + PREFIX + path_re + "$")
        self.params, self.scopes, self.side_effect = frozenset(params), tuple(scopes), side_effect
        self.values = values or {}          # param name -> frozenset of the only values accepted
        self.redirect = redirect            # a 302 with a Location header is the NORMAL answer (download)


_PAGE = ("$top", "$skiptoken")
_LIST = [
    Endpoint("drive_get", "GET", _BASE, ("$select",), READ_SCOPES),
    Endpoint("my_drives", "GET", "/me/drives", _PAGE, READ_SCOPES),
    Endpoint("site_drives", "GET", "/sites/(" + _DRV + ")/drives", _PAGE, READ_SCOPES),
    Endpoint("site_drive", "GET", "/sites/(" + _DRV + ")/drive", ("$select",), READ_SCOPES),
    Endpoint("site_search", "GET", "/sites", ("search",) + _PAGE, SITE_SCOPES),
    Endpoint("children", "GET", _BASE + _ITEM + "/children", _PAGE + ("$select", "$orderby"), READ_SCOPES),
    Endpoint("item_get", "GET", _BASE + _ITEM, ("$select",), READ_SCOPES),
    Endpoint("search", "GET", _BASE + r"/root/search\(q='((?:[^'/\\%]|'')+)'\)", _PAGE + ("$select",), READ_SCOPES),
    Endpoint("delta", "GET", _BASE + "/root/delta", ("token", "$top", "$select"), READ_SCOPES),
    Endpoint("download", "GET", _BASE + _ITEM + "/content", (), READ_SCOPES, redirect=True),
    # ---- writes: only reachable through put/post/patch/delete after the approval gate ----
    Endpoint("upload", "PUT", _BASE + "/items/(" + _ID + "):/(" + _NAME + "):/content", (CONFLICT_PARAM,),
             WRITE_SCOPES, True, {CONFLICT_PARAM: frozenset(["fail", "rename"])}),     # never "replace"
    Endpoint("mkdir", "POST", _BASE + _ITEM + "/children", (), WRITE_SCOPES, True),
    Endpoint("update", "PATCH", _BASE + "/items/(" + _ID_NOT_ROOT + ")", (), WRITE_SCOPES, True),
    Endpoint("delete", "DELETE", _BASE + "/items/(" + _ID_NOT_ROOT + ")", (), WRITE_SCOPES, True),   # recycle bin only
    Endpoint("create_link", "POST", _BASE + "/items/(" + _ID_NOT_ROOT + ")/createLink", (), WRITE_SCOPES, True),
]
ENDPOINTS = {e.name: e for e in _LIST}
# deliberately NOT present: permanentDelete, copy, restore, invite/grant, permissions, upload sessions, checkin/out,
# any /content PUT that could replace an existing file (conflictBehavior=replace is refused above).


def norm_scope(s):
    """Accept 'Files.Read' or 'https://graph.microsoft.com/Files.Read'; compare case-insensitively."""
    return str(s).strip().rsplit("/", 1)[-1].lower()
