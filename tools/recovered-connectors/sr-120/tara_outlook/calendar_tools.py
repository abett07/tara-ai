"""Calendar tools: list events (calendarView), get an event, free/busy, delta sync, plus LOCAL drafts for creating or
updating an event and for an RSVP. Nothing here notifies anybody: a draft that would e-mail attendees or the organizer
is a different action (..._notify) that needs sending_enabled, the recipient allow-list and its own approval.
All times: the caller's zone (default America/Chicago) is converted to what Graph needs; results say which zone."""
from datetime import timedelta

from .base import ToolsBase
from .common import (as_int, addr_list, check_body, check_id, check_optional_text, check_recipients_allowed,
                     check_subject, collect, person, s, wrap_page_args, bad_chars)
from .content import body_to_text, injection_hints
from .core import wrap
from .errors import InvalidResponse
from .query import valid_address
from .tz import local_naive, resolve_tz, to_utc_z, tz_payload

LIST_SELECT = ("id,subject,start,end,location,organizer,attendees,isAllDay,isCancelled,isOrganizer,responseStatus,"
               "showAs,type,bodyPreview,isOnlineMeeting,seriesMasterId")
GET_SELECT = LIST_SELECT + ",body"
DEFAULT_CHARS, MAX_CHARS = 4000, 20000
MAX_VIEW_DAYS, MAX_EVENT_DAYS, MAX_FB_DAYS, MAX_FB_PEOPLE = 92, 14, 31, 20
RSVP = {"accept": "event_accept", "tentative": "event_tentative", "decline": "event_decline"}


def _dt(v):
    if not isinstance(v, dict):
        return None
    return {"dateTime": s(v.get("dateTime"), 40), "timeZone": s(v.get("timeZone"), 60)}


def norm_event(e, max_chars=None):
    org = e.get("organizer") if isinstance(e.get("organizer"), dict) else {}
    loc = e.get("location") if isinstance(e.get("location"), dict) else {}
    rs = e.get("responseStatus") if isinstance(e.get("responseStatus"), dict) else {}
    atts = []
    for a in (e.get("attendees") or [])[:50]:
        if isinstance(a, dict):
            p = person(a) or {}
            st = a.get("status") if isinstance(a.get("status"), dict) else {}
            atts.append(dict(p, type=s(a.get("type"), 20), response=s(st.get("response"), 30)))
    preview = s(e.get("bodyPreview"), 255) or ""
    out = {"id": s(e.get("id"), 512), "subject": s(e.get("subject"), 300), "start": _dt(e.get("start")),
           "end": _dt(e.get("end")), "all_day": bool(e.get("isAllDay")), "cancelled": bool(e.get("isCancelled")),
           "location": s(loc.get("displayName"), 300), "organizer": person(org), "is_organizer": e.get("isOrganizer"),
           "my_response": s(rs.get("response"), 30), "show_as": s(e.get("showAs"), 20), "type": s(e.get("type"), 30),
           "is_online_meeting": bool(e.get("isOnlineMeeting")), "attendee_count": len(e.get("attendees") or []),
           "attendees": atts, "series_master_id": s(e.get("seriesMasterId"), 512), "preview": preview}
    hints = injection_hints(preview) + injection_hints(e.get("subject") if isinstance(e.get("subject"), str) else "")
    if max_chars is not None:
        text, hosts, bh, trunc = body_to_text(e.get("body"), max_chars)
        out.update(text=text, text_truncated=trunc, link_hosts=hosts)
        hints += bh
    out["injection_hints"] = sorted(set(hints))
    return out


def norm_event_changed(e):
    if "@removed" in e:
        rm = e.get("@removed")
        return {"id": s(e.get("id"), 512), "removed": True, "reason": s(rm.get("reason") if isinstance(rm, dict) else None, 40)}
    out = norm_event(e)
    out["removed"] = False
    return out


