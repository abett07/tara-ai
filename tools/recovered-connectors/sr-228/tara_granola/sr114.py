"""Shape notes so T.A.R.A. SR-114 (tara_meetings) can ingest them: the arguments of its meetings_ingest_text tool.
This module only BUILDS the argument dict; it imports nothing from SR-114 and calls nothing. The consent record must
again come from the user: it is validated here and passed through, never invented."""
import math
import re

from .consent import normalize_consent
from .errors import NotAvailable
from .redact import redact, redact_pii

_MD = re.compile(r"^\s*(?:#{1,6}\s+|[-*+]\s+(?:\[[ xX]\]\s*)?|\d+[.)]\s+)")


def _hms(s):
    s = int(s)
    return "%02d:%02d:%02d" % (s // 3600, s % 3600 // 60, s % 60)


def sr114_payload(rec, consent, clock, redact_pii_flag=False, max_chars=200000):
    c = normalize_consent(consent, clock)
    m, f = rec["meeting"], (redact_pii if redact_pii_flag else (lambda s: s))
    lines, warnings = [], []
    for t in m["turns"]:
        who = " ".join(t["speaker"].replace(":", " ").split())
        stamp = "[%s] " % _hms(t["start"]) if t["start"] is not None and t["start"] < 86400 * 3 else ""
        lines.append("%s%s%s" % (stamp, who + ": " if who else "", f(redact(t["text"]))))
    if not lines:
        lines = [f(redact(_MD.sub("", ln).strip())) for ln in m["notes"].split("\n") if ln.strip()]
        warnings.append("notes-only: no transcript was kept, so there are no speakers or timestamps")
    text = "\n".join(lines)
    if not text.strip():
        raise NotAvailable("meeting has neither a transcript nor notes to hand to SR-114")
    if len(text) > max_chars:
        text, warnings = text[:max_chars].rsplit("\n", 1)[0], warnings + ["text truncated to max_chars"]
    left = max(1, min(365, int(math.ceil((rec["retention_until"] - clock()) / 86400.0))))
    return {"tool": "meetings_ingest_text",
            "arguments": {"text": text, "format": "plain", "title": f(redact(m["title"])),
                          "consent": {"granted": True, "by": c["by"], "basis": c["basis"],
                                      "participants_informed": c["participants_informed"]},
                          "retention_days": left, "store_transcript": bool(rec["transcript_kept"])},
            "warnings": warnings}
