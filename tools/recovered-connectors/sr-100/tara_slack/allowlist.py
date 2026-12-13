"""Endpoint allow-list (GET-only, read-only Web API methods) and OAuth scope helpers.

Every method here is a read. Methods and parameters are from api.slack.com/methods. There is deliberately
no message-posting/editing/deleting method, no join/open/mark/invite method, no files/reactions/pins
methods and no search method (search needs a user token with search:read and was not in the SR-100 design).
"""
import re
from urllib.parse import parse_qsl, urlsplit

from .errors import DisallowedRequest

API_HOST = "slack.com"
API_BASE = "https://" + API_HOST

METHODS = {
    "auth.test": frozenset(),
    "conversations.list": frozenset(("types", "limit", "cursor", "exclude_archived")),
    "conversations.info": frozenset(("channel", "include_num_members")),
    "conversations.history": frozenset(("channel", "cursor", "limit", "oldest", "latest", "inclusive")),
    "conversations.replies": frozenset(("channel", "ts", "cursor", "limit", "oldest", "latest", "inclusive")),
    "users.info": frozenset(("user",)),
    "chat.getPermalink": frozenset(("channel", "message_ts")),
}
READ_ONLY_METHODS = frozenset(METHODS)

# Scopes per conversation type (Slack docs): list/info need :read, history/replies need :history.
TYPE_SCOPES = {
    "public_channel": ("channels:read", "channels:history"),
    "private_channel": ("groups:read", "groups:history"),
    "mpim": ("mpim:read", "mpim:history"),
    "im": ("im:read", "im:history"),
}
USERS_READ = "users:read"
DEFAULT_SCOPES = ("channels:history", "channels:read", "users:read")   # SR-100 design minimum
WRITE_SCOPE_RE = re.compile(r"(:write|:manage|:join|:edit|:delete|^admin|^incoming-webhook$|^commands$)")


def required_scopes(types=("public_channel",), users=True):
    """Read scopes needed for the enabled conversation types (+ users:read to resolve names)."""
    out = set()
    for t in types:
        out.update(TYPE_SCOPES[t])
    if users:
        out.add(USERS_READ)
    return tuple(sorted(out))


def analyze_scopes(granted, wanted=()):
    """Compare a token's granted scopes with the read scopes we want; flag write-capable scopes."""
    g = sorted(set(granted or ()))
    writes = [s for s in g if WRITE_SCOPE_RE.search(s)]
    return {"granted": g, "write_scopes": writes, "least_privilege": not writes,
            "missing_read_scopes": sorted(set(wanted) - set(g))}


def check_request(method, url):
    """Raise DisallowedRequest unless this is a GET to an allow-listed https://slack.com/api/<method>."""
    if str(method).upper() != "GET":
        raise DisallowedRequest("only GET is allowed")
    u = urlsplit(url)
    if u.scheme != "https" or u.netloc != API_HOST or u.fragment or u.username or u.password:
        raise DisallowedRequest("host not allowed")
    if not u.path.startswith("/api/") or u.path[5:] not in METHODS:
        raise DisallowedRequest("endpoint not allowed")
    allowed = METHODS[u.path[5:]]
    for k, _v in parse_qsl(u.query, keep_blank_values=True):
        if k not in allowed:        # also blocks token=... in the query string
            raise DisallowedRequest("parameter not allowed")