class CalendarTools(ToolsBase):
    def _zone(self, timezone):
        return resolve_tz(timezone or self.cfg.default_timezone)

    def _span(self, start, end, iana, max_days):
        a, b = to_utc_z(start, iana), to_utc_z(end, iana)
        if b <= a:
            raise ValueError("end must be after start")
        if (local_naive(b, "UTC") - local_naive(a, "UTC")) > timedelta(days=max_days):
            raise ValueError("time range is longer than %d days" % max_days)
        return a, b

    # ---- reads ----
    def calendar_list_events(self, start, end, timezone=None, limit=None, max_pages=None, page_token=None):
        self.core.enabled()
        iana, win = self._zone(timezone)
        a, b = self._span(start, end, iana, MAX_VIEW_DAYS)
        limit, max_pages, params = wrap_page_args(limit, max_pages)
        params.update({"startDateTime": a, "endDateTime": b, "$select": LIST_SELECT, "$orderby": "start/dateTime"})
        items, nxt, _d = collect(self.http, "/me/calendarView", params, limit, max_pages, page_token, norm_event,
                                 prefer={"outlook.timezone": iana})
        return wrap("outlook:calendar_events", events=items, count=len(items), time_zone=iana, windows_zone=win,
                    range_utc=[a, b], has_more=bool(nxt), next_page_token=nxt)

    def calendar_get_event(self, event_id, max_chars=None, timezone=None):
        self.core.enabled()
        check_id(event_id, "event_id")
        iana, win = self._zone(timezone)
        mc = as_int(max_chars, 100, MAX_CHARS, DEFAULT_CHARS, "max_chars")
        e = self.http.get("/me/events/" + event_id, {"$select": GET_SELECT},
                          prefer={"outlook.timezone": iana, "outlook.body-content-type": "html"})
        return wrap("outlook:event", event=norm_event(e, mc), time_zone=iana)

    def calendar_free_busy(self, addresses, start, end, timezone=None, interval_minutes=None):
        """Availability of up to 20 mailboxes (own address included if wanted). Only status and times come back."""
        self.core.enabled()
        iana, win = self._zone(timezone)
        people_ = addr_list(addresses, "addresses", self.cfg, True)
        if len(people_) > MAX_FB_PEOPLE:
            raise ValueError("at most %d addresses" % MAX_FB_PEOPLE)
        a, b = self._span(start, end, iana, MAX_FB_DAYS)
        st, en = local_naive(start, iana), local_naive(end, iana)
        body = {"schedules": people_, "startTime": tz_payload(st, iana), "endTime": tz_payload(en, iana),
                "availabilityViewInterval": as_int(interval_minutes, 5, 1440, 30, "interval_minutes")}
        data = self.http.post_read("/me/calendar/getSchedule", body, prefer={"outlook.timezone": iana})
        vals = data.get("value", [])
        if not isinstance(vals, list):
            raise InvalidResponse("Graph returned an unexpected list")
        out = []
        for v in vals[:MAX_FB_PEOPLE]:
            if not isinstance(v, dict):
                continue
            items = [{"status": s(i.get("status"), 20), "start": _dt(i.get("start")), "end": _dt(i.get("end"))}
                     for i in (v.get("scheduleItems") or [])[:200] if isinstance(i, dict)]
            err = v.get("error") if isinstance(v.get("error"), dict) else None
            out.append({"address": s(v.get("scheduleId"), 254), "availability_view": s(v.get("availabilityView"), 3000),
                        "busy_items": items, "error": s(err.get("message"), 200) if err else None})
        return wrap("outlook:free_busy", schedules=out, time_zone=iana, interval_minutes=body["availabilityViewInterval"],
                    legend="availability_view: 0 free, 1 tentative, 2 busy, 3 out of office, 4 working elsewhere")

    def calendar_delta(self, start=None, end=None, resume_link=None, timezone=None, max_pages=None):
        """Incremental event sync over a fixed window (Graph's calendarView delta). Pass back next_link until delta_link."""
        self.core.enabled()
        iana, _w = self._zone(timezone)
        max_pages = as_int(max_pages, 1, 5, 3, "max_pages")
        params = None
        if resume_link is None:
            if start is None or end is None:
                raise ValueError("start and end are required for the first call")
            a, b = self._span(start, end, iana, MAX_VIEW_DAYS)
            params = {"startDateTime": a, "endDateTime": b, "$select": LIST_SELECT}
        items, nxt, dl = collect(self.http, "/me/calendarView/delta", params, 1000, max_pages, resume_link,
                                 norm_event_changed, prefer={"outlook.timezone": iana, "odata.maxpagesize": 50}, loose=True)
        return wrap("outlook:calendar_delta", changes=[i for i in items if not i["removed"]],
                    removed=[i for i in items if i["removed"]], next_link=nxt, delta_link=dl, complete=dl is not None,
                    time_zone=iana)

    # ---- local drafts ----
    def _times(self, start, end, iana):
        st, en = local_naive(start, iana), local_naive(end, iana)
        if en <= st:
            raise ValueError("end must be after start")
        if en - st > timedelta(days=MAX_EVENT_DAYS):
            raise ValueError("an event can be at most %d days long" % MAX_EVENT_DAYS)
        return tz_payload(st, iana), tz_payload(en, iana)

    def _location(self, location):
        if location is None:
            return None
        if not isinstance(location, str) or not location.strip() or len(location) > 255 or bad_chars(location, False):
            raise ValueError("location must be a single line of 1-255 characters")
        return location.strip()

    def calendar_draft_event(self, subject, start, end, timezone=None, body=None, location=None, attendees=None,
                             notify_attendees=False):
        """New event draft. Without attendees nobody is told (action create_event). With attendees Graph would e-mail
        invitations, so notify_attendees=True must be said explicitly (action create_event_notify: sending_enabled,
        allow-list and a separate approval)."""
        iana, _w = self._zone(timezone)
        att = addr_list(attendees, "attendees", self.cfg)
        if att and notify_attendees is not True:
            raise ValueError("attendees would receive invitations: pass notify_attendees=True to draft that (needs separate approval)")
        if notify_attendees is True and not att:
            raise ValueError("notify_attendees needs at least one attendee")
        st, en = self._times(start, end, iana)
        p = {"subject": check_subject(subject), "start": st, "end": en, "timezone": iana,
             "body": check_optional_text(body, self.cfg, "body"), "location": self._location(location),
             "attendees": att, "notify_attendees": bool(att)}
        if att:
            check_recipients_allowed(self.cfg, att)
        return self._draft("event_create", "create_event_notify" if att else "create_event", p, notifies=bool(att))

    def _own_event(self, event_id):
        check_id(event_id, "event_id")
        e = self.http.get("/me/events/" + event_id, {"$select": "id,subject,start,end,attendees,isOrganizer,isCancelled,type,organizer"})
        return e

    def calendar_draft_event_update(self, event_id, subject=None, start=None, end=None, timezone=None, body=None,
                                    location=None):
        """Update draft for an event YOU organize (single events only). If it has attendees, Graph tells them about the
        change, so the action becomes update_event_notify (sending_enabled + allow-list + separate approval)."""
        e = self._own_event(event_id)
        if e.get("isOrganizer") is not True or e.get("isCancelled") is True or e.get("type") != "singleInstance":
            raise ValueError("only non-cancelled single events that you organize can be updated")
        if (start is None) != (end is None):
            raise ValueError("give start and end together")
        iana, _w = self._zone(timezone)
        ch = {}
        if subject is not None:
            ch["subject"] = check_subject(subject)
        if start is not None:
            ch["start"], ch["end"] = self._times(start, end, iana)
        if body is not None:
            ch["body"] = check_body(body, self.cfg)
        if location is not None:
            ch["location"] = self._location(location)
        if not ch:
            raise ValueError("nothing to change")
        att = sorted({(a.get("emailAddress") or {}).get("address", "").lower() for a in (e.get("attendees") or [])
                      if isinstance(a, dict)} - {""})
        p = {"event_id": event_id, "changes": ch, "timezone": iana, "event_subject": s(e.get("subject"), 300),
             "attendees_at_draft": att}
        if att:
            check_recipients_allowed(self.cfg, att)
        return self._draft("event_update", "update_event_notify" if att else "update_event", p, notifies=bool(att))

    def calendar_draft_rsvp(self, event_id, response, comment=None, send_response=False):
        """RSVP draft. By default the organizer is NOT told (sendResponse=false is always sent explicitly, because Graph's
        own default is true). send_response=True is action rsvp_notify (sending_enabled + allow-list + approval)."""
        if response not in RSVP:
            raise ValueError("response must be accept, tentative or decline")
        if not isinstance(send_response, bool):
            raise ValueError("send_response must be true or false")
        comment = check_optional_text(comment, self.cfg, "comment", 1000)
        e = self._own_event(event_id)
        if e.get("isOrganizer") is True or e.get("isCancelled") is True:
            raise ValueError("cannot RSVP to an event you organize or that is cancelled")
        org = ((e.get("organizer") or {}).get("emailAddress") or {}).get("address")
        p = {"event_id": event_id, "response": response, "comment": comment,
             "send_response": send_response, "event_subject": s(e.get("subject"), 300),
             "organizer": valid_address(org) if send_response and org else None}
        if send_response:
            if not p["organizer"]:
                raise ValueError("organizer address unknown; cannot send a response")
            check_recipients_allowed(self.cfg, [p["organizer"]])
        return self._draft("event_rsvp", "rsvp_notify" if send_response else "rsvp", p, notifies=send_response)
