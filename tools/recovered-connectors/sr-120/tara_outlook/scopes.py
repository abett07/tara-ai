"""Endpoint allow-list for Microsoft Graph v1.0 (mail + calendar) and the DELEGATED permissions each accepts.

Permission names were read from the Graph API reference pages (microsoftgraph/microsoft-graph-docs-contrib, v1.0) on
2026-12-13: list messages, get message, list mailFolders, folder messages, message delta, list attachments, get
attachment, create message, sendMail, reply, forward, calendarView, event delta, get event, create event, update
event, accept/tentativelyAccept/decline, getSchedule. A scope tuple is "any of": the grant needs at least one.
Where a page lists Mail.ReadBasic or Calendars.ReadBasic as least privileged we still require the full Read scope for
anything that returns a body (ReadBasic excludes bodies). Only delegated (signed-in user) access is modelled.
Anything beyond those pages (tenant policy, licensing, throttling numbers) is NOT verified: see README."""
import re

GRAPH_HOST = "graph.microsoft.com"
PREFIX = "/v1.0"
_ID = r"([A-Za-z0-9_\-=.]{1,512})"


class Endpoint:
    def __init__(self, name, method, path_re, params, scopes, side_effect=False, notifies=False):
        self.name, self.method, self.host = name, method, GRAPH_HOST
        self.pattern = re.compile("^" + PREFIX + path_re + "$")
        self.params, self.scopes = frozenset(params), tuple(scopes)
        self.side_effect, self.notifies = side_effect, notifies    # notifies: other people get an e-mail or invite


MAIL_R = ("Mail.Read", "Mail.ReadWrite")
MAIL_RB = ("Mail.ReadBasic", "Mail.Read", "Mail.ReadWrite")
CAL_R = ("Calendars.Read", "Calendars.ReadWrite")
CAL_RB = ("Calendars.ReadBasic", "Calendars.Read", "Calendars.ReadWrite")
_MSG_Q = ("$top", "$skip", "$select", "$filter", "$orderby", "$search", "$skiptoken")
_DELTA_Q = ("$select", "$deltatoken", "$skiptoken")
_CV_Q = ("startDateTime", "endDateTime", "$top", "$skip", "$select", "$orderby", "$skiptoken")
_LIST = [
    Endpoint("mail_folders", "GET", "/me/mailFolders", ("$top", "$skip", "$select", "$skiptoken"), MAIL_RB),
    Endpoint("messages", "GET", "/me/messages", _MSG_Q, MAIL_R),
    Endpoint("folder_messages", "GET", "/me/mailFolders/" + _ID + "/messages", _MSG_Q, MAIL_R),
    Endpoint("message", "GET", "/me/messages/" + _ID, ("$select",), MAIL_R),
    Endpoint("messages_delta", "GET", "/me/mailFolders/" + _ID + "/messages/delta", _DELTA_Q, MAIL_R),
    Endpoint("attachments", "GET", "/me/messages/" + _ID + "/attachments", ("$select", "$top", "$skip", "$skiptoken"), MAIL_R),
    Endpoint("attachment", "GET", "/me/messages/" + _ID + "/attachments/" + _ID, ("$select",), MAIL_R),
    Endpoint("calendar_view", "GET", "/me/calendarView", _CV_Q, CAL_R),
    Endpoint("calendar_delta", "GET", "/me/calendarView/delta", _DELTA_Q + ("startDateTime", "endDateTime"), CAL_R),
    Endpoint("event", "GET", "/me/events/" + _ID, ("$select",), CAL_R),
    Endpoint("get_schedule", "POST", "/me/calendar/getSchedule", (), CAL_RB),          # POST but read-only
    # ---- writes (reachable only through post()/patch(), after the approval gate) ----
    Endpoint("message_create", "POST", "/me/messages", (), ("Mail.ReadWrite",), True),
    Endpoint("send_mail", "POST", "/me/sendMail", (), ("Mail.Send",), True, True),
    Endpoint("message_reply", "POST", "/me/messages/" + _ID + "/reply", (), ("Mail.Send",), True, True),
    Endpoint("message_forward", "POST", "/me/messages/" + _ID + "/forward", (), ("Mail.Send",), True, True),
    Endpoint("event_create", "POST", "/me/events", (), ("Calendars.ReadWrite",), True),
    Endpoint("event_update", "PATCH", "/me/events/" + _ID, (), ("Calendars.ReadWrite",), True),
    Endpoint("event_accept", "POST", "/me/events/" + _ID + "/accept", (), ("Calendars.ReadWrite",), True),
    Endpoint("event_tentative", "POST", "/me/events/" + _ID + "/tentativelyAccept", (), ("Calendars.ReadWrite",), True),
    Endpoint("event_decline", "POST", "/me/events/" + _ID + "/decline", (), ("Calendars.ReadWrite",), True),
]
ENDPOINTS = {e.name: e for e in _LIST}


def norm_scope(s):
    """Accept 'Mail.Read' or 'https://graph.microsoft.com/Mail.Read'; compare case-insensitively."""
    return str(s).strip().rsplit("/", 1)[-1].lower()
