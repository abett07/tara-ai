"""Polite, bounded fetcher. GET only; no cookies, no credentials, no redirects off the allow-list.

transport(method, url, headers, timeout, max_bytes) -> (status, headers, body_bytes); it should read at most
max_bytes + 1 bytes. Tests inject a fake transport: no network. Politeness: robots.txt (urllib.robotparser) is
checked for every URL, per-host spacing (min_interval, or the robots Crawl-delay if larger), Retry-After honored,
response size capped, identity encoding only, an honest User-Agent.
"""
import logging
import re
import time
import urllib.error
import urllib.request
from email.utils import parsedate_to_datetime
from urllib.parse import urljoin
from urllib.robotparser import RobotFileParser

from .errors import (DomainNotAllowed, FetchError, InvalidUrl, RateLimited, ResponseTooLarge, RobotsDisallowed,
                     TooManyRedirects, TransportError, UnsupportedContent)
from .redact import log_url
from .urls import host_of, validate_url

log = logging.getLogger("tara_shopping")

PAGE_TYPES = ("text/html", "application/xhtml+xml", "application/json", "application/ld+json", "text/plain")
ACCEPT = "text/html,application/xhtml+xml,application/ld+json;q=0.9,application/json;q=0.8"


def urllib_transport(method, url, headers, timeout, max_bytes):
    """Default stdlib transport. Redirects are NOT followed here, and no cookie handler is installed."""
    class _NoRedirect(urllib.request.HTTPRedirectHandler):
        def redirect_request(self, *a, **k):
            return None
    opener = urllib.request.build_opener(_NoRedirect)
    req = urllib.request.Request(url, headers=headers, method=method)
    try:
        resp = opener.open(req, timeout=timeout)
    except urllib.error.HTTPError as e:
        try:
            return e.code, dict(e.headers.items()), e.read(65536)
        finally:
            e.close()
    except (urllib.error.URLError, OSError) as e:
        raise TransportError("network error: " + type(e).__name__) from None
    try:
        return resp.status, dict(resp.headers.items()), resp.read(max_bytes + 1)
    except OSError as e:
        raise TransportError("network error: " + type(e).__name__) from None
    finally:
        resp.close()


class Page:
    def __init__(self, url, status, content_type, text, fetched_at, from_cache=False):
        self.url, self.status, self.content_type = url, status, content_type
        self.text, self.fetched_at, self.from_cache = text, fetched_at, from_cache


def _lower(h):
    return {str(k).lower(): str(v) for k, v in (h or {}).items()}


def parse_retry_after(value, now=None):
    """Seconds (float) from a Retry-After header value (delta-seconds or HTTP date); None if unusable."""
    if value is None:
        return None
    v = str(value).strip()
    if re.fullmatch(r"\d{1,7}", v):
        return float(v)
    try:
        dt = parsedate_to_datetime(v)
        return max(0.0, dt.timestamp() - (time.time() if now is None else now))
    except (TypeError, ValueError, IndexError, OverflowError):
        return None


