"""Compliance posture digest: failing tests, overdue vulnerabilities and upcoming due items. Read-only (GET only).

Each section is fetched separately. If a section is refused (scope, plan, 404, rate limit) it is listed under
sections_unavailable and the rest of the digest is still returned; auth or disabled-feature errors are not swallowed.
Results are bounded: max_pages per section and a cap on listed items. complete=False means more data existed."""
import datetime

from . import norm
from .base import ToolsBase
from .common import UTC, as_int, collect, parse_dt
from .core import wrap
from .errors import (AccessDenied, AuthRequired, BadRequest, FeatureDisabled, NotFound, RateLimited, ScopeMissing,
                     ServerError, TransportError, VantaError)

SHOW = 15
_SOFT = (ScopeMissing, AccessDenied, NotFound, BadRequest, RateLimited, ServerError, TransportError)
_DONE = {"complete", "completed", "done", "ok", "accepted", "approved"}
_OK_TASKS = {"complete", "completed", "ok", "done", "na", "not_applicable"}


def _day(d):
    return d.strftime("%Y-%m-%d")


class Digest(ToolsBase):
    def _section(self, name, missing, fn):
        try:
            return fn()
        except (AuthRequired, FeatureDisabled):
            raise
        except _SOFT as e:
            missing[name] = e.code
        except VantaError as e:
            missing[name] = e.code
        return None

    def vanta_posture_digest(self, due_within_days=14, max_pages=3, include_people_devices=True):
        self.core.enabled()
        days = as_int(due_within_days, 1, 90, 14, "due_within_days")
        pages = as_int(max_pages, 1, 5, 3, "max_pages")
        now = datetime.datetime.fromtimestamp(self.core.clock(), UTC)
        horizon = now + datetime.timedelta(days=days)
        missing, lines, out = {}, [], {}
        http = self.http
        inc = self.cfg.include_people_email

        # failing tests
        def tests():
            items, nxt, _p = collect(http, "/tests", {"statusFilter": norm.TEST_STATUS_FILTER["failing"]}, 100, pages, None, norm.norm_test)
            return items, nxt is None
        r = self._section("failing_tests", missing, tests)
        if r:
            items, comp = r
            out["failing_tests"] = {"count": len(items), "complete": comp, "items": [
                {k: t[k] for k in ("id", "name", "category", "last_run", "injection_hints")} for t in items[:SHOW]]}
            lines.append("%d failing test(s)%s" % (len(items), "" if comp else " (at least; more pages exist)"))

        # vulnerabilities
        def vulns():
            items, nxt, _p = collect(http, "/vulnerabilities", {}, 100, pages, None, norm.norm_vuln)
            return items, nxt is None
        r = self._section("vulnerabilities", missing, vulns)
        if r:
            items, comp = r
            dated = [(parse_dt(v["sla_deadline"]), v) for v in items]
            over = sorted([(d, v) for d, v in dated if d and d < now], key=lambda x: x[0])
            soon = sorted([(d, v) for d, v in dated if d and now <= d <= horizon], key=lambda x: x[0])
            row = lambda dv: {"id": dv[1]["id"], "name": dv[1]["name"], "severity": dv[1]["severity"],  # noqa: E731
                              "sla_deadline": dv[1]["sla_deadline"], "days_overdue": (now - dv[0]).days}
            out["vulnerabilities"] = {"scanned": len(items), "complete": comp, "no_sla_date": sum(1 for d, _v in dated if d is None),
                                      "overdue": {"count": len(over), "items": [row(x) for x in over[:SHOW]]},
                                      "due_soon": {"count": len(soon), "items": [row(x) for x in soon[:SHOW]]}}
            lines.append("%d overdue vulnerabilit%s%s; %d due within %d day(s)" % (
                len(over), "y" if len(over) == 1 else "ies", " (oldest due %s)" % _day(over[0][0]) if over else "", len(soon), days))

        # upcoming due items: documents
        def docs():
            items, nxt, _p = collect(http, "/documents", {}, 100, pages, None, norm.norm_document)
            return items, nxt is None
        r = self._section("documents", missing, docs)
        due = {"documents": [], "evidence_requests": []}
        docs_ok = r is not None
        if r:
            items, comp = r
            for dct in items:
                d = parse_dt(dct["next_due"])
                if d and d <= horizon and str(dct["status"] or "").lower() not in _DONE:
                    due["documents"].append((d, {"id": dct["id"], "title": dct["title"], "due": dct["next_due"], "overdue": d < now}))

        # upcoming due items: evidence requests of (at most 3) audits
        def evidence():
            audits, _n, _p = collect(http, "/audits", {}, 20, 1, None, norm.norm_audit)
            found = []
            for a in audits[:3]:
                evs, _n2, _p2 = collect(http, "/audits/%s/evidence-requests" % a["id"], {}, 100, pages, None, norm.norm_evidence)
                for e in evs:
                    d = parse_dt(e["due"])
                    if d and d <= horizon and str(e["status"] or "").lower() not in _DONE:
                        found.append((d, {"id": e["id"], "audit_id": a["id"], "title": e["title"], "due": e["due"], "overdue": d < now}))
            return found
        r = self._section("evidence_requests", missing, evidence)
        if r is not None:
            due["evidence_requests"] = r
        if r is not None or docs_ok:
            for k in due:
                due[k].sort(key=lambda x: x[0])
            out["upcoming_due"] = {"window_days": days, **{k: {"count": len(v), "items": [x[1] for x in v[:SHOW]]} for k, v in due.items()}}
            lines.append("%d document(s) and %d evidence request(s) due within %d day(s) or overdue" % (
                len(due["documents"]), len(due["evidence_requests"]), days))

        if include_people_devices is not False:
            def people():
                items, nxt, _p = collect(http, "/people", {}, 100, pages, None, lambda p: norm.norm_person(p, False))
                bad = [p for p in items if p["task_status"] and p["task_status"].lower() not in _OK_TASKS
                       and str(p["employment_status"] or "").lower() not in ("former", "offboarded", "inactive")]
                return len(items), len(bad), nxt is None
            r = self._section("people", missing, people)
            if r:
                out["people"] = {"scanned": r[0], "with_open_tasks": r[1], "complete": r[2],
                                 "note": "Heuristic: counts people whose task status is not complete (field names are assumptions)."}
                lines.append("%d of %d people have open compliance tasks" % (r[1], r[0]))

            def devices():
                items, nxt, _p = collect(http, "/monitored-computers", {}, 100, pages, None, norm.norm_computer)
                bad = [c for c in items if any(c[k] is False for k in ("disk_encrypted", "antivirus", "password_manager", "screen_lock"))]
                return len(items), len(bad), nxt is None
            r = self._section("devices", missing, devices)
            if r:
                out["devices"] = {"scanned": r[0], "with_failed_checks": r[1], "complete": r[2],
                                  "note": "Heuristic: counts devices where a known check field is explicitly false."}
                lines.append("%d of %d devices have a failed check" % (r[1], r[0]))
        return wrap("vanta:posture_digest", as_of=now.strftime("%Y-%m-%dT%H:%M:%SZ"), summary=lines, sections_unavailable=missing,
                    **out)
