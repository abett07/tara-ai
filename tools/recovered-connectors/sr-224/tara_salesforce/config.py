"""Configuration. Everything is off by default; writes need a second, separate switch plus per-record allow-lists.
PII (email, phone, address, ...) is never returned, filtered on or written unless named in pii_fields."""
import os
import re
import stat

from .errors import AuthRequired

OBJECT_TYPES = ("Account", "Contact", "Lead", "Opportunity", "Task")
READ_ONLY_TYPES = ("OpportunityStage",)
KEY_PREFIX = {"Account": "001", "Contact": "003", "Lead": "00Q", "Opportunity": "006", "Task": "00T"}
DEFAULT_FIELDS = {
    "Account": ("Name", "Industry", "Type", "Website", "NumberOfEmployees", "AnnualRevenue", "BillingCity",
                "BillingState", "BillingCountry", "Description", "LastModifiedDate"),
    "Contact": ("FirstName", "LastName", "Title", "Department", "Account.Name", "Description", "LastModifiedDate"),
    "Lead": ("FirstName", "LastName", "Company", "Title", "Status", "Industry", "Description", "LastModifiedDate"),
    "Opportunity": ("Name", "StageName", "Amount", "CloseDate", "Probability", "Type", "NextStep", "IsClosed",
                    "IsWon", "AccountId", "Description", "LastModifiedDate"),
    "Task": ("Subject", "Description", "Status", "Priority", "ActivityDate", "WhoId", "WhatId", "CreatedDate",
             "LastModifiedDate"),
    "OpportunityStage": ("ApiName", "MasterLabel", "SortOrder", "IsActive", "IsClosed", "IsWon", "DefaultProbability"),
}
PII_FIELDS = frozenset([
    "Email", "Phone", "MobilePhone", "Fax", "HomePhone", "OtherPhone", "AssistantPhone", "Birthdate",
    "MailingStreet", "MailingCity", "MailingState", "MailingPostalCode", "MailingCountry", "OtherStreet",
    "Street", "City", "State", "PostalCode", "Country", "BillingStreet", "BillingPostalCode", "ShippingStreet",
    "ShippingPostalCode", "Website", "LinkedIn", "Twitter"])
PII_TYPES = ("Contact", "Lead", "Account")
# fields a draft may set (nothing else is ever sent); PII fields only when also listed in pii_fields + extras
DEFAULT_WRITE_FIELDS = {
    "Account": ("Name", "Industry", "Type", "Description"),
    "Contact": ("FirstName", "LastName", "Title", "Department", "Description"),
    "Lead": ("FirstName", "LastName", "Company", "Title", "Status", "Industry", "Description"),
    "Opportunity": ("Name", "StageName", "Amount", "CloseDate", "NextStep", "Type", "Description"),
    "Task": ("Subject", "Description", "Status", "Priority", "ActivityDate", "WhoId", "WhatId"),
}
_FIELD_RE = re.compile(r"^[A-Za-z][A-Za-z0-9_]{0,79}(\.[A-Za-z][A-Za-z0-9_]{0,79})?$")
_ID_RE = re.compile(r"^(?:[A-Za-z0-9]{15}|[A-Za-z0-9]{18})$")
_VERSION_RE = re.compile(r"^\d{2}\.0$")
_HOST_RE = re.compile(r"^[a-z0-9](?:[a-z0-9\-]{0,60}[a-z0-9])?(?:\.[a-z0-9](?:[a-z0-9\-]{0,60}[a-z0-9])?){1,6}$")
HOST_SUFFIXES = (".salesforce.com", ".force.com")


def valid_id(value, otype=None):
    """15/18-char Salesforce id; when otype is given the key prefix must match it."""
    if isinstance(value, bool) or not isinstance(value, str) or not _ID_RE.match(value):
        return False
    return otype is None or value.startswith(KEY_PREFIX[otype])


def validate_host(host, extra_suffixes=()):
    host = host.strip().lower() if isinstance(host, str) else ""
    if not _HOST_RE.match(host):
        raise ValueError("invalid host name")
    if not host.endswith(tuple(HOST_SUFFIXES) + tuple(extra_suffixes)):
        raise ValueError("host is not an allowed Salesforce domain")
    return host


def validate_instance_url(url, extra_suffixes=()):
    """https only, no credentials/port/path/query, host under an allowed Salesforce domain. Returns https://host."""
    if not isinstance(url, str) or not url.startswith("https://"):
        raise ValueError("instance_url must be an https URL")
    rest = url[len("https://"):].rstrip("/")
    if not rest or any(c in rest for c in "/?#@:\\ \t\r\n"):
        raise ValueError("instance_url must be just https://<host>")
    return "https://" + validate_host(rest, extra_suffixes)


