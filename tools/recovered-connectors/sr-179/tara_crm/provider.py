"""Provider-neutral CRM adapter interface. Adapters return RAW records and never apply policy; the tools
layer filters fields, scrubs PII, caps sizes and wraps results as untrusted.

record = {"id": str, "properties": {canonical_field: value}, "created": str|None, "updated": str|None}
list-style methods return (records, next_cursor_or_None). Object types: contact, company, deal, note.
"""
from .errors import Unsupported


class CrmProvider:
    name = "base"
    supports_writes = False

    def search(self, otype, query, fields, limit, cursor):
        raise Unsupported("search is not supported by this adapter")

    def get(self, otype, oid, fields):
        raise Unsupported("get is not supported by this adapter")

    def list(self, otype, fields, limit, cursor):
        raise Unsupported("list is not supported by this adapter")

    def related(self, otype, oid, to_type, fields, limit, cursor):
        raise Unsupported("related is not supported by this adapter")

    def pipelines(self):
        raise Unsupported("pipelines are not supported by this adapter")

    def apply(self, kind, payload):
        raise Unsupported("writes are not supported by this adapter")
