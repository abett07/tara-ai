"""Local channel allow-list and conversation-type policy (enforced BEFORE any network call)."""
import re

from .errors import ChannelNotAllowed

ID_RE = re.compile(r"^[CGD][A-Z0-9]{8,14}$")
NAME_RE = re.compile(r"^[a-z0-9][a-z0-9._\-]{0,79}$")
VALID_TYPES = ("public_channel", "private_channel", "mpim", "im")


class ChannelPolicy:
    """allow: channel IDs ('C0123ABCDEF') and/or '#names'. Nothing is readable unless allowed (or allow_all=True).
    types: conversation types this connector may touch; default public channels only (private/mpim/im opt-in)."""

    def __init__(self, allow=None, allow_all=False, types=("public_channel",)):
        self.ids, self.names = set(), set()
        for a in allow or ():
            a = str(a).strip()
            if ID_RE.match(a):
                self.ids.add(a)
            elif a.startswith("#") and NAME_RE.match(a[1:].lower()):
                self.names.add(a[1:].lower())
            else:
                raise ValueError("bad allow-list entry (use a channel ID or '#name')")
        self.types = tuple(types)
        if not self.types or any(t not in VALID_TYPES for t in self.types):
            raise ValueError("types must be a non-empty subset of %s" % (VALID_TYPES,))
        self.allow_all = bool(allow_all)

    def type_ok(self, cid):
        c = cid[:1]
        if c == "D":
            return "im" in self.types
        if c == "G":
            return "private_channel" in self.types or "mpim" in self.types
        return "public_channel" in self.types or "private_channel" in self.types

    def check(self, cid, name_ids=None):
        """Raise ChannelNotAllowed unless cid may be read. name_ids: callable -> set of IDs for allowed names."""
        if not self.type_ok(cid):
            raise ChannelNotAllowed("this conversation type is not enabled")
        if self.allow_all or cid in self.ids:
            return cid
        if self.names and name_ids is not None and cid in name_ids():
            return cid
        raise ChannelNotAllowed("channel is not on the allow-list")

    def listed_ok(self, ch):
        """Is a conversations.list entry visible under this policy?"""
        if self.allow_all or ch.get("id") in self.ids:
            return True
        n = ch.get("name")
        return isinstance(n, str) and n.lower() in self.names
