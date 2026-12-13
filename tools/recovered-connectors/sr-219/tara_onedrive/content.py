"""Pure text helpers: cleaning of attacker-controlled strings (file names, descriptions), local file name safety."""
import re
import unicodedata

_CTRL = re.compile(r"[\x00-\x1f\x7f-\x9f]")
# bidi overrides/isolates, zero-width and BOM characters are used to disguise names (e.g. report<RLO>fdp.exe)
_INVIS = re.compile("[\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]")
_BAD_REMOTE_NAME = re.compile(r"[\x00-\x1f\x7f\"*:<>?/\\|%\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]")
_BAD_LOCAL = re.compile(r"[\x00-\x1f\x7f-\x9f\"*:<>?/\\|\u200b-\u200f\u202a-\u202e\u2060-\u206f\ufeff]")
_RESERVED = {"con", "prn", "aux", "nul"} | {"com%d" % i for i in range(1, 10)} | {"lpt%d" % i for i in range(1, 10)}
_SECRETISH = re.compile(r"(?i)(^\.env|^\.netrc|^id_(rsa|dsa|ecdsa|ed25519)|\.pem$|\.key$|\.p12$|\.pfx$|\.kdbx$|"
                        r"^credentials|^secrets?\b|^tokens?\.|^passwords?\.|^passwd|\.ssh$|\.gnupg$)")


def truncate(v, n):
    return v if not isinstance(v, str) or len(v) <= n else v[:n] + "...[truncated]"


def clean_text(v, n=300):
    """Remote string -> printable, bounded text. Returns None for non-strings."""
    if not isinstance(v, str):
        return None
    v = unicodedata.normalize("NFC", v)
    return truncate(_INVIS.sub("", _CTRL.sub(" ", v)).strip(), n)


def valid_remote_name(name):
    """A single path segment to create on OneDrive/SharePoint. Conservative: no separators, no reserved characters,
    no control or bidi characters, no leading/trailing space or dot, 1..255 chars, not '.' or '..'."""
    if not isinstance(name, str) or not 1 <= len(name) <= 255:
        return False
    if _BAD_REMOTE_NAME.search(name) or name != name.strip() or name.endswith(".") or set(name) <= {"."}:
        return False
    return not name.lower().startswith("~$") and name.lower() not in _RESERVED


def safe_local_name(name, max_bytes=120):
    """Remote name -> safe local file name (single segment, no traversal, no reserved Windows names, bounded)."""
    name = _BAD_LOCAL.sub("_", unicodedata.normalize("NFC", name if isinstance(name, str) else ""))
    name = name.strip(" .") or "download"
    stem, dot, ext = name.rpartition(".")
    if not dot or not stem:
        stem, ext = name, ""
    if stem.lower() in _RESERVED:
        stem = "_" + stem
    ext = ("." + ext) if ext else ""
    ext = ext.encode("utf-8")[:20].decode("utf-8", "ignore")
    room = max(1, max_bytes - len(ext.encode("utf-8")))
    stem = stem.encode("utf-8")[:room].decode("utf-8", "ignore") or "download"
    return stem + ext


def looks_secret_name(name):
    """Best-effort refusal to upload obviously secret files (keys, .env, password databases)."""
    return bool(_SECRETISH.search(name or ""))
