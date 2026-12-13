"""Endpoint allow-list for the Vanta REST API and the OAuth scopes each one needs.

!! ASSUMPTION - NOT VERIFIED !! Every path, query-parameter name and scope below is an ASSUMPTION written from memory of
Vanta's public API reference (developer.vanta.com). Nothing was checked against live docs or a live tenant. Verify each
line (and the response field names in norm.py) before relying on it. Only GET and POST exist in this table: there is no
DELETE, PUT or PATCH, and nothing for users, offboarding, test deactivation or evidence removal."""
import re

API_HOST = "api.vanta.com"
PREFIX = "/v1"
TOKEN_URL = "https://api.vanta.com/oauth/token"        # ASSUMPTION: client-credentials token endpoint
READ_SCOPE = "vanta-api.all:read"                      # ASSUMPTION: scope names
WRITE_SCOPE = "vanta-api.all:write"
_ID = r"([A-Za-z0-9_\-.]{1,128})"


class Endpoint:
    def __init__(self, name, method, path_re, params, scopes, side_effect=False, multipart=False):
        self.name, self.method, self.host = name, method, API_HOST
        self.pattern = re.compile("^" + PREFIX + path_re + "$")
        self.params, self.scopes = frozenset(params), tuple(scopes)
        self.side_effect, self.multipart = side_effect, multipart


_PAGE = ("pageSize", "pageCursor")
_R, _W = (READ_SCOPE,), (WRITE_SCOPE,)
_LIST = [
    Endpoint("frameworks", "GET", "/frameworks", _PAGE, _R),
    Endpoint("framework", "GET", "/frameworks/" + _ID, (), _R),
    Endpoint("framework_controls", "GET", "/frameworks/" + _ID + "/controls", _PAGE, _R),
    Endpoint("controls", "GET", "/controls", _PAGE + ("frameworkMatchesAny",), _R),
    Endpoint("control", "GET", "/controls/" + _ID, (), _R),
    Endpoint("control_tests", "GET", "/controls/" + _ID + "/tests", _PAGE, _R),
    Endpoint("tests", "GET", "/tests", _PAGE + ("statusFilter", "frameworkFilter", "categoryFilter"), _R),
    Endpoint("test", "GET", "/tests/" + _ID, (), _R),
    Endpoint("test_entities", "GET", "/tests/" + _ID + "/entities", _PAGE + ("entityStatus",), _R),
    Endpoint("vulnerabilities", "GET", "/vulnerabilities", _PAGE + ("severity", "isFixAvailable"), _R),
    Endpoint("people", "GET", "/people", _PAGE, _R),
    Endpoint("computers", "GET", "/monitored-computers", _PAGE, _R),
    Endpoint("vendors", "GET", "/vendors", _PAGE, _R),
    Endpoint("documents", "GET", "/documents", _PAGE, _R),
    Endpoint("document", "GET", "/documents/" + _ID, (), _R),
    Endpoint("document_uploads", "GET", "/documents/" + _ID + "/uploads", _PAGE, _R),
    Endpoint("audits", "GET", "/audits", _PAGE, _R),
    Endpoint("evidence_requests", "GET", "/audits/" + _ID + "/evidence-requests", _PAGE, _R),
    # ---- writes (reachable only through post()/post_multipart(), after the approval gate) ----
    Endpoint("document_upload", "POST", "/documents/" + _ID + "/uploads", (), _W, True, True),
    Endpoint("document_comment", "POST", "/documents/" + _ID + "/comments", (), _W, True),
    Endpoint("test_comment", "POST", "/tests/" + _ID + "/comments", (), _W, True),
]
ENDPOINTS = {e.name: e for e in _LIST}


def norm_scope(s):
    return str(s).strip().lower()
