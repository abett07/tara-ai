"""Adapter that lets Salesforce plug into the SR-179 CRM connector (tara_crm.CrmProvider interface).

Same method names/signatures as tara_crm.provider.CrmProvider: search/get/list/related/pipelines/apply, records are
{"id", "properties": {canonical_field: value}, "created", "updated"}; list-style methods return (records, cursor).
Canonical names are SR-179's (HubSpot internal names); unmapped ones are simply omitted. tara_crm is NOT imported,
so this package stays standalone. The adapter enforces this package's own field allow-lists and write
allow-lists too (defence in depth; SR-179's CrmTools applies its own policy on top)."""
from .config import OBJECT_TYPES, valid_id
from .errors import TargetNotAllowed, Unsupported
from .soql import SoqlBuilder, build_sosl

TYPE_MAP = {"contact": "Contact", "company": "Account", "deal": "Opportunity", "note": "Task"}
FIELD_MAP = {
    "contact": {"firstname": "FirstName", "lastname": "LastName", "jobtitle": "Title", "company": "Account.Name"},
    "company": {"name": "Name", "domain": "Website", "industry": "Industry", "numberofemployees": "NumberOfEmployees",
                "annualrevenue": "AnnualRevenue", "city": "BillingCity", "state": "BillingState",
                "country": "BillingCountry"},
    "deal": {"dealname": "Name", "amount": "Amount", "dealstage": "StageName", "closedate": "CloseDate",
             "dealtype": "Type"},
    "note": {"body": "Description", "timestamp": "CreatedDate"},
}
_REL = {  # (from, to) -> (SF type to read, filter field)
    ("company", "contact"): ("Contact", "AccountId"), ("company", "deal"): ("Opportunity", "AccountId"),
    ("company", "note"): ("Task", "WhatId"), ("deal", "note"): ("Task", "WhatId"), ("contact", "note"): ("Task", "WhoId"),
}


class CrmCompatProvider:
    name = "salesforce"

    def __init__(self, provider, config):
        self.p, self.cfg = provider, config

    @property
    def supports_writes(self):
        return self.cfg.writes_enabled is True and getattr(self.p, "supports_writes", False)

    def _sf(self, otype):
        t = TYPE_MAP.get(otype)
        if t is None or t not in self.cfg.allowed_objects:
            raise Unsupported("object type is not available")
        return t

    def _cols(self, otype, fields):
        t, m = self._sf(otype), FIELD_MAP[otype]
        allowed = set(self.cfg.fields_for(t))
        pairs = [(c, m[c]) for c in fields if c in m and m[c] in allowed]
        return t, pairs

    def _rec(self, rec, pairs):
        props = {}
        for c, f in pairs:
            if "." in f:
                a, b = f.split(".", 1)
                v = (rec.get(a) or {}).get(b) if isinstance(rec.get(a), dict) else None
            else:
                v = rec.get(f)
            if v is not None:
                props[c] = v
        return {"id": rec.get("Id"), "properties": props, "created": rec.get("CreatedDate"),
                "updated": rec.get("LastModifiedDate")}

    def _select(self, t, pairs):
        return ["Id"] + [f for _c, f in pairs] + (["LastModifiedDate"] if "LastModifiedDate" in self.cfg.fields_for(t) else [])

    def _run(self, t, pairs, limit, cursor, where=None, order="LastModifiedDate"):
        b = SoqlBuilder(t, allowed_fields=set(self.cfg.fields_for(t)) | {"AccountId"} | ({"WhoId", "WhatId"} if t == "Task" else set()))
        b.select(*self._select(t, pairs))
        if where:
            b.where(*where)
        b.order_by(order, "DESC").limit(max(1, min(int(limit), self.cfg.max_results)))
        recs, nxt, _tot = self.p.query(b.build(), cursor)
        return [self._rec(r, pairs) for r in recs if isinstance(r, dict)], nxt

    def list(self, otype, fields, limit, cursor):
        t, pairs = self._cols(otype, fields)
        return self._run(t, pairs, limit, cursor)

    def get(self, otype, oid, fields):
        t, pairs = self._cols(otype, fields)
        if not valid_id(oid, t):
            raise ValueError("invalid id")
        recs, _n = self._run(t, pairs, 1, None, where=("Id", "=", oid))
        if not recs:
            from .errors import NotFound
            raise NotFound("not found")
        return recs[0]

    def search(self, otype, query, fields, limit, cursor):
        if otype == "note":
            raise Unsupported("search is not supported for notes")
        t, pairs = self._cols(otype, fields)
        cols = ["Id"] + [f for _c, f in pairs if "." not in f]
        recs = self.p.search(build_sosl(query, {t: cols}, max(1, min(int(limit), 200)), scope="NAME"))
        return [self._rec(r, pairs) for r in recs if isinstance(r, dict)], None

    def related(self, otype, oid, to_type, fields, limit, cursor):
        rel = _REL.get((otype, to_type))
        if rel is None:
            raise Unsupported("this association is not supported")
        t, pairs = self._cols(to_type, fields)
        if not valid_id(oid, TYPE_MAP[otype]):
            raise ValueError("invalid id")
        return self._run(t, pairs, limit, cursor, where=(rel[1], "=", oid))

    def pipelines(self):
        b = SoqlBuilder("OpportunityStage", allowed_fields=set(self.cfg.fields_for("OpportunityStage")))
        b.select("ApiName", "MasterLabel", "SortOrder").where("IsActive", "=", True).order_by("SortOrder").limit(200)
        recs, _n, _t = self.p.query(b.build())
        return [{"id": "opportunity-stages", "label": "Opportunity stages",
                 "stages": [{"id": r.get("ApiName"), "label": r.get("MasterLabel"), "order": r.get("SortOrder")}
                            for r in recs if isinstance(r, dict)]}]

    def apply(self, kind, payload):
        if not self.supports_writes:
            raise Unsupported("writes are not enabled")
        otype, oid = payload.get("object_type"), payload.get("object_id")
        t = TYPE_MAP.get(otype)
        if t is None or not valid_id(oid, t) or oid not in self.cfg.write_allowed_ids.get(t, frozenset()):
            raise TargetNotAllowed("record is not on the write allow-list")
        if kind == "add_note":
            body = payload.get("body")
            if not isinstance(body, str) or not body.strip() or len(body) > self.cfg.max_draft_text_chars:
                raise ValueError("invalid note body")
            key = "WhoId" if t in ("Contact", "Lead") else "WhatId"
            fields = {"Subject": "Note", "Description": body.strip(), "Status": "Completed", key: oid}
            return self.p.apply("log_task", {"object_type": "Task", "fields": fields})
        if kind == "update_deal_stage":
            stage = payload.get("stage")
            if t != "Opportunity" or not isinstance(stage, str) or not stage.strip():
                raise ValueError("invalid stage change")
            if self.cfg.write_allowed_stages and stage not in self.cfg.write_allowed_stages:
                raise TargetNotAllowed("stage is not on the write allow-list")
            return self.p.apply("change_stage", {"object_type": "Opportunity", "object_id": oid,
                                                 "fields": {"StageName": stage}, "baseline": {}})
        raise Unsupported("unknown write kind")
