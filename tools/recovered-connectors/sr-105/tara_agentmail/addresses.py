"""Strict e-mail address helpers. Only plain addr-spec values are accepted (no display names, no angle brackets,
no quoted local parts), so a recipient list can never smuggle a header or a second recipient."""
import re
from email.utils import getaddresses

from .errors import BadRequest

_ADDR = re.compile(r"^[A-Za-z0-9!#$%&'*+/=?^_{|}~-]+(?:\.[A-Za-z0-9!#$%&'*+/=?^_{|}~-]+)*"
                   r"@(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)+[A-Za-z]{2,24}$")
_HOST = re.compile(r"^(?=.{1,253}$)(?:[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?\.)*[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?$")


def valid_address(value):
    """-> lower-case address or raises BadRequest. Rejects control characters, spaces, display names, brackets."""
    if not isinstance(value, str):
        raise BadRequest("address must be a string")
    v = value.strip()
    if not v or len(v) > 254 or not _ADDR.match(v) or len(v.split("@")[0]) > 64:
        raise BadRequest("not a valid plain e-mail address")
    return v.lower()


def valid_host(value):
    if not isinstance(value, str) or not _HOST.match(value.strip()):
        raise BadRequest("not a valid host name")
    return value.strip().lower()


def address_list(values, max_items=20, field="recipients"):
    """Validate a list of plain addresses, drop duplicates (case-insensitive), keep order."""
    if isinstance(values, str) or not isinstance(values, (list, tuple)):
        raise BadRequest("%s must be a list of addresses" % field)
    out = []
    for v in values:
        a = valid_address(v)
        if a not in out:
            out.append(a)
    if len(out) > max_items:
        raise BadRequest("too many %s (max %d)" % (field, max_items))
    return out


def parse_header_addresses(raw_values, max_items=20):
    """Best-effort parse of an inbound address header into (valid lower-case addresses, display names).
    Anything that does not validate is silently dropped (inbound data is untrusted)."""
    addrs, names = [], []
    try:
        pairs = getaddresses([str(v) for v in raw_values][:5])
    except Exception:
        return [], []
    for name, addr in pairs[:max_items * 2]:
        try:
            a = valid_address(addr)
        except BadRequest:
            continue
        if a not in addrs:
            addrs.append(a)
            names.append(name)
        if len(addrs) >= max_items:
            break
    return addrs, names


def domain_of(address):
    return address.rsplit("@", 1)[-1]