class Fetcher:
    def __init__(self, config, transport=None, clock=time.time, sleep=time.sleep):
        self.cfg = config
        self._transport = transport or urllib_transport
        self._clock, self._sleep = clock, sleep
        self._last = {}       # host -> time of last request
        self._robots = {}     # host -> (policy, delay, expires)
        self._cache = {}      # canonical url -> (expires, Page)
        self.request_count = 0

    # --- politeness -------------------------------------------------------------------------------------------
    def _throttle(self, host, delay=0.0):
        gap = max(self.cfg.min_interval, min(delay or 0.0, self.cfg.max_crawl_delay))
        last = self._last.get(host)
        if last is not None:
            wait = last + gap - self._clock()
            if wait > 0:
                self._sleep(wait)
        self._last[host] = self._clock()

    def _raw(self, url, accept, max_bytes):
        """One transport call with the standard headers. Returns (status, lower-cased headers, body)."""
        hdrs = {"User-Agent": self.cfg.user_agent, "Accept": accept, "Accept-Encoding": "identity"}
        self.request_count += 1
        try:
            status, rh, body = self._transport("GET", url, hdrs, self.cfg.timeout, max_bytes)
        except TransportError:
            raise
        except (OSError, ValueError) as e:
            raise TransportError("network error: " + type(e).__name__) from None
        return status, _lower(rh), bytes(body or b"")

    def _robots_policy(self, host):
        now = self._clock()
        hit = self._robots.get(host)
        if hit and hit[2] > now:
            return hit
        url = "https://%s/robots.txt" % host
        policy, delay, ttl = "disallow", 0.0, 300
        try:
            self._throttle(host)
            status, rh, body = self._raw(url, "text/plain", self.cfg.max_robots_bytes)
            hops = 0
            while status in (301, 302, 303, 307, 308) and hops < 2:
                loc = urljoin(url, rh.get("location", ""))
                if host_of(loc) != host or not loc.startswith("https://"):
                    break
                hops += 1
                self._throttle(host)
                status, rh, body = self._raw(loc, "text/plain", self.cfg.max_robots_bytes)
            if status == 200 and len(body) <= self.cfg.max_robots_bytes:
                rp = RobotFileParser()
                rp.parse(body.decode("utf-8", "replace").splitlines())
                rp.modified()
                policy, delay, ttl = rp, float(rp.crawl_delay(self.cfg.user_agent) or 0), self.cfg.robots_ttl
            elif status in (401, 403):
                policy, ttl = "disallow", self.cfg.robots_ttl
            elif 400 <= status < 500 and status != 429:
                policy, ttl = "allow", self.cfg.robots_ttl      # no robots.txt: everything allowed
        except (TransportError, ValueError):
            pass                                                 # unreachable: be conservative, retry soon
        entry = (policy, delay, now + ttl)
        self._robots[host] = entry
        return entry

    def _check_robots(self, host, url):
        policy, delay, _ = self._robots_policy(host)
        if policy == "allow":
            return delay
        if policy == "disallow" or not policy.can_fetch(self.cfg.user_agent, url):
            raise RobotsDisallowed("robots.txt does not allow fetching this page (%s)" % host)
        return delay

    # --- main entry ---------------------------------------------------------------------------------------------
    def get(self, url, accept=ACCEPT):
        """Fetch one page. Raises ShoppingError subclasses; messages never include query strings."""
        url = validate_url(url, self.cfg)
        now = self._clock()
        hit = self._cache.get(url)
        if hit and hit[0] > now:
            p = hit[1]
            return Page(p.url, p.status, p.content_type, p.text, p.fetched_at, from_cache=True)
        orig, redirects, attempt = url, 0, 0
        while True:
            host = host_of(url)
            delay = self._check_robots(host, url)
            self._throttle(host, delay)
            log.debug("GET %s", log_url(url))
            status, rh, body = self._raw(url, accept, self.cfg.max_response_bytes)
            if status in (301, 302, 303, 307, 308):
                redirects += 1
                if redirects > self.cfg.max_redirects:
                    raise TooManyRedirects("too many redirects")
                loc = rh.get("location")
                if not loc:
                    raise FetchError("redirect without Location", status)
                try:
                    url = validate_url(urljoin(url, loc), self.cfg)    # allow-list re-checked on every hop
                except (InvalidUrl, DomainNotAllowed) as e:
                    raise type(e)("redirect target refused: " + str(e)) from None
                continue
            if status in (429, 503):
                wait = parse_retry_after(rh.get("retry-after"), self._clock())
                if attempt >= self.cfg.max_retries or (wait is not None and wait > self.cfg.max_retry_wait):
                    raise RateLimited("the site asked us to slow down (HTTP %d)" % status, retry_after=wait)
                self._sleep(min(self.cfg.max_retry_wait, wait if wait is not None else self.cfg.min_interval * 2 ** (attempt + 1)))
                attempt += 1
                continue
            if status >= 500:
                if attempt >= self.cfg.max_retries:
                    raise FetchError("server error (HTTP %d)" % status, status)
                self._sleep(self.cfg.min_interval * 2 ** (attempt + 1))
                attempt += 1
                continue
            if status != 200:
                raise FetchError("unexpected HTTP status %d" % status, status)
            if len(body) > self.cfg.max_response_bytes:
                raise ResponseTooLarge("response exceeds the size cap")
            ctype = rh.get("content-type", "").split(";")[0].strip().lower()
            if ctype not in PAGE_TYPES:
                raise UnsupportedContent("unsupported content type")
            m = re.search(r"charset=([\w\-]+)", rh.get("content-type", ""), re.I)
            try:
                text = body.decode(m.group(1) if m else "utf-8", "replace")
            except LookupError:
                text = body.decode("utf-8", "replace")
            page = Page(url, status, ctype, text, int(self._clock()))
            if self.cfg.cache_ttl and self.cfg.cache_entries:
                if len(self._cache) >= self.cfg.cache_entries:
                    self._cache.pop(next(iter(self._cache)))
                self._cache[orig] = self._cache[url] = (self._clock() + self.cfg.cache_ttl, page)
            return page
