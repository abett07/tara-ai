"""Offline iCalendar free/busy reader. Keeps only busy INTERVALS (never titles, attendees or locations)."""
import os
import re
from datetime import datetime, timedelta, timezone

from .errors import BadRequest

_DUR = re.compile(r"^([+-])?P(?:(\d+)W)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:(\d+)S)?)?$")


def _unfold(text):
    out = []
    for line in text.replace("\r\n", "\n").replace("\r", "\n").split("\n"):
        if line[:1] in (" ", "\t") and out:
            out[-1] += line[1:]
        else:
            out.append(line)
    return out


def _split(line):
    head, _, value = line.partition(":")
    parts = head.split(";")
    params = {}
    for p in parts[1:]:
        k, _, v = p.partition("=")
        params[k.upper()] = v.strip('"')
    return parts[0].upper(), params, value.strip()


def _parse_time(value, params, warnings):
    """-> (aware UTC datetime, is_date_only)."""
    v = value.strip()
    if len(v) == 8 and v.isdigit():
        return datetime.strptime(v, "%Y%m%d").replace(tzinfo=timezone.utc), True
    if v.endswith("Z"):
        return datetime.strptime(v, "%Y%m%dT%H%M%SZ").replace(tzinfo=timezone.utc), False
    naive = datetime.strptime(v, "%Y%m%dT%H%M%S")
    tzid = params.get("TZID")
    if tzid:
        try:
            from zoneinfo import ZoneInfo
            return naive.replace(tzinfo=ZoneInfo(tzid)).astimezone(timezone.utc), False
        except Exception:
            warnings.add("unknown TZID treated as UTC")
    else:
        warnings.add("floating times treated as UTC")
    return naive.replace(tzinfo=timezone.utc), False


def _duration(value):
    m = _DUR.match(value.strip())
    if not m or not any(m.groups()[1:]):
        raise ValueError("bad duration")
    w, d, h, mi, s = [int(x or 0) for x in m.groups()[1:]]
    td = timedelta(weeks=w, days=d, hours=h, minutes=mi, seconds=s)
    return -td if m.group(1) == "-" else td


class FreeBusy:
    def __init__(self, intervals=(), warnings=()):
        self.busy = sorted(intervals)
        self.warnings = sorted(set(warnings))

    @classmethod
    def from_ics_text(cls, text, max_bytes=1024 * 1024):
        if not isinstance(text, str) or len(text.encode("utf-8", "replace")) > max_bytes:
            raise BadRequest("calendar text missing or too large")
        warnings, busy = set(), []
        block, props = None, {}
        for line in _unfold(text):
            name, params, value = _split(line)
            if name == "BEGIN" and value.upper() in ("VEVENT", "VFREEBUSY"):
                block, props = value.upper(), {"fb": []}
            elif name == "END" and block and value.upper() == block:
                try:
                    busy.extend(cls._finish(block, props, warnings))
                except (ValueError, KeyError):
                    warnings.add("some entries could not be parsed")
                block = None
            elif block:
                if name == "FREEBUSY":
                    props["fb"].append((params, value))
                else:
                    props[name] = (params, value)
        return cls(busy, warnings)

    @staticmethod
    def _finish(block, props, warnings):
        if block == "VFREEBUSY":
            out = []
            for params, value in props["fb"]:
                if params.get("FBTYPE", "BUSY").upper() == "FREE":
                    continue
                for item in value.split(","):
                    a, _, b = item.partition("/")
                    s, _ = _parse_time(a, {}, warnings)
                    e = s + _duration(b) if b.startswith(("P", "+P", "-P")) else _parse_time(b, {}, warnings)[0]
                    out.append((s, e))
            return out
        if props.get("STATUS", ({}, ""))[1].upper() == "CANCELLED" or props.get("TRANSP", ({}, ""))[1].upper() == "TRANSPARENT":
            return []
        if "RRULE" in props or "RDATE" in props:
            warnings.add("recurring events are not expanded (only the first occurrence counts)")
        sp, sv = props["DTSTART"]
        s, date_only = _parse_time(sv, sp, warnings)
        if "DTEND" in props:
            e = _parse_time(props["DTEND"][1], props["DTEND"][0], warnings)[0]
        elif "DURATION" in props:
            e = s + _duration(props["DURATION"][1])
        else:
            e = s + (timedelta(days=1) if date_only else timedelta(0))
        return [(s, e)] if e > s else []

    @classmethod
    def from_file(cls, path, max_bytes=1024 * 1024):
        try:
            st = os.stat(path)
            if st.st_size > max_bytes:
                raise BadRequest("calendar file too large")
            with open(path, "r", encoding="utf-8", errors="replace") as f:
                return cls.from_ics_text(f.read(max_bytes + 1), max_bytes)
        except OSError:
            raise BadRequest("calendar file not readable") from None

    def conflicts(self, start, end):
        """Busy intervals overlapping [start, end)."""
        return [(s, e) for s, e in self.busy if s < end and e > start]

    def is_free(self, start, end):
        return not self.conflicts(start, end)
