"""Configuration. Everything is off or empty by default (secure by default)."""
from dataclasses import dataclass


@dataclass(frozen=True)
class MeetingsConfig:
    enabled: bool = False               # master switch: nothing works until True
    db_path: str = ":memory:"           # SQLite file (created 0600); ":memory:" keeps nothing on disk
    import_dirs: tuple = ()             # only files inside these dirs can be read
    export_dirs: tuple = ()             # only dirs where Markdown exports may be written
    max_transcript_bytes: int = 2000000
    max_turns: int = 20000
    max_turn_chars: int = 4000
    chunk_chars: int = 1500
    chunk_overlap_turns: int = 1
    max_summary_chars: int = 1500
    max_items: int = 25                 # action items / decisions kept per meeting
    retention_days: int = 30            # auto-delete after this many days (default for new meetings)
    max_retention_days: int = 365       # nothing is kept forever
    max_meetings: int = 500
    max_results: int = 20
    llm_enabled: bool = False           # an injected LLM summariser is ignored unless True
    writes_enabled: bool = False        # sharing notes (always draft + approval) is blocked unless True
    share_channels: tuple = ()          # allow-list, e.g. ("email", "slack")
    share_recipients: tuple = ()        # allow-list: exact ids/addresses or "@domain.com"
    max_recipients: int = 10
    max_share_chars: int = 8000
    redact_pii_in_exports: bool = True
    approval_ttl_s: int = 600
    draft_ttl_s: int = 3600

    def __post_init__(self):
        def need(ok, msg):
            if not ok:
                raise ValueError(msg)
        need(isinstance(self.db_path, str) and self.db_path, "db_path must be a non-empty string")
        for name in ("import_dirs", "export_dirs", "share_channels", "share_recipients"):
            v = getattr(self, name)
            need(isinstance(v, tuple) and all(isinstance(x, str) and x for x in v), name + " must be a tuple of strings")
        need(0 < self.max_transcript_bytes <= 20000000, "max_transcript_bytes out of range")
        need(0 < self.max_turns <= 200000, "max_turns out of range")
        need(0 < self.max_turn_chars <= 20000, "max_turn_chars out of range")
        need(200 <= self.chunk_chars <= 8000, "chunk_chars must be 200..8000")
        need(0 <= self.chunk_overlap_turns <= 3, "chunk_overlap_turns must be 0..3")
        need(100 <= self.max_summary_chars <= 10000, "max_summary_chars out of range")
        need(1 <= self.max_items <= 100, "max_items out of range")
        need(1 <= self.max_retention_days <= 3650, "max_retention_days out of range")
        need(1 <= self.retention_days <= self.max_retention_days, "retention_days must be 1..max_retention_days")
        need(1 <= self.max_meetings <= 100000, "max_meetings out of range")
        need(1 <= self.max_results <= 100, "max_results out of range")
        need(1 <= self.max_recipients <= 50, "max_recipients out of range")
        need(500 <= self.max_share_chars <= 50000, "max_share_chars out of range")
        need(0 < self.approval_ttl_s <= 600, "approval_ttl_s must be <= 600")
        need(0 < self.draft_ttl_s <= 86400, "draft_ttl_s out of range")
