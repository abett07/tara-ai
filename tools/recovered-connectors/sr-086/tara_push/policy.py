"""Quiet hours and dedup keys. Pure functions."""
import hashlib
from datetime import datetime, timedelta, timezone as _tz


def local_minutes(cfg, ts):
    if cfg.utc_offset_minutes is not None:
        dt = datetime.fromtimestamp(ts, _tz.utc) + timedelta(minutes=cfg.utc_offset_minutes)
    elif cfg.timezone:
        from zoneinfo import ZoneInfo
        dt = datetime.fromtimestamp(ts, ZoneInfo(cfg.timezone))
    else:
        dt = datetime.fromtimestamp(ts, _tz.utc)
    return dt.hour * 60 + dt.minute


def in_quiet_hours(cfg, ts):
    if not cfg.quiet_minutes:
        return False
    s, e = cfg.quiet_minutes
    m = local_minutes(cfg, ts)
    return (s <= m < e) if s < e else (m >= s or m < e)


def bypasses_quiet(cfg, priority):
    return priority >= cfg.quiet_bypass_priority


def dedup_hash(category, dedup_key, ref):
    """Same category + key (+ ref) inside the window means a duplicate. Without a key, category+ref is used."""
    raw = "%s|%s|%s" % (category, dedup_key or "", ref or "")
    return hashlib.sha256(raw.encode("utf-8")).hexdigest()[:32]
