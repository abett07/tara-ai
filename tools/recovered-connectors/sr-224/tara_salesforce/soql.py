"""Safe SOQL/SOSL construction. There is NO way to pass raw SOQL fragments: identifiers are validated against
patterns (and optional allow-lists) and every value is turned into a typed literal here. Strings are escaped
per the SOQL rules; control characters are refused. bind() offers :name placeholders for fixed templates."""
import datetime
import decimal
import math
import re

from .errors import InvalidQuery

_IDENT = re.compile(r"^[A-Za-z][A-Za-z0-9_]{0,79}(\.[A-Za-z][A-Za-z0-9_]{0,79})?$")
_PARAM = re.compile(r":([A-Za-z_][A-Za-z0-9_]{0,40})")
MAX_STRING = 1000
MAX_IN = 200
OPS = ("=", "!=", "<", "<=", ">", ">=", "LIKE", "IN", "NOT IN", "CONTAINS", "STARTS_WITH", "ENDS_WITH",
       "IS_NULL", "NOT_NULL")
_ESC = {"\\": "\\\\", "'": "\\'", '"': '\\"', "\n": "\\n", "\r": "\\r", "\t": "\\t", "\b": "\\b", "\f": "\\f"}
_CTRL = re.compile("[\u0000-\u0008\u000b\u000e-\u001f\u007f\u2028\u2029]")


def ident(name, allowed=None):
    if not isinstance(name, str) or not _IDENT.match(name):
        raise InvalidQuery("invalid identifier")
    if allowed is not None and name not in allowed:
        raise InvalidQuery("identifier not allowed: %s" % name[:40])
    return name


def quote_string(value, like=False):
    """Return a single-quoted SOQL string literal. like=True also escapes the LIKE wildcards % and _."""
    if not isinstance(value, str):
        raise InvalidQuery("string value required")
    if len(value) > MAX_STRING:
        raise InvalidQuery("string value too long")
    if _CTRL.search(value):
        raise InvalidQuery("control characters are not allowed in values")
    out = []
    for ch in value:
        if like and ch in "%_":
            out.append("\\" + ch)
        else:
            out.append(_ESC.get(ch, ch))
    return "'" + "".join(out) + "'"


