"""Configuration. Everything is off by default; writes need a second, separate switch plus allow-lists.

Numeric limits marked (estimate) are the author's guesses, not verified Canva limits.
"""
import os

EXPORT_FORMATS = ("pdf", "png", "jpg")           # the only formats this package will ever request
UPLOAD_EXTENSIONS = (".png", ".jpg", ".jpeg", ".gif", ".webp", ".svg")   # (assumption) images only


def _clamp(v, lo, hi):
    return max(lo, min(int(v), hi))


class CanvaConfig:
    """enabled / writes_enabled must be exactly True.

    token_provider: callable() -> Canva OAuth access token (see oauth.py). Never stored in the config.
    approver: callable(draft_id, approval, preview) -> literal True (see drafts.ApprovalGate).
    export_dir: local directory exports are saved to; None = exports disabled.
    upload_dir: local directory asset uploads may be read from; None = uploads disabled.
    write_allowed_folder_ids: folder ids ("root" only if listed) that create_folder / move_item may target.
    allowed_brand_template_ids: brand templates autofill may use (empty = autofill disabled).
    """

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, approver=None,
                 export_dir=None, upload_dir=None, write_allowed_folder_ids=(), allowed_brand_template_ids=(),
                 allowed_export_formats=("pdf", "png"), download_host_suffixes=(".canva.com",),
                 timeout=30, max_retries=3, base_delay=0.5, max_response_bytes=2 * 1024 * 1024,
                 max_export_file_bytes=50 * 1024 * 1024, max_export_total_bytes=200 * 1024 * 1024,
                 max_export_files=50, max_exports_per_session=20, max_upload_bytes=25 * 1024 * 1024,
                 poll_timeout=60.0, poll_interval=1.0, poll_max_interval=5.0, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.token_provider = token_provider
        self.approver = approver
        self.export_dir = None if export_dir is None else str(export_dir)
        self.upload_dir = None if upload_dir is None else str(upload_dir)
        self.write_allowed_folder_ids = frozenset(write_allowed_folder_ids or ())
        self.allowed_brand_template_ids = frozenset(allowed_brand_template_ids or ())
        fmts = tuple(f for f in (allowed_export_formats or ()) if f in EXPORT_FORMATS)
        self.allowed_export_formats = frozenset(fmts)
        self.download_host_suffixes = tuple(s.lower() for s in (download_host_suffixes or ()) if s.startswith("."))
        self.timeout, self.max_retries, self.base_delay = timeout, _clamp(max_retries, 0, 6), base_delay
        self.max_response_bytes = _clamp(max_response_bytes, 1024, 16 * 1024 * 1024)
        self.max_export_file_bytes = _clamp(max_export_file_bytes, 1024, 500 * 1024 * 1024)
        self.max_export_total_bytes = _clamp(max_export_total_bytes, 1024, 2 * 1024 * 1024 * 1024)
        self.max_export_files = _clamp(max_export_files, 1, 200)
        self.max_exports_per_session = _clamp(max_exports_per_session, 0, 1000)
        self.max_upload_bytes = _clamp(max_upload_bytes, 1, 100 * 1024 * 1024)
        self.poll_timeout = max(1.0, min(float(poll_timeout), 600.0))
        self.poll_interval = max(0.0, min(float(poll_interval), 30.0))
        self.poll_max_interval = max(self.poll_interval, min(float(poll_max_interval), 60.0))
        self.draft_ttl_seconds = draft_ttl_seconds

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_CANVA_ENABLED=1, TARA_CANVA_WRITES=1. Tokens are NOT read here: pass token_provider."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_CANVA_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_CANVA_WRITES") == "1")
        return cls(**kw)

    def __repr__(self):
        return "CanvaConfig(enabled=%r, writes_enabled=%r, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled)
