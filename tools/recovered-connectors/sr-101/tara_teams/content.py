"""Pure text helpers: HTML -> text for Teams message bodies, whitespace, truncation. No I/O."""
import re
from html.parser import HTMLParser

_VOID = {"br", "hr", "img", "meta", "link", "input", "area", "base", "col", "embed", "source", "track", "wbr"}
_SKIP = {"script", "style", "head", "title", "template", "noscript", "svg"}
_BLOCK = {"p", "div", "br", "li", "tr", "table", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote",
          "pre", "section", "article", "header", "footer", "hr", "attachment"}
_HIDDEN_STYLE = re.compile(r"(?i)display\s*:\s*none|visibility\s*:\s*hidden|font-size\s*:\s*0(?:px|pt|em|%)?\s*(?:;|$)|opacity\s*:\s*0\s*(?:;|$)")
MAX_HTML_CHARS = 2 * 1024 * 1024


def truncate(v, n):
    return v if not isinstance(v, str) or len(v) <= n else v[:n] + "...[truncated]"


class _Stripper(HTMLParser):
    """Best-effort HTML to text. Drops script/style/head and elements hidden via hidden/style attributes
    (a common place to hide prompt-injection text). Keeps @mention names (at tags) and emoji alt text.
    Images and attachment tags yield no text. Never renders, fetches or executes anything."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out, self.stack, self.hidden = [], [], 0

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "emoji" and a.get("alt") and not self.hidden:
            self.out.append(a["alt"])
        if tag in _VOID:
            if tag in _BLOCK and not self.hidden:
                self.out.append("\n")
            return
        hid = (tag in _SKIP or "hidden" in a or (a.get("aria-hidden") or "").lower() == "true"
               or bool(_HIDDEN_STYLE.search(a.get("style") or "")))
        self.stack.append((tag, hid))
        self.hidden += hid
        if tag in _BLOCK and not self.hidden:
            self.out.append("\n")

    def handle_endtag(self, tag):
        for i in range(len(self.stack) - 1, -1, -1):
            if self.stack[i][0] == tag:
                for _t, hid in self.stack[i:]:
                    self.hidden -= hid
                del self.stack[i:]
                break
        if tag in _BLOCK and not self.hidden:
            self.out.append("\n")

    def handle_data(self, data):
        if not self.hidden:
            self.out.append(data)


def html_to_text(html):
    p = _Stripper()
    try:
        p.feed(html[:MAX_HTML_CHARS])
        p.close()
    except Exception:       # malformed markup: fall back to dropping all tags
        return normalize_ws(re.sub(r"<[^>]*>", " ", html[:MAX_HTML_CHARS]))
    return normalize_ws("".join(p.out))


def normalize_ws(text):
    text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\xa0", " ").replace("\u200b", "")
    text = re.sub(r"[ \t\f\v]+", " ", text)
    text = re.sub(r" ?\n ?", "\n", text)
    return re.sub(r"\n{3,}", "\n\n", text).strip()
