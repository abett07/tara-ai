"""Configuration. Everything is off by default; writes need a second, separate switch plus a write allow-list."""
import os

DEFAULT_NOTION_VERSION = "2022-06-28"   # ASSUMPTION: pin; verify against current Notion docs


class NotionConfig:
    """enabled / writes_enabled must be exactly True.

    token_provider: callable() -> Notion integration token (never read from files/logs by this package).
    read_allowed_ids: optional set of page/database ids; if non-empty, id-based reads are limited to it.
    write_allowed_ids: page/database ids that writes may target as parent/target (empty = no writes).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    """

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, approver=None,
                 read_allowed_ids=(), write_allowed_ids=(), notion_version=DEFAULT_NOTION_VERSION,
                 timeout=30, max_retries=3, base_delay=0.5, max_response_bytes=4 * 1024 * 1024,
                 max_blocks=500, max_depth=3, max_chars=20000, draft_ttl_seconds=3600,
                 enable_users=False):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.enable_users = enable_users is True
        self.token_provider = token_provider
        self.approver = approver
        self.read_allowed_ids = frozenset(read_allowed_ids or ())
        self.write_allowed_ids = frozenset(write_allowed_ids or ())
        self.notion_version = notion_version
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_blocks, self.max_depth, self.max_chars = max_blocks, max_depth, max_chars
        self.draft_ttl_seconds = draft_ttl_seconds

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_NOTION_ENABLED=1, TARA_NOTION_WRITES=1. The token is NOT read here: pass token_provider
        (see env_token_provider) so it cannot end up in a config dump."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_NOTION_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_NOTION_WRITES") == "1")
        return cls(**kw)

    def __repr__(self):
        return "NotionConfig(enabled=%r, writes_enabled=%r, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled)


def env_token_provider(environ=None, name="TARA_NOTION_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider
