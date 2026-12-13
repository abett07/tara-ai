"""Secret redaction for log lines, exception messages and message text."""
import re

REDACTED = "[REDACTED]"
_TOKEN = re.compile(r"(?:xoxe\.)?xox[a-z]-[A-Za-z0-9_\-]{4,}|xapp-[A-Za-z0-9_\-]{4,}")
_WEBHOOK = re.compile(r"https://hooks\.slack(?:-gov)?\.com/[A-Za-z0-9_/\-]{8,}")
_BEARER = re.compile(r"(?i)bearer\s+[A-Za-z0-9._~+/=\-]+")
_PARAM = re.compile(r"(?i)\b(token|access_token|refresh_token|client_secret|signing_secret)=[^&\s\"']+")
_JSON = re.compile(r"(?i)(\"(?:token|access_token|refresh_token|client_secret|signing_secret)\"\s*:\s*)\"[^\"]*\"")


def redact(text, secrets=()):
    """Remove known secrets and token-looking patterns from *text*."""
    text = "" if text is None else str(text)
    for s in secrets or ():
        if s and len(s) >= 4:
            text = text.replace(s, REDACTED)
    text = _WEBHOOK.sub(REDACTED, text)
    text = _TOKEN.sub(REDACTED, text)
    text = _BEARER.sub("Bearer " + REDACTED, text)
    text = _PARAM.sub(lambda m: m.group(1) + "=" + REDACTED, text)
    text = _JSON.sub(lambda m: m.group(1) + '"' + REDACTED + '"', text)
    return text
