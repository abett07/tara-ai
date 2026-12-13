"""Normalizers: Vanta JSON -> small sanitized dicts. ALL FIELD NAMES ARE ASSUMPTIONS (several spellings are tried via
pick()); verify against real responses. Every free-text field goes through content.one_line / content.block."""
from .common import date_out, num, pct, pick, s
from .content import block, injection_hints

TEST_RESULT = {"OK": "pass", "NEEDS_ATTENTION": "fail", "IN_PROGRESS": "in_progress", "DEACTIVATED": "deactivated",
               "NA": "not_applicable", "INVALID": "invalid"}
# user-facing status word -> API statusFilter value (ASSUMED)
TEST_STATUS_FILTER = {"passing": "OK", "failing": "NEEDS_ATTENTION", "in_progress": "IN_PROGRESS",
                      "deactivated": "DEACTIVATED", "na": "NA"}
SEVERITIES = ("low", "medium", "high", "critical")


def _id(d):
    i = d.get("id")
    return s(i, 128) if isinstance(i, str) and i.strip() else None


def _hints(*texts):
    return injection_hints("\n".join(t for t in texts if isinstance(t, str)))


def _name(v):
    if isinstance(v, dict):
        v = pick(v, "display", "displayName", "full", "name")
    return s(v, 160)


def norm_framework(f):
    i = _id(f)
    if i is None:
        return None
    done, total = num(pick(f, "numControlsCompleted", "controlsCompleted")), num(pick(f, "numControlsTotal", "controlsTotal"))
    tp, tt = num(pick(f, "numTestsPassing", "testsPassing")), num(pick(f, "numTestsTotal", "testsTotal"))
    return {"id": i, "name": s(pick(f, "displayName", "name", "shorthandName"), 120), "short_name": s(f.get("shorthandName"), 60),
            "controls_completed": done, "controls_total": total, "controls_percent": pct(done, total),
            "tests_passing": tp, "tests_total": tt, "tests_percent": pct(tp, tt)}


def norm_control(c):
    i = _id(c)
    if i is None:
        return None
    desc = block(c.get("description"), 400)
    return {"id": i, "name": s(c.get("name"), 160), "domain": s(pick(c, "domain", "category"), 80),
            "status": s(pick(c, "status", "state"), 40), "description": desc, "injection_hints": _hints(desc)}


def norm_test(t):
    i = _id(t)
    if i is None:
        return None
    raw = s(pick(t, "status", "testStatus"), 40)
    raw = raw.upper() if raw else None
    desc, rem, fail = block(t.get("description"), 400), block(t.get("remediation"), 400), block(
        pick(t, "failureDescription", "failureReason"), 400)
    return {"id": i, "name": s(t.get("name"), 200), "category": s(t.get("category"), 80), "status": raw,
            "result": TEST_RESULT.get(raw, raw.lower() if raw else None), "last_run": date_out(pick(t, "lastTestRunDate", "lastRunAt")),
            "description": desc, "failure_description": fail, "remediation": rem, "injection_hints": _hints(desc, rem, fail)}


def norm_entity(e):
    i = _id(e)
    if i is None:
        return None
    reason = block(pick(e, "failureDescription", "failureReason", "reason"), 300)
    return {"id": i, "entity_type": s(pick(e, "entityType", "type"), 60), "name": s(pick(e, "displayName", "name"), 200),
            "status": s(pick(e, "entityStatus", "status"), 40), "failure_reason": reason, "injection_hints": _hints(reason)}


def norm_vuln(v):
    i = _id(v)
    if i is None:
        return None
    sev = s(v.get("severity"), 20)
    desc = block(v.get("description"), 300)
    fix = pick(v, "isFixAvailable", "fixAvailable")
    return {"id": i, "name": s(pick(v, "name", "title"), 200), "severity": sev.lower() if sev else None,
            "sla_deadline": date_out(pick(v, "slaDeadline", "slaDeadlineDate")),
            "first_detected": date_out(pick(v, "firstDetectedAt", "createdAt")),
            "fix_available": fix if isinstance(fix, bool) else None, "target": s(pick(v, "targetId", "assetId"), 128),
            "package": s(pick(v, "packageIdentifier", "package"), 160), "description": desc, "injection_hints": _hints(desc)}


