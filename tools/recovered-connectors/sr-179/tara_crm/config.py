"""Configuration. Everything is off by default; writes need a second, separate switch plus write allow-lists.
PII (email, phone, address, ...) is never returned unless named in pii_fields."""
import os
import re
import stat

from .errors import AuthRequired

OBJECT_TYPES = ("contact", "company", "deal", "note")
DEFAULT_FIELDS = {   # canonical names (HubSpot internal names); other adapters map to them
    "contact": ("firstname", "lastname", "jobtitle", "lifecyclestage", "hs_lead_status", "company"),
    "company": ("name", "domain", "industry", "numberofemployees", "annualrevenue", "city", "state",
                "country", "lifecyclestage"),
    "deal": ("dealname", "amount", "dealstage", "pipeline", "closedate", "dealtype"),
    "note": ("body", "timestamp"),
}
PII_FIELDS = frozenset([
    "email", "work_email", "hs_additional_emails", "phone", "mobilephone", "fax", "hs_whatsapp_phone_number",
    "address", "address2", "zip", "ip_address", "date_of_birth", "twitterhandle", "hs_linkedin_url"])
PII_TYPES = ("contact", "company")
_FIELD_RE = re.compile(r"^[a-z][a-z0-9_]{0,63}$")
_ID_RE = re.compile(r"^[A-Za-z0-9_\-]{1,64}$")


class CrmConfig:
    """enabled / writes_enabled must be exactly True.

    token_provider: callable() -> API token (HubSpot adapter only; never read from logs/config dumps).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    allowed_objects: object types readable at all (default all four).
    fields: extra NON-PII canonical field names per type, e.g. {"deal": ["hs_priority"]}.
    pii_fields: PII field names (see PII_FIELDS) that may be returned for contact/company. Default none.
    write_allowed_ids: {"deal": ["123"], "contact": [...]}: the only records writes may target.
    write_allowed_stages: if non-empty, deal-stage drafts may only use these stage ids.
    """

    def __init__(self, enabled=False, writes_enabled=False, token_provider=None, approver=None,
                 allowed_objects=OBJECT_TYPES, fields=None, pii_fields=(), write_allowed_ids=None,
                 write_allowed_stages=(), timeout=30, max_retries=3, base_delay=0.5,
                 max_response_bytes=2 * 1024 * 1024, max_text_chars=500, max_note_chars=2000,
                 max_total_chars=30000, max_results=50, max_draft_note_chars=5000, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.token_provider, self.approver = token_provider, approver
        bad = [o for o in allowed_objects if o not in OBJECT_TYPES]
        if bad:
            raise ValueError("unknown object type in allowed_objects")
        self.allowed_objects = frozenset(allowed_objects)
        self.pii_fields = frozenset(pii_fields or ())
        for n in self.pii_fields:
            if not isinstance(n, str) or not _FIELD_RE.match(n):
                raise ValueError("invalid pii field name")
        self._extra = {}
        for t, names in (fields or {}).items():
            if t not in DEFAULT_FIELDS or t == "note":
                raise ValueError("fields can only extend contact, company and deal")
            for n in names:
                if not isinstance(n, str) or not _FIELD_RE.match(n):
                    raise ValueError("invalid field name")
                if n in PII_FIELDS and n not in self.pii_fields:
                    raise ValueError("field %s is PII: list it in pii_fields instead" % n)
            self._extra[t] = tuple(names)
        self.write_allowed_ids = {}
        for t, ids in (write_allowed_ids or {}).items():
            if t not in ("contact", "company", "deal"):
                raise ValueError("write_allowed_ids keys must be contact, company or deal")
            clean = [str(i) for i in ids]
            if any(not _ID_RE.match(i) for i in clean):
                raise ValueError("invalid id in write_allowed_ids")
            self.write_allowed_ids[t] = frozenset(clean)
        self.write_allowed_stages = frozenset(str(s) for s in (write_allowed_stages or ()))
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_text_chars = max(20, int(max_text_chars))
        self.max_note_chars = max(100, int(max_note_chars))
        self.max_total_chars = max(1000, int(max_total_chars))
        self.max_results = max(1, min(int(max_results), 100))
        self.max_draft_note_chars = max(100, min(int(max_draft_note_chars), 20000))
        self.draft_ttl_seconds = draft_ttl_seconds

    def fields_for(self, otype):
        """Fields that may be returned for otype (defaults + extras + opted-in PII)."""
        out = list(DEFAULT_FIELDS[otype]) + list(self._extra.get(otype, ()))
        if otype in PII_TYPES:
            out += sorted(self.pii_fields)
        return tuple(dict.fromkeys(out))

    @property
    def allow_email(self):
        return bool(self.pii_fields & {"email", "work_email", "hs_additional_emails"})

    @property
    def allow_phone(self):
        return bool(self.pii_fields & {"phone", "mobilephone", "fax", "hs_whatsapp_phone_number"})

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_CRM_ENABLED=1, TARA_CRM_WRITES=1. The token is NOT read here (see the token providers)."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_CRM_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_CRM_WRITES") == "1")
        return cls(**kw)

    def __repr__(self):
        return "CrmConfig(enabled=%r, writes_enabled=%r, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled)


def env_token_provider(environ=None, name="TARA_CRM_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider


def file_token_provider(path):
    """Read the token from a local file that only its owner can access (chmod 600). Refuses symlinks,
    non-regular files, files readable by group/other, files owned by someone else and files over 4 KB."""
    def provider():
        try:
            st = os.lstat(path)
        except OSError:
            raise AuthRequired("token file not readable") from None
        if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
            raise AuthRequired("token file must be a regular file")
        if st.st_mode & 0o077:
            raise AuthRequired("token file permissions too open (chmod 600)")
        if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
            raise AuthRequired("token file is not owned by the current user")
        if st.st_size > 4096:
            raise AuthRequired("token file too large")
        try:
            with open(path, "r", encoding="utf-8") as f:
                return f.read().strip()
        except (OSError, UnicodeDecodeError):
            raise AuthRequired("token file not readable") from None
    return provider
