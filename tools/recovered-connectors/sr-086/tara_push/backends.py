"""Backend adapters: build one HTTP request per message. No network here; the transport sends it.

ntfy is the default (self-hosted, e.g. on the Raspberry Pi over Tailscale). Links are always "view" actions that
open a URL: ntfy "http" actions (which would make the phone POST something) are never generated, so a tap
cannot approve or change anything by itself.
"""
import json
from collections import namedtuple

from .errors import BackendUnavailable

Request = namedtuple("Request", "method url headers body")
_JSON = {"Content-Type": "application/json; charset=utf-8", "Accept": "application/json"}


class Backend:
    name = "base"
    ok_statuses = (200,)

    def __init__(self, cfg):
        self.cfg = cfg

    def build(self, msg, token=None):
        raise NotImplementedError

    def ok(self, status):
        return status in self.ok_statuses

    def _headers(self, token, extra=None):
        h = dict(_JSON)
        h.update(extra or {})
        if token:
            h["Authorization"] = "Bearer " + token
        return h


class NtfyBackend(Backend):
    """ntfy JSON publish: POST <server>/ with {topic,title,message,priority,click,actions}. Token optional."""
    name = "ntfy"

    def build(self, msg, token=None):
        if not self.cfg.server_url or not self.cfg.topic:
            raise BackendUnavailable("ntfy needs server_url and topic")
        doc = {"topic": self.cfg.topic, "title": msg.title, "message": msg.body, "priority": msg.priority}
        if msg.click:
            doc["click"] = msg.click
            doc["actions"] = [{"action": "view", "label": "Open T.A.R.A.", "url": msg.click, "clear": True}]
        body = json.dumps(doc, ensure_ascii=True, separators=(",", ":")).encode("ascii")
        return Request("POST", self.cfg.server_url.rstrip("/") + "/", self._headers(token), body)


class UnifiedPushBackend(Backend):
    """POST the payload to a UnifiedPush endpoint (the endpoint URL is a secret capability).

    ASSUMPTION: the payload format is defined by the receiving Android app; this sends a small JSON document
    {title, message, priority, click}. A ntfy-distributor endpoint would show the raw JSON unless the app parses it."""
    name = "unifiedpush"
    ok_statuses = (200, 201, 202)

    def build(self, msg, token=None):
        if not self.cfg.server_url:
            raise BackendUnavailable("unifiedpush needs the endpoint URL as server_url")
        doc = {"title": msg.title, "message": msg.body, "priority": msg.priority}
        if msg.click:
            doc["click"] = msg.click
        body = json.dumps(doc, ensure_ascii=True, separators=(",", ":")).encode("ascii")
        return Request("POST", self.cfg.server_url, self._headers(token), body)


class GotifyBackend(Backend):
    """Gotify adapter (written from memory of the Gotify REST docs; UNVERIFIED against a server). Token required."""
    name = "gotify"

    def build(self, msg, token=None):
        if not self.cfg.server_url:
            raise BackendUnavailable("gotify needs server_url")
        if not token:
            raise BackendUnavailable("gotify needs an application token")
        prio = {1: 0, 2: 2, 3: 5, 4: 7, 5: 10}.get(msg.priority, 5)
        doc = {"title": msg.title, "message": msg.body, "priority": prio}
        if msg.click:
            doc["extras"] = {"client::notification": {"click": {"url": msg.click}}}
        headers = dict(_JSON)
        headers["X-Gotify-Key"] = token
        body = json.dumps(doc, ensure_ascii=True, separators=(",", ":")).encode("ascii")
        return Request("POST", self.cfg.server_url.rstrip("/") + "/message", headers, body)


class FcmBackend(Backend):
    """STUB. Firebase Cloud Messaging routes every notification through Google (cloud processing), so it is off by
    default (needs allow_cloud=True) and intentionally not implemented here."""
    name = "fcm"

    def build(self, msg, token=None):
        raise BackendUnavailable("FCM adapter is a stub (Google cloud); not implemented")


def make_backend(cfg):
    return {"ntfy": NtfyBackend, "unifiedpush": UnifiedPushBackend, "gotify": GotifyBackend, "fcm": FcmBackend}[cfg.backend](cfg)
