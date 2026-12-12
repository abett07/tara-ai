#!/usr/bin/env python3
"""Explicit synthetic smoke test against the separately started local browser bridge.
Requires two free fixture session slots; does not launch or change infrastructure.
Never prints session handles, captures personal desktop content, or uses real sites.
"""
import base64
import json
import struct
import urllib.error
import urllib.request

opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

def request(body, status=200, headers=None):
    h = {"Content-Type": "application/json", "x-tara-native-session": "1"}
    if headers:
        h.update(headers)
    req = urllib.request.Request(
        "http://127.0.0.1:8767/session", data=json.dumps(body).encode(), headers=h
    )
    try:
        with opener.open(req, timeout=12) as response:
            assert response.status == status
            return json.load(response)
    except urllib.error.HTTPError as error:
        assert error.code == status, (error.code, status)
        return None

def frame(agent, handle, actor="agent"):
    response = request({"action": "capture", "agent": agent, "handle": handle, "actor": actor})
    png = base64.b64decode(response["png"], validate=True)
    assert len(png) <= 96 * 1024
    assert png[:8] == b"\x89PNG\r\n\x1a\n"
    assert struct.unpack(">II", png[16:24]) == (640, 360)
    return response["frame"]

def main():
    a = b = None
    try:
        request({"action": "start", "agent": 20001}, 403, {"Origin": "http://untrusted.invalid"})
        a = request({"action": "start", "agent": 20001})["handle"]
        b = request({"action": "start", "agent": 20002})["handle"]
        assert a != b and len(a) == len(b) == 64
        assert frame(20001, a) == 1 and frame(20002, b) == 1
        assert frame(20001, a) == 2
        request({"action": "capture", "agent": 20002, "handle": a, "actor": "agent"}, 409)
        request({"action": "start", "agent": 20003}, 409)
        request({"action": "click", "agent": 20001, "handle": a}, 409)
        request({"action": "takeover", "agent": 20001, "handle": a})
        request({"action": "capture", "agent": 20001, "handle": a, "actor": "agent"}, 409)
        assert frame(20001, a, "human") == 3
        request({"action": "click", "agent": 20001, "handle": a})
        request({"action": "release", "agent": 20001, "handle": a})
        assert frame(20001, a) == 4
        request({"action": "close", "agent": 20001, "handle": a})
        a = None
        assert frame(20002, b) == 2
        print("PASS actual Playwright: separate contexts, bounded ordered PNG frames, cross-agent rejection, capacity, takeover/return, fixed human-only click and owned cleanup.")
    finally:
        if a:
            request({"action": "close", "agent": 20001, "handle": a})
        if b:
            request({"action": "close", "agent": 20002, "handle": b})

if __name__ == "__main__":
    main()
