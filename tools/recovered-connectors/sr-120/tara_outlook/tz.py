"""Time-zone handling. Default zone: America/Chicago (the user's). Graph event/query time zones are sent as Windows
names (what Graph documents for outlook.timezone and dateTimeTimeZone); IANA names are accepted from callers and
mapped. Conversions use the stdlib zoneinfo module; if the OS has no tz database only explicit-offset inputs work.
No I/O beyond what zoneinfo does."""
import re
from datetime import datetime, timedelta, timezone

try:
    from zoneinfo import ZoneInfo
except ImportError:      # pragma: no cover (Python < 3.9)
    ZoneInfo = None

DEFAULT_TZ = "America/Chicago"
# IANA -> Windows. Small curated list on purpose: anything else is refused rather than guessed.
IANA_TO_WINDOWS = {
    "UTC": "UTC", "America/Chicago": "Central Standard Time", "America/New_York": "Eastern Standard Time",
    "America/Denver": "Mountain Standard Time", "America/Phoenix": "US Mountain Standard Time",
    "America/Los_Angeles": "Pacific Standard Time", "America/Anchorage": "Alaskan Standard Time",
    "Pacific/Honolulu": "Hawaiian Standard Time", "America/Toronto": "Eastern Standard Time",
    "America/Vancouver": "Pacific Standard Time", "America/Mexico_City": "Central Standard Time (Mexico)",
    "America/Sao_Paulo": "E. South America Standard Time", "Europe/London": "GMT Standard Time",
    "Europe/Paris": "Romance Standard Time", "Europe/Berlin": "W. Europe Standard Time",
    "Europe/Madrid": "Romance Standard Time", "Asia/Kolkata": "India Standard Time", "Asia/Dubai": "Arabian Standard Time",
    "Asia/Singapore": "Singapore Standard Time", "Asia/Shanghai": "China Standard Time", "Asia/Tokyo": "Tokyo Standard Time",
    "Australia/Sydney": "AUS Eastern Standard Time",
}
_WIN_TO_IANA = {}
for _i, _w in IANA_TO_WINDOWS.items():
    _WIN_TO_IANA.setdefault(_w, _i)
_NAIVE = re.compile(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?$")
_AWARE = re.compile(r"^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2})(?::(\d{2}))?(?:\.\d{1,7})?(Z|[+-]\d{2}:\d{2})$")


def resolve_tz(name):
    """IANA or Windows zone name -> (iana, windows). ValueError for anything not in the curated table."""
    if not isinstance(name, str) or not name.strip():
        raise ValueError("time zone must be a non-empty string")
    name = name.strip()
    if name in IANA_TO_WINDOWS:
        return name, IANA_TO_WINDOWS[name]
    if name in _WIN_TO_IANA:
        return _WIN_TO_IANA[name], name
    raise ValueError("unsupported time zone (use an IANA name such as America/Chicago)")


def _zone(iana):
    if iana == "UTC":
        return timezone.utc
    if ZoneInfo is None:
        return None
    try:
        return ZoneInfo(iana)
    except Exception:
        return None


def tzdata_available(iana=DEFAULT_TZ):
    return _zone(iana) is not None


def _mk(m, tzinfo=None):
    y, mo, d, h, mi = (int(m.group(i)) for i in range(1, 6))
    s = int(m.group(6) or 0)
    try:
        return datetime(y, mo, d, h, mi, s, tzinfo=tzinfo)
    except ValueError:
        raise ValueError("invalid date or time") from None


def _offset(txt):
    if txt == "Z":
        return timezone.utc
    sign = -1 if txt[0] == "-" else 1
    hh, mm = int(txt[1:3]), int(txt[4:6])
    if hh > 14 or mm > 59:
        raise ValueError("invalid UTC offset")
    return timezone(sign * timedelta(hours=hh, minutes=mm))


def local_naive(value, iana):
    """Parse 'YYYY-MM-DDTHH:MM[:SS]' (local wall time in iana) or the same with Z/offset (converted into iana).
    Returns a naive datetime. Local times that do not exist or occur twice (DST change) are refused when the tz
    database is available: say which one you mean by giving an explicit UTC offset."""
    if not isinstance(value, str):
        raise ValueError("time must be an ISO 8601 string")
    value = value.strip()
    m = _NAIVE.match(value)
    if m:
        dt = _mk(m)
        z = _zone(iana)
        if z is not None and iana != "UTC":
            back = dt.replace(tzinfo=z).astimezone(timezone.utc).astimezone(z).replace(tzinfo=None)
            if back != dt:
                raise ValueError("local time does not exist (DST starts); pick another time")
            if dt.replace(tzinfo=z, fold=0).utcoffset() != dt.replace(tzinfo=z, fold=1).utcoffset():
                raise ValueError("ambiguous local time (DST ends); give an explicit UTC offset")
        return dt
    m = _AWARE.match(value)
    if m:
        aware = _mk(m, _offset(m.group(7)))
        z = _zone(iana)
        if z is None:
            raise ValueError("no time-zone database available: give times in UTC (Z) and ask for UTC")
        return aware.astimezone(z).replace(tzinfo=None)
    raise ValueError("time must look like 2026-12-14T09:30:00 (optionally with Z or an offset)")


def to_utc_z(value, iana):
    """Any accepted time string -> 'YYYY-MM-DDTHH:MM:SSZ' (for calendarView query parameters, which Graph reads as UTC
    when no offset is present, so we always send an explicit Z)."""
    value = value.strip() if isinstance(value, str) else value
    if isinstance(value, str):
        m = _AWARE.match(value)
        if m:
            return _mk(m, _offset(m.group(7))).astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    dt = local_naive(value, iana)
    z = _zone(iana)
    if z is None:
        raise ValueError("no time-zone database available: give times with Z or an explicit offset")
    return dt.replace(tzinfo=z).astimezone(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")


def fmt_local(dt):
    return dt.strftime("%Y-%m-%dT%H:%M:%S")


def tz_payload(dt, iana):
    """Graph dateTimeTimeZone object for a naive local datetime."""
    return {"dateTime": fmt_local(dt), "timeZone": resolve_tz(iana)[1]}
