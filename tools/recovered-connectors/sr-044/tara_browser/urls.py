"""URL policy: http(s) only, no userinfo, no private/loopback hosts by default, domain allow-list."""
import ipaddress
from urllib.parse import urlsplit

from .errors import DomainNotAllowed, InvalidUrl, PrivateHostBlocked


def _is_private_host(host):
    h = host.strip("[]").lower()
    if h in ("localhost", "localhost.localdomain") or h.endswith((".localhost", ".local", ".internal", ".lan", ".home")):
        return True
    try:
        ip = ipaddress.ip_address(h)
    except ValueError:
        if h.isdigit() or h.startswith("0x"):          # decimal/hex IPv4 forms
            return True
        return False
    return (ip.is_private or ip.is_loopback or ip.is_link_local or ip.is_reserved or ip.is_multicast
            or ip.is_unspecified)


def check_url(url, config):
    """Validate shape only (not the allow-list). Returns (normalized_url, host)."""
    if not isinstance(url, str) or not url.strip():
        raise InvalidUrl("url must be a non-empty string")
    url = url.strip()
    if len(url) > config.max_url_chars or any(ord(c) < 32 or ord(c) == 127 for c in url):
        raise InvalidUrl("url too long or contains control characters")
    try:
        u = urlsplit(url)
        host = (u.hostname or "").lower().rstrip(".")
        u.port
    except ValueError:
        raise InvalidUrl("url could not be parsed") from None
    if u.scheme not in ("http", "https"):
        raise InvalidUrl("only http and https URLs are allowed")
    if u.username is not None or u.password is not None:
        raise InvalidUrl("URLs with embedded credentials are refused")
    if not host:
        raise InvalidUrl("url has no host")
    if _is_private_host(host) and not config.allow_private_hosts:
        raise PrivateHostBlocked("local and private hosts are blocked")
    return url, host


def host_allowed(host, domains):
    host = (host or "").lower().rstrip(".")
    return bool(host) and any(host == d or host.endswith("." + d) for d in domains)


def require_allowed(url, config, extra_hosts=()):
    """check_url + allow-list. extra_hosts: hosts approved by the user earlier in this session."""
    url, host = check_url(url, config)
    if not host_allowed(host, config.allowed_domains) and host not in extra_hosts:
        raise DomainNotAllowed("host is not on the allow-list; use draft_navigate to ask for approval")
    return url, host


def url_host(url):
    try:
        return (urlsplit(url).hostname or "").lower().rstrip(".")
    except ValueError:
        return ""


def tab_url_ok(url, config, extra_hosts=()):
    """A tab may be read or acted on only if blank or on an allowed/approved host (and http/https)."""
    if url in ("about:blank", ""):
        return True
    try:
        u = urlsplit(url)
    except ValueError:
        return False
    if u.scheme not in ("http", "https"):
        return False
    h = (u.hostname or "").lower().rstrip(".")
    return host_allowed(h, config.allowed_domains) or h in extra_hosts
