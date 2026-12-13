"""Source adapters. Read-only: an adapter can only look products up; none can buy, add to a cart or sign in."""
import time

from .errors import NoProductData, Unsupported
from .extract import extract_offers
from .urls import host_of


class SourceAdapter:
    """Interface. Implement search() and/or fetch(); raise Unsupported for what you do not offer.
    Adapters return lists of models.Offer and must never perform any write, purchase or login action."""
    name = "adapter"
    requires_api_key = False

    def handles(self, url):
        return False

    def search(self, query, limit=10):
        raise Unsupported("%s does not support search" % self.name)

    def fetch(self, url):
        raise Unsupported("%s does not support fetching" % self.name)


class HtmlProductAdapter(SourceAdapter):
    """Generic adapter: fetch an allow-listed product page (robots-aware Fetcher) and read its JSON-LD/OpenGraph."""
    name = "html_jsonld"

    def __init__(self, fetcher, config, clock=time.time):
        self.fetcher, self.cfg, self.clock = fetcher, config, clock

    def handles(self, url):
        return self.cfg.host_allowed(host_of(url))

    def fetch(self, url):
        page = self.fetcher.get(url)
        offers = extract_offers(page.text, page.url, self.cfg.max_offers_per_page, self.cfg.max_text_chars)
        if not offers:
            raise NoProductData("no schema.org Product/Offer or OpenGraph product data found on the page")
        host = host_of(page.url)
        for o in offers:
            o.source, o.source_url, o.fetched_at = self.name, page.url, page.fetched_at
            if not o.seller:
                o.seller = host
                o.notes.append("seller not stated on page; shown as the page host")
        return offers


class OfficialApiAdapter(SourceAdapter):
    """STUB for an official retailer/price API (for example a merchant's own product API or a price-data API).

    No API keys are bundled and nothing is called. To add one: subclass, take the key from a key provider the
    host app passes in (never from source or logs), call an allow-listed HTTPS endpoint through an injected
    transport, and map the response to models.Offer. Until then both methods raise Unsupported.
    """
    name = "official_api_stub"
    requires_api_key = True

    def __init__(self, name=None, key_provider=None):
        if name:
            self.name = name
        self.key_provider = key_provider

    def search(self, query, limit=10):
        raise Unsupported("official API adapter %s is a stub: not implemented, no keys configured" % self.name)

    def fetch(self, url):
        raise Unsupported("official API adapter %s is a stub: not implemented, no keys configured" % self.name)
