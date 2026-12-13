"""Configuration. Everything is off or empty by default."""
from dataclasses import dataclass

from .errors import ConfigError

SOURCES = ("export", "cache", "api")


@dataclass(frozen=True)
class GranolaConfig:
    enabled: bool = False            # nothing works until the user turns the package on
    writes_enabled: bool = False     # separate switch for applying a hand-off draft
    source: str = "export"           # export | cache | api (api is a stub that always raises FeatureDisabled)
    import_dirs: tuple = ()          # directories holding the user's own Granola exports (md / json)
    cache_path: str = ""             # explicit path of the Granola desktop cache file (format UNVERIFIED)
    handoff_targets: tuple = ()      # allow-list of T.A.R.A. module names that may receive action items
    retention_days: int = 30
    max_retention_days: int = 365
    max_file_bytes: int = 5000000
    max_cache_bytes: int = 100000000
    max_source_meetings: int = 500
    max_store_meetings: int = 200
    max_turns: int = 5000
    max_text_chars: int = 200000
    max_action_items: int = 50
    draft_ttl: int = 3600

    def validate(self):
        if self.source not in SOURCES:
            raise ConfigError("source must be one of %s" % ", ".join(SOURCES))
        for name in ("import_dirs", "handoff_targets"):
            v = getattr(self, name)
            if not isinstance(v, (tuple, list)) or not all(isinstance(x, str) and x for x in v):
                raise ConfigError("%s must be a tuple of non-empty strings" % name)
        if not isinstance(self.cache_path, str):
            raise ConfigError("cache_path must be a string")
        for name in ("enabled", "writes_enabled"):
            if getattr(self, name) is not True and getattr(self, name) is not False:
                raise ConfigError("%s must be a bool" % name)
        if not (isinstance(self.retention_days, int) and not isinstance(self.retention_days, bool)
                and 1 <= self.retention_days <= self.max_retention_days <= 365):
            raise ConfigError("retention_days must be 1..max_retention_days (max 365); 'forever' is not allowed")
        for name in ("max_file_bytes", "max_cache_bytes", "max_source_meetings", "max_store_meetings", "max_turns", "max_text_chars",
                     "max_action_items", "draft_ttl"):
            v = getattr(self, name)
            if not (isinstance(v, int) and not isinstance(v, bool) and v > 0):
                raise ConfigError("%s must be a positive integer" % name)
        return self
