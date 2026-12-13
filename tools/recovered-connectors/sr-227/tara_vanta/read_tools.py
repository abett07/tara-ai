"""Read-only tools. Every method makes GET requests only (the endpoint table makes anything else impossible here) and
returns results wrapped as untrusted data."""
from . import norm
from .base import ToolsBase
from .common import as_int, check_enum, check_id, collect, page_args, parse_dt, unwrap_one, UTC
from .core import wrap
from .errors import InvalidResponse
import datetime


class ReadTools(ToolsBase):
    def _list(self, source, path, params, limit, max_pages, page_token, fn, key="items", **extra):
        self.core.enabled()
        limit, max_pages = page_args(limit, max_pages)
        items, nxt, pages = collect(self.http, path, params, limit, max_pages, page_token, fn)
        return wrap(source, **{key: items, "count": len(items), "pages_read": pages, "next_page_token": nxt,
                               "complete": nxt is None}, **extra)

    def _one(self, source, path, fn, key):
        self.core.enabled()
        data = unwrap_one(self.http.get(path))
        if not isinstance(data, dict):
            raise InvalidResponse("Vanta returned an unexpected object")
        n = fn(data)
        if n is None:
            raise InvalidResponse("Vanta returned an object without an id")
        return wrap(source, **{key: n})

    # ---- frameworks and controls ----
    def vanta_list_frameworks(self, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:frameworks", "/frameworks", {}, limit, max_pages, page_token, norm.norm_framework, "frameworks")

    def vanta_get_framework(self, framework_id):
        return self._one("vanta:framework", "/frameworks/%s" % check_id(framework_id, "framework_id"), norm.norm_framework, "framework")

    def vanta_list_framework_controls(self, framework_id, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:framework_controls", "/frameworks/%s/controls" % check_id(framework_id, "framework_id"), {},
                          limit, max_pages, page_token, norm.norm_control, "controls", framework_id=framework_id)

    def vanta_list_controls(self, framework_id=None, limit=None, max_pages=None, page_token=None):
        params = {} if framework_id is None else {"frameworkMatchesAny": check_id(framework_id, "framework_id")}
        return self._list("vanta:controls", "/controls", params, limit, max_pages, page_token, norm.norm_control, "controls")

    def vanta_get_control(self, control_id):
        return self._one("vanta:control", "/controls/%s" % check_id(control_id, "control_id"), norm.norm_control, "control")

    def vanta_list_control_tests(self, control_id, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:control_tests", "/controls/%s/tests" % check_id(control_id, "control_id"), {}, limit, max_pages,
                          page_token, norm.norm_test, "tests", control_id=control_id)

    # ---- tests ----
    def vanta_list_tests(self, status=None, framework_id=None, category=None, limit=None, max_pages=None, page_token=None):
        """status: passing | failing | in_progress | deactivated | na (mapped to the ASSUMED API values)."""
        st = check_enum(status, set(norm.TEST_STATUS_FILTER), "status")
        params = {}
        if st:
            params["statusFilter"] = norm.TEST_STATUS_FILTER[st]
        if framework_id is not None:
            params["frameworkFilter"] = check_id(framework_id, "framework_id")
        if category is not None:
            params["categoryFilter"] = check_id(category.replace(" ", "_") if isinstance(category, str) else category, "category")
        return self._list("vanta:tests", "/tests", params, limit, max_pages, page_token, norm.norm_test, "tests", status_filter=st)

    def vanta_get_test(self, test_id):
        return self._one("vanta:test", "/tests/%s" % check_id(test_id, "test_id"), norm.norm_test, "test")

    def vanta_list_test_entities(self, test_id, failing_only=True, limit=None, max_pages=None, page_token=None):
        """Failing-test details: the resources (users, devices, repos, ...) a test flags."""
        params = {"entityStatus": "FAILING"} if failing_only is not False else {}
        return self._list("vanta:test_entities", "/tests/%s/entities" % check_id(test_id, "test_id"), params, limit,
                          max_pages, page_token, norm.norm_entity, "entities", test_id=test_id, failing_only=failing_only is not False)

    # ---- vulnerabilities ----
    def vanta_list_vulnerabilities(self, severity=None, fix_available=None, overdue_only=False, due_within_days=None,
                                   limit=None, max_pages=None, page_token=None):
        """overdue_only / due_within_days are applied here (client side) on the SLA deadline of the pages read."""
        sev = check_enum(severity, set(norm.SEVERITIES), "severity")
        if fix_available is not None and not isinstance(fix_available, bool):
            raise ValueError("fix_available must be true or false")
        if overdue_only is not False and overdue_only is not True:
            raise ValueError("overdue_only must be true or false")
        days = as_int(due_within_days, 0, 365, None, "due_within_days")
        params = {}
        if sev:
            params["severity"] = sev.upper()
        if fix_available is not None:
            params["isFixAvailable"] = "true" if fix_available else "false"
        now = datetime.datetime.fromtimestamp(self.core.clock(), UTC)
        horizon = None if days is None else now + datetime.timedelta(days=days)

        def keep(v):
            n = norm.norm_vuln(v)
            if n is None or not (overdue_only or horizon):
                return n
            d = parse_dt(n["sla_deadline"])
            if d is None:
                return None
            if overdue_only and d < now:
                return n
            if horizon is not None and now <= d <= horizon and not overdue_only:
                return n
            return None
        out = self._list("vanta:vulnerabilities", "/vulnerabilities", params, limit, max_pages, page_token, keep, "vulnerabilities",
                         filtered_client_side=bool(overdue_only or horizon))
        out["as_of"] = now.strftime("%Y-%m-%dT%H:%M:%SZ")
        return out

    # ---- people, devices, vendors ----
    def vanta_list_people(self, limit=None, max_pages=None, page_token=None):
        inc = self.cfg.include_people_email
        return self._list("vanta:people", "/people", {}, limit, max_pages, page_token, lambda p: norm.norm_person(p, inc), "people",
                          emails_included=inc)

    def vanta_list_computers(self, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:computers", "/monitored-computers", {}, limit, max_pages, page_token, norm.norm_computer, "computers")

    def vanta_list_vendors(self, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:vendors", "/vendors", {}, limit, max_pages, page_token, norm.norm_vendor, "vendors")

    # ---- documents, audits, evidence ----
    def vanta_list_documents(self, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:documents", "/documents", {}, limit, max_pages, page_token, norm.norm_document, "documents")

    def vanta_get_document(self, document_id):
        return self._one("vanta:document", "/documents/%s" % check_id(document_id, "document_id"), norm.norm_document, "document")

    def vanta_list_document_uploads(self, document_id, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:document_uploads", "/documents/%s/uploads" % check_id(document_id, "document_id"), {}, limit,
                          max_pages, page_token, norm.norm_upload, "uploads", document_id=document_id)

    def vanta_list_audits(self, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:audits", "/audits", {}, limit, max_pages, page_token, norm.norm_audit, "audits")

    def vanta_list_evidence_requests(self, audit_id, limit=None, max_pages=None, page_token=None):
        return self._list("vanta:evidence_requests", "/audits/%s/evidence-requests" % check_id(audit_id, "audit_id"), {}, limit,
                          max_pages, page_token, norm.norm_evidence, "evidence_requests", audit_id=audit_id)
