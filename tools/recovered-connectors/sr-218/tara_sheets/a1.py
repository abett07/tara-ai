"""A1 notation parsing/formatting for Sheets API v4. Pure functions, no I/O."""
import re
from collections import namedtuple

from .errors import A1Error

MAX_COL, MAX_ROW, MAX_LEN, MAX_TITLE = 18278, 10000000, 200, 100
_CELL = re.compile(r"^\$?([A-Za-z]{1,3})\$?([0-9]{1,8})$")
_COL = re.compile(r"^\$?([A-Za-z]{1,3})$")
_ROW = re.compile(r"^\$?([0-9]{1,8})$")
_SIMPLE = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")
_UNQUOTED = re.compile(r"^[A-Za-z0-9_]+$")
_CTRL = re.compile(r"[\x00-\x1f\x7f]")
_BAD_TITLE = set("[]*?:/\\")

Range = namedtuple("Range", "sheet c1 r1 c2 r2")


def col_to_index(letters):
    """'A' -> 1, 'Z' -> 26, 'AA' -> 27, 'ZZZ' -> 18278."""
    if not isinstance(letters, str) or not re.match(r"^[A-Za-z]{1,3}$", letters):
        raise A1Error("invalid column letters")
    n = 0
    for ch in letters.upper():
        n = n * 26 + (ord(ch) - 64)
    if n > MAX_COL:
        raise A1Error("column beyond ZZZ")
    return n


def index_to_col(n):
    if not isinstance(n, int) or isinstance(n, bool) or n < 1 or n > MAX_COL:
        raise A1Error("column index out of range")
    s = ""
    while n:
        n, rem = divmod(n - 1, 26)
        s = chr(65 + rem) + s
    return s


def _endpoint(tok):
    m = _CELL.match(tok)
    if m:
        c, r = col_to_index(m.group(1)), int(m.group(2))
        kind = "cell"
    elif _COL.match(tok):
        c, r, kind = col_to_index(_COL.match(tok).group(1)), None, "col"
    elif _ROW.match(tok):
        c, r, kind = None, int(_ROW.match(tok).group(1)), "row"
    else:
        raise A1Error("invalid A1 reference")
    if r is not None and not 1 <= r <= MAX_ROW:
        raise A1Error("row out of range")
    return kind, c, r


def _split_sheet(text):
    """Return (sheet|None, rest|None). rest None means no '!' / no quoted form was found."""
    if text.startswith("'"):
        i, name = 1, []
        while True:
            if i >= len(text):
                raise A1Error("unterminated quoted sheet name")
            ch = text[i]
            if ch == "'":
                if text[i + 1:i + 2] == "'":
                    name.append("'")
                    i += 2
                    continue
                i += 1
                break
            name.append(ch)
            i += 1
        rest = text[i:]
        if rest and not rest.startswith("!"):
            raise A1Error("text after quoted sheet name")
        return "".join(name), rest[1:]
    if "!" in text:
        name, rest = text.split("!", 1)
        if not _UNQUOTED.match(name):
            raise A1Error("sheet names with spaces or symbols must be quoted: 'My Sheet'!A1")
        return name, rest
    return None, None


def parse_a1(text):
    """Parse e.g. "Data!A1:C10", "'My Sheet'!A:C", "B2", "Data" (whole sheet). Returns Range(sheet, c1, r1, c2, r2);
    unbounded parts are None; endpoints are normalised so c1<=c2 and r1<=r2."""
    if not isinstance(text, str) or not text.strip():
        raise A1Error("range must be a non-empty string")
    text = text.strip()
    if len(text) > MAX_LEN or _CTRL.search(text):
        raise A1Error("range too long or contains control characters")
    sheet, rest = _split_sheet(text)
    if rest is None:
        # no sheet qualifier: either an A1 reference or a bare sheet name
        if ":" not in text:
            try:
                kind = _endpoint(text)[0]
            except A1Error:
                kind = None
            if kind != "cell":
                if _SIMPLE.match(text):
                    return Range(_title(text), None, None, None, None)
                raise A1Error("invalid A1 reference")
        sheet, rest = None, text
    elif sheet == "":
        raise A1Error("empty sheet name")
    if sheet is not None:
        sheet = _title(sheet)
    if rest == "":
        if sheet is None:
            raise A1Error("empty range")
        return Range(sheet, None, None, None, None)
    parts = rest.split(":")
    if len(parts) > 2:
        raise A1Error("too many ':' in range")
    a = _endpoint(parts[0])
    b = _endpoint(parts[1]) if len(parts) == 2 else a
    if len(parts) == 1 and a[0] != "cell":
        raise A1Error("a single column or row needs a ':' range")
    if a[0] != b[0]:
        raise A1Error("range endpoints must both be cells, columns or rows")
    c1, c2 = sorted((a[1], b[1])) if a[1] is not None else (None, None)
    r1, r2 = sorted((a[2], b[2])) if a[2] is not None else (None, None)
    return Range(sheet, c1, r1, c2, r2)


def _title(name):
    if not name or len(name) > MAX_TITLE or _CTRL.search(name):
        raise A1Error("invalid sheet name")
    return name


def quote_sheet(name):
    if _SIMPLE.match(name) and not _CELL.match(name):
        return name
    return "'" + name.replace("'", "''") + "'"


def format_a1(rng):
    """Canonical A1 text (sheet quoted only when needed)."""
    sheet, c1, r1, c2, r2 = rng
    if c1 is not None and r1 is not None:
        a, b = index_to_col(c1) + str(r1), index_to_col(c2) + str(r2)
        body = a if a == b else a + ":" + b
    elif c1 is not None:
        body = index_to_col(c1) + ":" + index_to_col(c2)
    elif r1 is not None:
        body = "%d:%d" % (r1, r2)
    else:
        body = ""
    if sheet is None:
        return body
    return quote_sheet(sheet) + ("!" + body if body else "")


def is_bounded(rng):
    return None not in (rng.c1, rng.r1, rng.c2, rng.r2)


def dims(rng):
    """(rows, cols) of a bounded range."""
    if not is_bounded(rng):
        raise A1Error("range must be bounded (explicit start and end cell, e.g. Data!A1:C10)")
    return rng.r2 - rng.r1 + 1, rng.c2 - rng.c1 + 1


def cell_count(rng):
    r, c = dims(rng)
    return r * c


def validate_sheet_title(title):
    """Title for a new tab: 1..100 chars, no control chars, none of [ ] * ? : / \\, no edge apostrophes."""
    if not isinstance(title, str) or not title.strip() or title != title.strip():
        raise A1Error("sheet title must be non-empty text without leading/trailing spaces")
    if len(title) > MAX_TITLE or _CTRL.search(title) or any(ch in _BAD_TITLE for ch in title):
        raise A1Error("sheet title has too many characters or a forbidden one ([ ] * ? : / \\)")
    if title.startswith("'") or title.endswith("'"):
        raise A1Error("sheet title must not start or end with an apostrophe")
    return title
