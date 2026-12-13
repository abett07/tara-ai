"""Diff preview between current and proposed cell values (pure functions)."""
from .a1 import index_to_col
from .sanitize import clean_text


def norm(v):
    """Comparable text for a cell value."""
    if v is None:
        return ""
    if isinstance(v, bool):
        return "TRUE" if v else "FALSE"
    if isinstance(v, float) and v.is_integer():
        return str(int(v))
    return str(v)


def pad(rows, h, w):
    """Rectangular h x w list of normalised strings."""
    out = []
    for i in range(h):
        r = rows[i] if i < len(rows) else []
        out.append([norm(r[j]) if j < len(r) else "" for j in range(w)])
    return out


def diff_cells(before, after, c1, r1, limit=100):
    """before/after: rectangular lists of the same shape. (c1, r1) = 1-based top-left. Shows changed cells only."""
    changes, changed, same, formulas = [], 0, 0, 0
    for i, (rb, ra) in enumerate(zip(before, after)):
        for j, (b, a) in enumerate(zip(rb, ra)):
            if norm(b) == norm(a):
                same += 1
                continue
            changed += 1
            if norm(b).startswith("="):
                formulas += 1
            if len(changes) < limit:
                changes.append({"cell": index_to_col(c1 + j) + str(r1 + i),
                                "before": clean_text(norm(b), 120) or "", "after": clean_text(norm(a), 120) or ""})
    return {"changed": changed, "unchanged": same, "overwrites_formulas": formulas, "shown": len(changes),
            "truncated": changed > len(changes), "changes": changes}


def preview_rows(rows, limit=20):
    """First rows of a proposed append, cleaned for display."""
    return [[clean_text(norm(v), 80) or "" for v in r] for r in rows[:limit]]