def literal(value):
    """Typed literal for one value: bool/int/float/Decimal/date/datetime/None/str (never raw text)."""
    if value is None:
        return "null"
    if isinstance(value, bool):
        return "true" if value else "false"
    if isinstance(value, int):
        return str(value)
    if isinstance(value, float):
        if not math.isfinite(value):
            raise InvalidQuery("number must be finite")
        return repr(value)
    if isinstance(value, decimal.Decimal):
        if not value.is_finite():
            raise InvalidQuery("number must be finite")
        return format(value, "f")
    if isinstance(value, datetime.datetime):
        if value.tzinfo is None:
            raise InvalidQuery("datetime must be timezone-aware")
        return value.astimezone(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    if isinstance(value, datetime.date):
        return value.isoformat()
    if isinstance(value, str):
        return quote_string(value)
    raise InvalidQuery("unsupported value type")


def _list_literal(values):
    if isinstance(values, (str, bytes)) or not isinstance(values, (list, tuple)) or not values:
        raise InvalidQuery("IN needs a non-empty list")
    if len(values) > MAX_IN:
        raise InvalidQuery("IN list too long")
    if any(isinstance(v, (list, tuple, dict, set)) or v is None for v in values):
        raise InvalidQuery("IN values must be simple, non-null values")
    return "(" + ",".join(literal(v) for v in values) + ")"


def condition(field, op, value=None, allowed_fields=None):
    f = ident(field, allowed_fields)
    op = op.upper().replace("_", " ") if isinstance(op, str) and op.upper() in ("IS_NULL", "NOT_NULL") else op
    key = op.upper() if isinstance(op, str) else op
    if key == "IS NULL":
        return "%s = null" % f
    if key == "NOT NULL":
        return "%s != null" % f
    if key in ("IN", "NOT IN"):
        return "%s %s %s" % (f, key, _list_literal(value))
    if key in ("CONTAINS", "STARTS_WITH", "ENDS_WITH"):
        s = quote_string(value, like=True)
        inner = s[1:-1]
        pat = {"CONTAINS": "'%" + inner + "%'", "STARTS_WITH": "'" + inner + "%'", "ENDS_WITH": "'%" + inner + "'"}[key]
        return "%s LIKE %s" % (f, pat)
    if key == "LIKE":
        return "%s LIKE %s" % (f, quote_string(value, like=False))
    if key in ("=", "!=", "<", "<=", ">", ">="):
        return "%s %s %s" % (f, key, literal(value))
    raise InvalidQuery("operator not allowed")


class SoqlBuilder:
    """SoqlBuilder("Account", allowed_fields={...}).select("Id","Name").where("Name","CONTAINS","x").limit(10).build()"""

    def __init__(self, sobject, allowed_objects=None, allowed_fields=None):
        self.sobject = ident(sobject, allowed_objects)
        if "." in self.sobject:
            raise InvalidQuery("invalid object name")
        self._allowed = None if allowed_fields is None else set(allowed_fields) | {"Id"}
        self._sel, self._where, self._logic, self._order, self._limit = [], [], "AND", [], None

    def select(self, *fields):
        for f in fields:
            self._sel.append(ident(f, self._allowed))
        return self

    def where(self, field, op, value=None):
        self._where.append(condition(field, op, value, self._allowed))
        return self

    def logic(self, which):
        if which not in ("AND", "OR"):
            raise InvalidQuery("logic must be AND or OR")
        self._logic = which
        return self

    def order_by(self, field, direction="ASC"):
        if direction not in ("ASC", "DESC"):
            raise InvalidQuery("direction must be ASC or DESC")
        self._order.append("%s %s" % (ident(field, self._allowed), direction))
        return self

    def limit(self, n):
        if isinstance(n, bool) or not isinstance(n, int) or n < 1 or n > 2000:
            raise InvalidQuery("limit must be 1..2000")
        self._limit = n
        return self

    def build(self):
        if not self._sel:
            raise InvalidQuery("select at least one field")
        parts = ["SELECT " + ", ".join(dict.fromkeys(self._sel)), "FROM " + self.sobject]
        if self._where:
            parts.append("WHERE " + (" %s " % self._logic).join(self._where))
        if self._order:
            parts.append("ORDER BY " + ", ".join(self._order))
        if self._limit is not None:
            parts.append("LIMIT %d" % self._limit)
        return " ".join(parts)


_BAD_TEMPLATE = re.compile(r"['\"\\;]|--|/\*|\*/|\u0000")


def bind(template, **params):
    """Fill a FIXED template ("SELECT Id FROM Account WHERE Name = :n") with typed literals.
    The template itself may not contain quotes, backslashes, semicolons or comments; every :name must be
    supplied and no extra parameters are accepted. Values can never change the query structure."""
    if not isinstance(template, str) or _BAD_TEMPLATE.search(template):
        raise InvalidQuery("template may not contain quotes, backslashes, semicolons or comments")
    names = _PARAM.findall(template)
    if set(names) != set(params):
        raise InvalidQuery("parameters do not match the placeholders")
    return _PARAM.sub(lambda m: literal(params[m.group(1)]), template)


_SOSL_RESERVED = set('?&|!{}[]()^~*:\\"\'+-')


def sosl_escape(text):
    """Escape a FIND {...} term: reserved characters get a backslash; control characters are refused."""
    if not isinstance(text, str) or not text.strip():
        raise InvalidQuery("search text required")
    if len(text) > 200 or _CTRL.search(text) or "\n" in text:
        raise InvalidQuery("search text too long or has control characters")
    return "".join("\\" + c if c in _SOSL_RESERVED else c for c in text)


def build_sosl(text, returning, limit=20, scope="NAME"):
    """FIND {text} IN NAME|ALL FIELDS RETURNING Type(F1,F2),... LIMIT n. returning: {"Account": ["Id","Name"]}."""
    if not returning:
        raise InvalidQuery("returning is required")
    if isinstance(limit, bool) or not isinstance(limit, int) or not 1 <= limit <= 200:
        raise InvalidQuery("limit must be 1..200")
    if scope not in ("NAME", "ALL"):
        raise InvalidQuery("scope must be NAME or ALL")
    items = []
    for t, flds in returning.items():
        if "." in ident(t) or not flds:
            raise InvalidQuery("invalid RETURNING entry")
        items.append("%s(%s)" % (t, ",".join(dict.fromkeys(ident(f) for f in flds))))
    return "FIND {%s} IN %s FIELDS RETURNING %s LIMIT %d" % (sosl_escape(text), scope, ", ".join(items), limit)
