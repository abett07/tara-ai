"""Detect fields the agent must never type into: passwords, payment cards, one-time codes, secrets.
The check runs on a LIVE description of the element at action time, never on a cached snapshot, and
over-refuses on purpose (a false refusal is cheap, a typed password is not)."""
import re

_AUTOCOMPLETE = {
    "current-password": "password", "new-password": "password", "one-time-code": "otp",
    "cc-number": "card", "cc-csc": "card", "cc-exp": "card", "cc-exp-month": "card",
    "cc-exp-year": "card", "cc-name": "card", "cc-type": "card", "cc-given-name": "card",
    "cc-family-name": "card", "cc-additional-name": "card",
}
_RULES = [
    ("password", re.compile(r"\b(pass\s*word|passwd|pwd|passphrase|pass\s*code|passcode)\b|\bpass\b")),
    ("otp", re.compile(r"\b(otp|totp|2fa|mfa|one\s*time|verification\s*code|verify\s*code|auth(entication|enticator)?\s*code|security\s*code|sms\s*code|pin|recovery\s*code|backup\s*code)\b")),
    ("card", re.compile(r"\b(card\s*(number|no|num)?|credit|debit|cc\s*(num|number)?|cvv|cvc|csc|expir(y|ation|es)|exp\s*(date|month|year)|iban|routing\s*number|account\s*number)\b")),
    ("secret", re.compile(r"\b(ssn|social\s*security|secret|api\s*key|private\s*key|access\s*token|seed\s*phrase|mnemonic)\b")),
]
_NORM = re.compile(r"[^a-z0-9]+")
_CARD_TEXT = re.compile(r"(?<!\d)(?:\d[ -]?){13,19}(?!\d)")
_SSN_TEXT = re.compile(r"(?<!\d)\d{3}-\d{2}-\d{4}(?!\d)")


def _norm(*parts):
    return " " + _NORM.sub(" ", " ".join(str(p or "") for p in parts).lower()).strip() + " "


def classify_field(d):
    """d: element description dict (type, nameAttr/name, id, placeholder, autocomplete, aria, label...).
    Returns None for an ordinary field, else 'password' | 'otp' | 'card' | 'secret'."""
    if not isinstance(d, dict):
        return "secret"
    if str(d.get("type") or "").lower() == "password":
        return "password"
    for tok in str(d.get("autocomplete") or "").lower().split():
        if tok in _AUTOCOMPLETE:
            return _AUTOCOMPLETE[tok]
    text = _norm(d.get("nameAttr"), d.get("id"), d.get("placeholder"), d.get("aria"), d.get("label"),
                 d.get("name") if d.get("tag") in ("input", "textarea") else "")
    for kind, rx in _RULES:
        if rx.search(text):
            return kind
    return None


def classify_form(fields):
    """fields: list of lightweight control descriptions from the element's <form>. First sensitive kind or None."""
    for f in fields or ():
        if isinstance(f, dict):
            k = classify_field({"type": f.get("type"), "nameAttr": f.get("name"), "id": f.get("id"),
                                "placeholder": f.get("placeholder"), "autocomplete": f.get("autocomplete"),
                                "aria": f.get("aria"), "label": f.get("label")})
            if k:
                return k
    return None


def luhn_ok(digits):
    total, alt = 0, False
    for ch in reversed(digits):
        n = ord(ch) - 48
        if alt:
            n *= 2
            if n > 9:
                n -= 9
        total += n
        alt = not alt
    return total % 10 == 0


def text_is_sensitive(text):
    """True if text to be typed looks like a payment card number (Luhn) or a US SSN."""
    if not isinstance(text, str):
        return False
    if _SSN_TEXT.search(text):
        return True
    for m in _CARD_TEXT.finditer(text):
        digits = re.sub(r"\D", "", m.group(0))
        if 13 <= len(digits) <= 19 and luhn_ok(digits):
            return True
    return False
