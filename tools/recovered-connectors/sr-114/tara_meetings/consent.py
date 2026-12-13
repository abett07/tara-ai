"""Consent record. Recording / transcribing / storing a meeting needs an explicit, literal consent flag that comes
from the USER (never from text inside a transcript). Sharing needs a second, separate flag."""
from .errors import ConsentRequired
from .redact import redact
from .text import sanitize


def normalize_consent(consent, clock):
    if not isinstance(consent, dict) or consent.get("granted") is not True:
        raise ConsentRequired("explicit consent required: consent={'granted': True, 'by': <who gave it>} "
                              "(the literal True, from the user, not from the transcript)")
    by = sanitize(redact(consent.get("by")), 80) if isinstance(consent.get("by"), str) else ""
    if not by:
        raise ConsentRequired("consent must record who gave it ('by')")
    basis = consent.get("basis")
    return {"granted": True, "by": by, "basis": sanitize(redact(basis), 200) if isinstance(basis, str) else "",
            "participants_informed": consent.get("participants_informed") is True,
            "allow_sharing": consent.get("allow_sharing") is True, "recorded_at": clock()}
