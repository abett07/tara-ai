"""Configuration. Everything is OFF by default."""
import os

MB = 1024 * 1024
HARD_MAX_DOWNLOAD = 50 * MB
HARD_MAX_UPLOAD = 50 * MB   # single-request upload only (chunked upload is not implemented); Box's simple-upload limit
                             # is believed to be 50 MB (verify in Box docs before relying on it)


class BoxConfig:
    """enabled=False: no tool works. writes_enabled=False: write tools are not even registered and apply refuses.
    allowed_folder_ids: Box folder ids the connector may touch (descendants included); "0" = whole account;
    empty = nothing. upload_dir / download_dir: the only local directories read for upload / written by download."""

    def __init__(self, enabled=False, writes_enabled=False, allowed_folder_ids=(), max_download_bytes=5 * MB,
                 max_upload_bytes=20 * MB, upload_dir=None, download_dir=None, allow_company_links=False,
                 draft_ttl=3600, approval_ttl=600):
        for v in (enabled, writes_enabled, allow_company_links):
            if v is not True and v is not False:
                raise ValueError("switches must be literal True/False")
        ids = tuple(allowed_folder_ids or ())
        if not all(isinstance(i, str) and i.isdigit() and len(i) <= 20 for i in ids):
            raise ValueError("allowed_folder_ids must be numeric strings")
        self.enabled, self.writes_enabled, self.allow_company_links = enabled, writes_enabled, allow_company_links
        self.allowed_folder_ids = ids
        self.max_download_bytes = max(1, min(int(max_download_bytes), HARD_MAX_DOWNLOAD))
        self.max_upload_bytes = max(1, min(int(max_upload_bytes), HARD_MAX_UPLOAD))
        self.upload_dir = os.path.realpath(upload_dir) if upload_dir else None
        self.download_dir = os.path.realpath(download_dir) if download_dir else None
        self.draft_ttl, self.approval_ttl = int(draft_ttl), min(int(approval_ttl), 600)

    def summary(self):
        return {"enabled": self.enabled, "writes_enabled": self.writes_enabled,
                "allowed_folder_ids": list(self.allowed_folder_ids),
                "max_download_bytes": self.max_download_bytes, "max_upload_bytes": self.max_upload_bytes,
                "uploads_possible": bool(self.upload_dir), "download_to_file_possible": bool(self.download_dir),
                "company_links_allowed": self.allow_company_links}
