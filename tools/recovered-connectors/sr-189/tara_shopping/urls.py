"""URL validation and canonicalization (https only, allow-listed hosts, tracking parameters removed)."""
import hashlib
import ipaddress
import re
from urllib.parse import parse_qsl, quote, urlencode, urlsplit, urlunsplit

from .errors import DomainNotAllowed, InvalidUrl

TRACKING = re.compile(r"^(utm_.*|gclid|dclid|fbclid|msclkid|yclid|mc_eid|mc_cid|igshid|_ga|_gl|ref|ref_|referrer|"
                      r"cmpid|campaign|affid|aff|affiliate|tag|spm|scid|srsltid|trk|trkid)$", re.I)
MAX_URL = 2000


def validate_url(url, config):
    """Return a canonical https URL string or raise InvalidUrl / DomainNotAllowed. No network access."""
    if not isinstance(url, str) or not url.strip() or len(url) > MAX_URL:
        raise InvalidUrl("url missing or too long")
    url = url.strip()
    if re.search(r"[\x00-\x20\x7f\\]", url):
        raise InvalidUrl("url contains forbidden characters")
    try:
        u = urlsplit(url)
        port = u.port
    except ValueError:
        raise InvalidUrl("url is malformed") from None
    if u.scheme != "https":
        raise InvalidUrl("only https URLs are allowed")
    if u.username is not None or u.password is not None or "@" in u.netloc:
        raise InvalidUrl("credentials in URLs are not allowed")
    if port not in (None, 443):
        raise InvalidUrl("non-standard ports are not allowed")
    host = (u.hostname or "").lower().rstrip(".")
    if not host:
        raise InvalidUrl("url has no host")
    try:
        ipaddress.ip_address(host)
        raise InvalidUrl("IP-address hosts are not allowed")
    except ValueError:
        pass
    if not host.isascii():
        raise InvalidUrl("use the punycode (xn--) form of the host")
    if not config.host_allowed(host):
        raise DomainNotAllowed("host is not in the allow-list")
    return canonical_url(urlunsplit(("https", host, u.path or "/", u.query, "")))


def canonical_url(url):
    """Drop fragment and tracking parameters, sort remaining parameters, lower-case the host."""
    u = urlsplit(url)
    q = sorted((k, v) for k, v in parse_qsl(u.query, keep_blank_values=True) if not TRACKING.match(k))
    path = quote(u.path or "/", safe="/%:@!$&'()*+,;=-._~")
    return urlunsplit((u.scheme, (u.hostname or "").lower(), path, urlencode(q), ""))


def product_key(url):
    """Stable local id for a page: hash of its canonical URL (no network, no tracking id)."""
    return "p_" + hashlib.sha256(canonical_url(url).encode("utf-8")).hexdigest()[:20]


def host_of(url):
    return (urlsplit(url).hostname or "").lower()