def validate_version(version):
    if not isinstance(version, str) or not _VERSION_RE.match(version):
        raise ValueError("api_version must look like 60.0")
    return version


def _names(values, what, allowed=None):
    out = []
    for n in values or ():
        if not isinstance(n, str) or not _FIELD_RE.match(n):
            raise ValueError("invalid %s name" % what)
        out.append(n)
    return tuple(out)


class SalesforceConfig:
    """enabled / writes_enabled / allow_delete must be exactly True.

    instance_url: https://<mydomain>.my.salesforce.com (validated); api_version: e.g. "60.0" (ASSUMPTION: configurable).
    token_provider: callable() -> access token; may have a .refresh() method (see oauth.OAuthTokenProvider).
    approver: callable(draft_id, approval, preview) -> True (see drafts.ApprovalGate).
    allowed_objects: object types readable at all. fields: extra non-PII fields per type.
    pii_fields: PII field names that may be returned / filtered on / written. Default none.
    write_fields: extra writable fields per type (PII ones also need pii_fields).
    write_allowed_ids: {"Opportunity": ["006..."]}: the only existing records updates (and tasks logged against) may target.
    create_allowed_objects: types create drafts may create (Task is created via log_task, not here).
    delete_allowed_objects: types single-record delete drafts may target (only when allow_delete is True).
    write_allowed_stages: if non-empty, stage changes may only use these StageName values.
    min_api_remaining: refuse calls when the daily API allowance left (from Sforce-Limit-Info) drops below this.
    """

    def __init__(self, enabled=False, writes_enabled=False, allow_delete=False, instance_url=None,
                 api_version="60.0", token_provider=None, approver=None, allowed_objects=OBJECT_TYPES,
                 fields=None, pii_fields=(), write_fields=None, write_allowed_ids=None,
                 create_allowed_objects=(), delete_allowed_objects=(), write_allowed_stages=(),
                 extra_host_suffixes=(), timeout=30, max_retries=3, base_delay=0.5, min_api_remaining=200,
                 max_response_bytes=2 * 1024 * 1024, max_text_chars=500, max_total_chars=30000, max_results=50,
                 max_draft_text_chars=5000, draft_ttl_seconds=3600):
        self.enabled = enabled is True
        self.writes_enabled = writes_enabled is True
        self.allow_delete = allow_delete is True
        self.extra_host_suffixes = tuple(extra_host_suffixes or ())
        self.instance_url = validate_instance_url(instance_url, self.extra_host_suffixes) if instance_url else None
        self.api_version = validate_version(api_version)
        self.token_provider, self.approver = token_provider, approver
        bad = [o for o in allowed_objects if o not in OBJECT_TYPES]
        if bad:
            raise ValueError("unknown object type in allowed_objects")
        self.allowed_objects = frozenset(allowed_objects)
        self.pii_fields = frozenset(_names(pii_fields, "pii field"))
        self._extra = {}
        for t, names in (fields or {}).items():
            if t not in DEFAULT_FIELDS or t in READ_ONLY_TYPES:
                raise ValueError("fields can only extend " + ", ".join(OBJECT_TYPES))
            for n in _names(names, "field"):
                if n in PII_FIELDS and n not in self.pii_fields:
                    raise ValueError("field %s is PII: list it in pii_fields instead" % n)
            self._extra[t] = _names(names, "field")
        self._wextra = {}
        for t, names in (write_fields or {}).items():
            if t not in DEFAULT_WRITE_FIELDS:
                raise ValueError("write_fields keys must be one of " + ", ".join(OBJECT_TYPES))
            for n in _names(names, "write field"):
                if "." in n:
                    raise ValueError("write fields cannot be relationship paths")
                if n in PII_FIELDS and n not in self.pii_fields:
                    raise ValueError("write field %s is PII: list it in pii_fields too" % n)
            self._wextra[t] = _names(names, "write field")
        self.write_allowed_ids = {}
        for t, ids in (write_allowed_ids or {}).items():
            if t not in OBJECT_TYPES:
                raise ValueError("write_allowed_ids keys must be object types")
            if any(not valid_id(i, t) for i in ids):
                raise ValueError("invalid id in write_allowed_ids")
            self.write_allowed_ids[t] = frozenset(ids)
        for name, vals in (("create_allowed_objects", create_allowed_objects),
                           ("delete_allowed_objects", delete_allowed_objects)):
            if any(v not in OBJECT_TYPES for v in vals or ()):
                raise ValueError("unknown object type in " + name)
        if "Task" in (create_allowed_objects or ()):
            raise ValueError("Task is created with log_task, not create_allowed_objects")
        self.create_allowed_objects = frozenset(create_allowed_objects or ())
        self.delete_allowed_objects = frozenset(delete_allowed_objects or ())
        self.write_allowed_stages = frozenset(str(s) for s in (write_allowed_stages or ()))
        self.timeout, self.max_retries, self.base_delay = timeout, max_retries, base_delay
        self.min_api_remaining = max(0, int(min_api_remaining))
        self.max_response_bytes = max(1024, min(int(max_response_bytes), 16 * 1024 * 1024))
        self.max_text_chars = max(20, int(max_text_chars))
        self.max_total_chars = max(1000, int(max_total_chars))
        self.max_results = max(1, min(int(max_results), 200))
        self.max_draft_text_chars = max(100, min(int(max_draft_text_chars), 32000))
        self.draft_ttl_seconds = draft_ttl_seconds

    def fields_for(self, otype):
        """Fields that may be returned / filtered on for otype (defaults + extras + opted-in PII)."""
        out = list(DEFAULT_FIELDS[otype]) + list(self._extra.get(otype, ()))
        if otype in PII_TYPES:
            out += sorted(self.pii_fields)
        if otype == "Account":    # Website is in DEFAULT_FIELDS for Account but is PII-listed: honour opt-in
            if "Website" not in self.pii_fields:
                out = [f for f in out if f != "Website"]
        return tuple(dict.fromkeys(out))

    def write_fields_for(self, otype):
        out = list(DEFAULT_WRITE_FIELDS[otype]) + list(self._wextra.get(otype, ()))
        return tuple(dict.fromkeys(out))

    @property
    def allow_email(self):
        return "Email" in self.pii_fields

    @property
    def allow_phone(self):
        return bool(self.pii_fields & {"Phone", "MobilePhone", "Fax", "HomePhone", "OtherPhone", "AssistantPhone"})

    @classmethod
    def from_env(cls, environ=None, **kw):
        """TARA_SF_ENABLED=1, TARA_SF_WRITES=1, TARA_SF_INSTANCE_URL, TARA_SF_API_VERSION. Tokens are NOT read here."""
        env = os.environ if environ is None else environ
        kw.setdefault("enabled", env.get("TARA_SF_ENABLED") == "1")
        kw.setdefault("writes_enabled", env.get("TARA_SF_WRITES") == "1")
        if env.get("TARA_SF_INSTANCE_URL"):
            kw.setdefault("instance_url", env.get("TARA_SF_INSTANCE_URL"))
        if env.get("TARA_SF_API_VERSION"):
            kw.setdefault("api_version", env.get("TARA_SF_API_VERSION"))
        return cls(**kw)

    def __repr__(self):
        return "SalesforceConfig(enabled=%r, writes_enabled=%r, allow_delete=%r, instance_url=%r, token_provider=[HIDDEN])" % (
            self.enabled, self.writes_enabled, self.allow_delete, self.instance_url)


def env_token_provider(environ=None, name="TARA_SF_ACCESS_TOKEN"):
    env = os.environ if environ is None else environ

    def provider():
        return env.get(name, "")
    return provider


def check_secret_file(path, what="token file"):
    """Return the stripped text of a local file only its owner can access (chmod 600). Refuses symlinks,
    non-regular files, group/other-accessible files, foreign owners and files over 8 KB."""
    try:
        st = os.lstat(path)
    except OSError:
        raise AuthRequired("%s not readable" % what) from None
    if stat.S_ISLNK(st.st_mode) or not stat.S_ISREG(st.st_mode):
        raise AuthRequired("%s must be a regular file" % what)
    if st.st_mode & 0o077:
        raise AuthRequired("%s permissions too open (chmod 600)" % what)
    if hasattr(os, "geteuid") and st.st_uid != os.geteuid():
        raise AuthRequired("%s is not owned by the current user" % what)
    if st.st_size > 8192:
        raise AuthRequired("%s too large" % what)
    try:
        with open(path, "r", encoding="utf-8") as f:
            return f.read().strip()
    except (OSError, UnicodeDecodeError):
        raise AuthRequired("%s not readable" % what) from None


def file_token_provider(path):
    def provider():
        return check_secret_file(path)
    return provider
