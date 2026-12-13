"""Configuration. Everything is OFF / EMPTY by default."""
import re

from .errors import FeatureDisabled

ID_RE = re.compile(r"^[A-Za-z0-9_\-]{10,120}$")
GUARD_MODES = ("escape", "reject")


def check_id(value, what="spreadsheet_id"):
    if not isinstance(value, str) or not ID_RE.match(value):
        raise ValueError("invalid %s" % what)
    return value


class SheetsConfig:
    """enabled: must be literal True (else every tool raises FeatureDisabled).
    writes_enabled: must be literal True for apply_draft (drafting works without it, applying does not).
    readable_spreadsheets / writable_spreadsheets: allow-lists of spreadsheet ids; empty = nothing reachable.
    writable must be a subset of readable (drafts read the current range for the diff).
    approver: callable(draft_id, approval, preview) -> literal True to approve (see drafts.ApprovalGate)."""

    def __init__(self, enabled=False, writes_enabled=False, approver=None, readable_spreadsheets=(),
                 writable_spreadsheets=(), max_read_cells=20000, max_write_cells=5000,
                 formula_guard="escape", max_export_bytes=1048576):
        self.enabled, self.writes_enabled, self.approver = enabled, writes_enabled, approver
        self.readable_spreadsheets = frozenset(check_id(s) for s in (readable_spreadsheets or ()))
        self.writable_spreadsheets = frozenset(check_id(s) for s in (writable_spreadsheets or ()))
        if not self.writable_spreadsheets <= self.readable_spreadsheets:
            raise ValueError("writable_spreadsheets must also be in readable_spreadsheets")
        if formula_guard not in GUARD_MODES:
            raise ValueError("formula_guard must be one of %s" % (GUARD_MODES,))
        for name, v in (("max_read_cells", max_read_cells), ("max_write_cells", max_write_cells),
                        ("max_export_bytes", max_export_bytes)):
            if not isinstance(v, int) or isinstance(v, bool) or v < 1:
                raise ValueError("%s must be a positive integer" % name)
        self.max_read_cells, self.max_write_cells = min(max_read_cells, 100000), min(max_write_cells, 20000)
        self.max_export_bytes = min(max_export_bytes, 10 * 1024 * 1024)
        self.formula_guard = formula_guard

    def require_enabled(self):
        if self.enabled is not True:
            raise FeatureDisabled("Google Sheets access is disabled (opt-in: enabled=True)")