def _flag(d, *keys):
    v = pick(d, *keys)
    return v if isinstance(v, bool) else None


def norm_person(p, include_email=False):
    i = _id(p)
    if i is None:
        return None
    ts = p.get("tasksSummary")
    out = {"id": i, "name": _name(pick(p, "name", "displayName")), "role": s(pick(p, "jobTitle", "role"), 100),
           "employment_status": s(pick(p, "employmentStatus", "status"), 40),
           "task_status": s(pick(ts, "status") if isinstance(ts, dict) else pick(p, "taskStatus"), 40),
           "start_date": date_out(pick(p, "startDate")), "end_date": date_out(pick(p, "endDate"))}
    if include_email:
        out["email"] = s(p.get("email"), 254)
    return out


def norm_computer(c):
    i = _id(c)
    if i is None:
        return None
    os_ = c.get("operatingSystem")
    return {"id": i, "name": s(pick(c, "hostname", "name", "serialNumber"), 160),
            "os": s(pick(os_, "name") if isinstance(os_, dict) else os_, 80),
            "disk_encrypted": _flag(c, "isEncrypted", "diskEncrypted"), "antivirus": _flag(c, "hasAntivirus", "antivirusInstalled"),
            "password_manager": _flag(c, "hasPasswordManager"), "screen_lock": _flag(c, "hasScreenLock", "screenLockEnabled"),
            "last_check": date_out(pick(c, "lastCheckDate", "lastCheckedAt"))}


def norm_vendor(v):
    i = _id(v)
    if i is None:
        return None
    return {"id": i, "name": s(v.get("name"), 160), "status": s(pick(v, "status", "state"), 40),
            "risk_level": s(pick(v, "inherentRiskLevel", "riskLevel"), 40),
            "next_review": date_out(pick(v, "nextSecurityReviewDueDate", "nextReviewDate")),
            "contract_end": date_out(pick(v, "contractRenewalDate", "contractEndDate"))}


def norm_document(d):
    i = _id(d)
    if i is None:
        return None
    desc = block(d.get("description"), 300)
    return {"id": i, "title": s(pick(d, "title", "name"), 200), "category": s(d.get("category"), 80),
            "status": s(pick(d, "uploadStatus", "status"), 40), "next_due": date_out(pick(d, "nextDueDate", "renewalDate", "dueDate")),
            "last_uploaded": date_out(pick(d, "lastUploadedAt", "uploadedAt")), "cadence": s(pick(d, "cadence", "frequency"), 40),
            "description": desc, "injection_hints": _hints(desc)}


def norm_upload(u):
    i = _id(u)
    if i is None:
        return None
    return {"id": i, "file_name": s(pick(u, "fileName", "filename", "name"), 200), "uploaded_at": date_out(pick(u, "createdAt", "uploadedAt")),
            "effective_at": date_out(pick(u, "effectiveAtDate", "effectiveAt"))}


def norm_audit(a):
    i = _id(a)
    if i is None:
        return None
    return {"id": i, "name": s(pick(a, "auditName", "name"), 160), "framework": s(pick(a, "framework", "frameworkName"), 80),
            "status": s(a.get("status"), 40), "period_start": date_out(pick(a, "auditPeriodStartDate", "periodStart")),
            "period_end": date_out(pick(a, "auditPeriodEndDate", "periodEnd"))}


def norm_evidence(e):
    i = _id(e)
    if i is None:
        return None
    t = block(pick(e, "title", "name", "description"), 300)
    return {"id": i, "title": t, "status": s(e.get("status"), 40), "due": date_out(pick(e, "dueDate", "due")),
            "injection_hints": _hints(t)}
