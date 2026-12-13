"""Raw Salesforce operations on top of SalesforceHTTP. Returns RAW records and applies NO policy; the tools layer
filters fields, scrubs PII, caps sizes and wraps results as untrusted."""
import re

from .errors import BadRequest, Unsupported
from .http import http_date

_CURSOR = re.compile(r"^01g[A-Za-z0-9]{12,15}-\d{1,7}$")
_NEXT = re.compile(r"/query/(01g[A-Za-z0-9]{12,15}-\d{1,7})$")


class SalesforceProvider:
    name = "salesforce"
    supports_writes = True

    def __init__(self, http):
        self.http = http
        self._v = "/services/data/v" + http.cfg.api_version

    def query(self, soql, cursor=None):
        """Run a SOQL string produced by soql.SoqlBuilder/bind (or continue with a cursor). -> (records, next_cursor, total)."""
        if cursor is not None:
            if not isinstance(cursor, str) or not _CURSOR.match(cursor):
                raise ValueError("invalid cursor")
            data, _ = self.http.request("GET", "%s/query/%s" % (self._v, cursor))
        else:
            data, _ = self.http.request("GET", self._v + "/query", params={"q": soql})
        recs = data.get("records") if isinstance(data, dict) else None
        nxt = _NEXT.search(data.get("nextRecordsUrl") or "") if isinstance(data, dict) else None
        total = data.get("totalSize") if isinstance(data, dict) else None
        return (recs if isinstance(recs, list) else []), (nxt.group(1) if nxt else None), total

    def search(self, sosl):
        data, _ = self.http.request("GET", self._v + "/search", params={"q": sosl})
        recs = data.get("searchRecords") if isinstance(data, dict) else None
        return recs if isinstance(recs, list) else []

    def limits(self):
        data, _ = self.http.request("GET", self._v + "/limits")
        self.http.note_limits_payload(data)
        d = data.get("DailyApiRequests") if isinstance(data, dict) else None
        if not isinstance(d, dict):
            raise BadRequest("limits response had no DailyApiRequests")
        return {"max": d.get("Max"), "remaining": d.get("Remaining")}

    def apply(self, kind, payload):
        """kind: create_record | log_task | update_record | change_stage | delete_record. ONE record per call."""
        t = payload["object_type"]
        if kind in ("create_record", "log_task"):
            data, _ = self.http.request("POST", "%s/sobjects/%s" % (self._v, t), body=dict(payload["fields"]), write=True)
            if not isinstance(data, dict) or data.get("success") is not True or not data.get("id"):
                e = BadRequest("create did not report success")
                e.uncertain = True
                raise e
            return {"id": data["id"]}
        oid = payload["object_id"]
        if kind in ("update_record", "change_stage"):
            hdr = {}
            d = http_date((payload.get("baseline") or {}).get("LastModifiedDate"))
            if d:
                hdr["If-Unmodified-Since"] = d
            self.http.request("PATCH", "%s/sobjects/%s/%s" % (self._v, t, oid), body=dict(payload["fields"]),
                              write=True, extra_headers=hdr)
            return {"id": oid}
        if kind == "delete_record":
            self.http.request("DELETE", "%s/sobjects/%s/%s" % (self._v, t, oid), write=True)
            return {"id": oid}
        raise Unsupported("unknown write kind")
