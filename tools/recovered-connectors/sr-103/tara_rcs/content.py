"""Validation and normalisation of outgoing RBM content (text, suggestions, standalone rich card).

ASSUMPTION (unverified live): the limits and JSON shapes below come from memory of Google's RBM docs
(text 3072 chars, card title 200, description 2000, suggestion text 25, up to 11 suggestions on a message and 4 on a
card, https media URLs). Confirm before going live. Nothing here touches the network."""
import hashlib
import re
from urllib.parse import urlsplit

from .errors import PayloadError
from .sanitize import strip_invisible

_PHONE = re.compile(r"^\+[1-9]\d{7,14}\Z")
_HEIGHTS = ("SHORT", "MEDIUM", "TALL")


def _text(value, name, limit, allow_empty=False, multiline=True):
    if not isinstance(value, str):
        raise PayloadError("%s must be a string" % name)
    t = strip_invisible(value).strip()
    if not multiline and re.search(r"[\r\n\t]", t):
        raise PayloadError("%s must be a single line" % name)
    if not t and not allow_empty:
        raise PayloadError("%s is empty" % name)
    if len(t) > limit:
        raise PayloadError("%s is longer than %d characters" % (name, limit))
    return t


def check_url(url, cfg, what="url"):
    """https only, no credentials, no odd port, host must be on cfg.allowed_url_hosts (empty = none)."""
    if not isinstance(url, str) or len(url) > 2000 or re.search(r"[\s\x00-\x1f]", url):
        raise PayloadError("invalid %s" % what)
    try:
        u = urlsplit(url)
        port = u.port
    except ValueError:
        raise PayloadError("invalid %s" % what) from None
    host = (u.hostname or "").lower()
    if u.scheme != "https" or u.username or u.password or port not in (None, 443) or not host:
        raise PayloadError("%s must be a plain https URL" % what)
    if host not in cfg.allowed_url_hosts:
        raise PayloadError("%s host is not on the allowed_url_hosts list" % what)
    return url


def clean_suggestions(items, cfg, limit):
    """items: list of dicts {type: reply|open_url|dial, text, postback?, url?, phone?}. Returns normalised list."""
    if items is None:
        return []
    if not isinstance(items, (list, tuple)):
        raise PayloadError("suggestions must be a list")
    if len(items) > limit:
        raise PayloadError("at most %d suggestions are allowed here" % limit)
    out = []
    for it in items:
        if not isinstance(it, dict):
            raise PayloadError("each suggestion must be an object")
        kind = it.get("type", "reply")
        extra = set(it) - {"type", "text", "postback", "url", "phone"}
        if extra:
            raise PayloadError("unexpected suggestion fields: %s" % ", ".join(sorted(map(str, extra))))
        text = _text(it.get("text"), "suggestion text", cfg.max_suggestion_chars, multiline=False)
        pb = it.get("postback")
        if pb is None:
            pb = "tara:" + hashlib.sha256(text.encode("utf-8")).hexdigest()[:12]
        pb = _text(pb, "postback", cfg.max_postback_chars, multiline=False)
        s = {"type": kind, "text": text, "postback": pb}
        if kind == "reply":
            if "url" in it or "phone" in it:
                raise PayloadError("a reply suggestion has no url or phone")
        elif kind == "open_url":
            s["url"] = check_url(it.get("url"), cfg, "suggestion url")
        elif kind == "dial":
            phone = it.get("phone")
            if not isinstance(phone, str) or not _PHONE.match(phone):
                raise PayloadError("dial suggestion needs an E.164 phone like +15551230001")
            s["phone"] = phone
        else:
            raise PayloadError("unsupported suggestion type (reply, open_url, dial only)")
        out.append(s)
    return out


def build_text(text, suggestions, cfg):
    return {"kind": "text", "text": _text(text, "text", cfg.max_text_chars),
            "suggestions": clean_suggestions(suggestions, cfg, cfg.max_suggestions)}


def build_card(title, description, media_url, media_height, suggestions, cfg):
    t = _text(title or "", "title", cfg.max_card_title_chars, allow_empty=True, multiline=False)
    d = _text(description or "", "description", cfg.max_card_desc_chars, allow_empty=True)
    media = None
    if media_url:
        h = media_height or "MEDIUM"
        if h not in _HEIGHTS:
            raise PayloadError("media_height must be SHORT, MEDIUM or TALL")
        media = {"url": check_url(media_url, cfg, "media url"), "height": h}
    if not (t or d or media):
        raise PayloadError("a card needs a title, a description or media")
    return {"kind": "card", "title": t, "description": d, "media": media,
            "suggestions": clean_suggestions(suggestions, cfg, cfg.max_card_suggestions)}


def _rbm_suggestion(s):
    if s["type"] == "reply":
        return {"reply": {"text": s["text"], "postbackData": s["postback"]}}
    act = {"text": s["text"], "postbackData": s["postback"]}
    if s["type"] == "open_url":
        act["openUrlAction"] = {"url": s["url"]}
    else:
        act["dialAction"] = {"phoneNumber": s["phone"]}
    return {"action": act}


def to_rbm_body(spec):
    """Normalised spec -> RBM agentMessages request body (AgentMessage)."""
    sug = [_rbm_suggestion(s) for s in spec["suggestions"]]
    if spec["kind"] == "text":
        cm = {"text": spec["text"]}
        if sug:
            cm["suggestions"] = sug
        return {"contentMessage": cm}
    content = {}
    if spec["title"]:
        content["title"] = spec["title"]
    if spec["description"]:
        content["description"] = spec["description"]
    if spec["media"]:
        content["media"] = {"height": spec["media"]["height"],
                            "contentInfo": {"fileUrl": spec["media"]["url"], "forceRefresh": False}}
    if sug:
        content["suggestions"] = sug
    return {"contentMessage": {"richCard": {"standaloneCard": {"cardOrientation": "VERTICAL",
                                                               "cardContent": content}}}}


def plain_text_of(spec):
    """The text an SMS fallback would carry (suggestions and media are dropped)."""
    if spec["kind"] == "text":
        return spec["text"]
    return "\n".join(x for x in (spec["title"], spec["description"]) if x)
