"""Endpoint allow-list for Microsoft Graph v1.0 (Teams) + the DELEGATED permissions each one accepts.

Permission names come from the Graph API reference pages read on 2026-12-13 (list joinedTeams, list channels,
list channel messages, list replies, list chats, list chat messages, and the three post-message pages). A
permission list here is "any of": the grant needs at least one. Anything beyond those pages (admin-consent
requirements, licensing, metering) is NOT verified: see README "Graph caveats".
Only delegated (signed-in user) access is modelled. Personal Microsoft accounts are not supported by these APIs.
"""
import re

GRAPH_HOST = "graph.microsoft.com"
PREFIX = "/v1.0"
HOSTS = frozenset([GRAPH_HOST])
_ID = r"([A-Za-z0-9:_.@\-]{1,256})"      # team ids are GUIDs; channel/chat ids look like 19:xxxx@thread.v2


class Endpoint:
    def __init__(self, name, method, path_re, params, scopes, side_effect=False):
        self.name, self.method, self.host = name, method, GRAPH_HOST
        self.pattern = re.compile("^" + PREFIX + path_re + "$")
        self.params, self.scopes, self.side_effect = frozenset(params), tuple(scopes), side_effect


READ_PAGE = ("$top", "$skiptoken")
_CH_READ = ("ChannelMessage.Read.All", "Group.Read.All", "Group.ReadWrite.All")
_CH_SEND = ("ChannelMessage.Send", "Group.ReadWrite.All")
_T = "/teams/" + _ID + "/channels/" + _ID
_LIST = [
    Endpoint("joined_teams", "GET", "/me/joinedTeams", ("$skiptoken",), (
        "Team.ReadBasic.All", "TeamSettings.Read.All", "TeamSettings.ReadWrite.All", "Directory.Read.All",
        "Directory.ReadWrite.All", "User.Read.All", "User.ReadWrite.All")),
    Endpoint("channels", "GET", "/teams/" + _ID + "/channels", ("$filter", "$select", "$skiptoken"), (
        "Channel.ReadBasic.All", "ChannelSettings.Read.All", "ChannelSettings.ReadWrite.All", "Directory.Read.All",
        "Group.Read.All", "Group.ReadWrite.All")),
    Endpoint("channel_messages", "GET", _T + "/messages", READ_PAGE, _CH_READ),
    Endpoint("channel_message", "GET", _T + "/messages/" + _ID, (), _CH_READ),
    Endpoint("channel_replies", "GET", _T + "/messages/" + _ID + "/replies", READ_PAGE, _CH_READ),
    Endpoint("chats", "GET", "/me/chats", READ_PAGE + ("$filter", "$orderby"), ("Chat.ReadBasic", "Chat.Read", "Chat.ReadWrite")),
    Endpoint("chat_messages", "GET", "/chats/" + _ID + "/messages", READ_PAGE + ("$filter", "$orderby"),
             ("Chat.Read", "Chat.ReadWrite")),
    Endpoint("channel_post", "POST", _T + "/messages", (), _CH_SEND, True),
    Endpoint("channel_reply_post", "POST", _T + "/messages/" + _ID + "/replies", (), _CH_SEND, True),
    Endpoint("chat_post", "POST", "/chats/" + _ID + "/messages", (), ("ChatMessage.Send", "Chat.ReadWrite", "Group.ReadWrite.All"), True),
]
ENDPOINTS = {e.name: e for e in _LIST}


def norm_scope(s):
    """Accept 'Chat.Read' or 'https://graph.microsoft.com/Chat.Read'; compare case-insensitively."""
    return str(s).strip().rsplit("/", 1)[-1].lower()
