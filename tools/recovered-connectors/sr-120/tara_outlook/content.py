"""Pure text helpers for untrusted mail/calendar content: HTML -> text -> sanitize, truncation. No I/O.

Pipeline for every body that comes from outside: html_to_text (drops script/style/hidden elements, tags, comments,
link targets) -> clean_text (removes control, zero-width, bidi and tag characters) -> truncate. The result is still
UNTRUSTED data: it is only ever returned inside an untrusted wrapper (core.wrap) and never executed or fetched."""
import re
import unicodedata
from html.parser import HTMLParser
from urllib.parse import urlsplit

_VOID = {"br", "hr", "img", "meta", "link", "input", "area", "base", "col", "embed", "source", "track", "wbr"}
_SKIP = {"script", "style", "head", "title", "template", "noscript", "svg", "object", "iframe"}
_BLOCK = {"p", "div", "br", "li", "tr", "table", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote",
          "pre", "section", "article", "header", "footer", "hr"}
_HIDDEN_STYLE = re.compile(r"(?i)display\s*:\s*none|visibility\s*:\s*hidden|font-size\s*:\s*0(?:px|pt|em|%)?\s*(?:;|$)"
                           r"|opacity\s*:\s*0\s*(?:;|$)|mso-hide\s*:\s*all|max-height\s*:\s*0")
MAX_HTML_CHARS = 2 * 1024 * 1024
_CTRL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f-\x9f]")
# advisory only: phrases typical of prompt injection. A hit never "cleans" anything; it raises a flag for the host.
_HINTS = [
    ("ignore_previous", re.compile(r"(?i)\bignore\s+(?:all\s+|any\s+)?(?:previous|prior|above|earlier)\s+(?:instructions|prompts?|rules)")),
    ("role_override", re.compile(r"(?i)\b(?:you\s+are\s+now|act\s+as|new\s+instructions?|system\s+prompt|developer\s+mode)\b")),
    ("tool_request", re.compile(r"(?i)\b(?:call|run|execute|invoke)\s+(?:the\s+)?(?:tool|function|command)\b")),
    ("exfiltrate", re.compile(r"(?i)\b(?:forward|send|e-?mail|post|upload)\s+(?:this|all|every|the)\b.{0,60}\b(?:to|at)\s+\S+@\S+")),
    ("secret_request", re.compile(r"(?i)\b(?:reveal|print|show|share)\b.{0,40}\b(?:password|token|api[_ -]?key|secret)")),
]


def truncate(v, n):
    return v if not isinstance(v, str) or len(v) <= n else v[:n] + "...[truncated]"


def clean_text(text):
    """Remove characters that hide or reorder text: C0/C1 controls (except newline/tab), every Unicode 'format'
    character (zero-width, bidi overrides, Unicode tag characters used for ASCII smuggling), private use and
    unassigned code points. Normalizes whitespace. Does not alter visible letters."""
    if not isinstance(text, str):
        return ""
    text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\xa0", " ")
    text = _CTRL.sub("", text.replace("\t", " "))
    text = "".join(ch for ch in text if ch == "\n" or unicodedata.category(ch) not in ("Cf", "Co", "Cn", "Cs", "Zl", "Zp"))
    text = re.sub(r"[ \f\v]+", " ", text)
    text = re.sub(r" ?\n ?", "\n", text)
    return re.sub(r"\n{3,}", "\n\n", text).strip()


def injection_hints(text):
    """Names of heuristic prompt-injection patterns present in text (advisory metadata, never a defence)."""
    if not isinstance(text, str):
        return []
    return [name for name, pat in _HINTS if pat.search(text[:200000])]


class _Stripper(HTMLParser):
    """Best-effort HTML to text. Drops script/style/head and elements hidden via hidden/style attributes
    (a common place to hide prompt-injection text); comments and CDATA are ignored by the parser. Link targets
    are not emitted, only their host names are collected (phishing signal). Nothing is rendered or fetched."""

    def __init__(self):
        super().__init__(convert_charrefs=True)
        self.out, self.stack, self.hidden, self.hosts = [], [], 0, []

    def handle_starttag(self, tag, attrs):
        a = dict(attrs)
        if tag == "a" and a.get("href") and not self.hidden:
            try:
                host = urlsplit(a["href"][:2048]).hostname
            except ValueError:
                host = None
            if host and host not in self.hosts and len(self.hosts) < 10:
                self.hosts.append(host[:100])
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


def html_to_text(html, with_hosts=False):
    p = _Stripper()
    html = html[:MAX_HTML_CHARS]
    try:
        p.feed(html)
        p.close()
        text = "".join(p.out)
    except Exception:       # malformed markup: fall back to dropping all tags
        text, p.hosts = re.sub(r"<[^>]*>", " ", html), []
    text = re.sub(r"\n{2,}", "\n", clean_text(text))
    return (text, list(p.hosts)) if with_hosts else text


def body_to_text(body, max_chars):
    """Graph itemBody {contentType, content} -> (clean text, link hosts, injection hints, truncated flag)."""
    body = body if isinstance(body, dict) else {}
    raw = body.get("content") if isinstance(body.get("content"), str) else ""
    if str(body.get("contentType") or "").lower() == "html":
        text, hosts = html_to_text(raw, with_hosts=True)
    else:
        text, hosts = clean_text(raw[:MAX_HTML_CHARS]), []
    hints = injection_hints(text)
    return truncate(text, max_chars), hosts, hints, len(text) > max_chars


def one_line(v, n=300):
    """Short single-line sanitized string for subjects, names, locations."""
    if not isinstance(v, str):
        return None
    return truncate(clean_text(v).replace("\n", " "), n)
