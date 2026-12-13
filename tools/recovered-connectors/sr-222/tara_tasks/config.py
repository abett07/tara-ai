"""Configuration. Everything is off by default; writes need a second, separate switch plus write allow-lists."""
import os

PROVIDERS = ("asana", "linear")


class TasksConfig:
    """enabled / writes_enabled must be exactly True.

    providers: which providers may be used (subset of PROVIDERS); each also needs a token provider.
    token_providers: {"asana": callable() -> PAT or OAuth access token,
                      "linear": callable() -> personal API key or OAuth access token}.
                      Callers own token refresh (OAuth): this package never stores or refreshes tokens.
    linear_auth: "api_key" (sent as the raw Authorization value) or "oauth" (Bearer).
    asana_workspace: default workspace gid for "my tasks" and search (else the single workspace of the user).
    read_allow_*: optional; if non-empty, project/team scoped reads are limited to these ids.
    write_allow_asana_projects / write_allow_linear_teams: writes may only touch tasks in these (empty = none).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    utc_offset_minutes: used by the "due today" digest; None = machine local time.
    """

    def __init__(self, enabled=False, writes_enabled=False, providers=PROVIDERS, token_providers=None,
                 approver=None, linear_auth="api_key", asana_workspace=None,
                 read_allow_asana_projects=(), read_allow_linear_teams=(),
                 write_allow_asana_projects=(), write_allow_linear_teams=(),
                 timeout=30, max_retries=3, base_delay=0.5, max_response_bytes=4 * 1024 * 1024,
                 max_items=200, max_pages=20, max_text_chars=4000, max_comment_chars=10000,
                 draft_ttl_seconds=3600, utc_offset_minutes=None):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.providers = frozenset(p for p in (providers or ()) if p in PROVIDERS)
        self.token_providers = dict(token_providers or {})
        self.approver = approver
        if linear_auth not in ("api_key", "oauth"):
            raise ValueError("linear_auth must be 'api_key' or 'oauth'")
        self.linear_auth = linear_auth
        self.asana_workspace = str(asana_workspace) if asana_workspace else None
        self.read_allow_asana_projects = frozenset(str(x) for x in read_allow_asana_projects or ())
        self.read_allow_linear_teams = frozenset(str(x).lower() for x in read_allow_linear_teams or ())
        self.write_allow_asana_projects = frozenset(str(x) for x in write_allow_asana_projects or ())
        self.write_allow_linear_teams = frozenset(str(x).lower() for x in write_allow_linear_teams or ())
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_items = max(1, min(int(max_items), 1000))
        self.max_pages = max(1, min(int(max_pages), 100))
        self.max_text_chars, self.max_comment_chars = max_text_chars, max_comment_chars
        self.draft_ttl_seconds = draft_ttl_seconds
        self.utc_offset_minutes = utc_offset_minutes

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_TASKS_ENABLED=1, TARA_TASKS_WRITES=1. Tokens are NOT read here: pass token_providers
        (see env_token_provider) so they cannot end up in a config dump."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_TASKS_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_TASKS_WRITES") == "1")
        return cls(**kw)

    def __repr__(self):
        return "TasksConfig(enabled=%r, writes_enabled=%r, providers=%r, tokens=[HIDDEN])" % (
            self.enabled, self.writes_enabled, sorted(self.providers))


def env_token_provider(name, environ=None):
    """Returns callable() reading the token from an environment variable at call time."""
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider
