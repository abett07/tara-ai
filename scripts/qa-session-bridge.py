#!/usr/bin/env python3
"""Explicit synthetic smoke test against the separately started local browser bridge.
Requires two free fixture session slots; does not launch or change infrastructure.
Never prints session handles, captures personal desktop content, or uses real sites.
"""
import base64
import json
import struct
import http.client
import os
import secrets
import stat
import re

def credential():
    path = os.environ["TARA_NATIVE_AUTH_FILE"]
    assert os.path.isabs(path)
    fd = os.open(os.path.dirname(path), os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        parent = os.fstat(fd)
        assert parent.st_uid == os.getuid() and stat.S_IMODE(parent.st_mode) == 0o700
        file = os.open(os.path.basename(path), os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=fd)
        try:
            st = os.fstat(file)
            assert stat.S_ISREG(st.st_mode) and st.st_uid == os.getuid() and stat.S_IMODE(st.st_mode) == 0o600 and st.st_nlink == 1
            raw = os.read(file, 66)
            assert re.fullmatch(rb"[0-9a-f]{64}\n?", raw)
            return raw.rstrip(b"\n").decode("ascii")
        finally:
            os.close(file)
    finally:
        os.close(fd)

PORT=int(os.environ.get("TARA_BROWSER_PORT", "8767"))
assert 1024 <= PORT <= 65535

def request(body, status=200, headers=None, authenticated=True, request_id=None):
    rid = request_id or secrets.token_hex(16)
    data = json.dumps(body).encode()
    h = {"Content-Type": "application/json", "Content-Length": str(len(data)), "Connection": "close", "x-tara-request-id": rid}
    if authenticated:
        h["Authorization"] = "Bearer " + credential()
    if headers:
        h.update(headers)
    conn = http.client.HTTPConnection("127.0.0.1", PORT, timeout=12)
    try:
        conn.putrequest("POST", "/session", skip_accept_encoding=True)
        for k, v in h.items():
            conn.putheader(k, v)
        conn.endheaders(data)
        response = conn.getresponse()
        assert response.status == status, (response.status, status)
        raw = response.read(140 * 1024 + 1)
        assert len(raw) <= 140 * 1024
        if status != 200:
            return None
        result = json.loads(raw)
        receipt = result["receipt"]
        assert receipt["request"] == rid and receipt["agent"] == body["agent"] and receipt["action"] == body["action"]
        assert receipt["status"] == "completed" and receipt["fixture_only"] is True
        assert re.fullmatch(r"[0-9a-f]{32}", receipt["id"])
        return result
    finally:
        conn.close()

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
        request({"action": "start", "agent": 20001}, 409, authenticated=False)
        request({"action": "start", "agent": 20001}, 409, {"Authorization": "Bearer " + "0"*64})
        rid = secrets.token_hex(16)
        first = request({"action": "start", "agent": 20001}, request_id=rid)
        a = first["handle"]
        assert request({"action": "start", "agent": 20001}, request_id=rid) == first
        request({"action": "start", "agent": 20002}, 409, request_id=rid)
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
        print("PASS authenticated actual Playwright: missing/wrong credential rejected, exact request replay and changed binding rejection, separate contexts, bounded ordered PNG frames, cross-agent rejection, capacity, takeover/return, fixed human-only click and owned cleanup.")
    finally:
        if a:
            request({"action": "close", "agent": 20001, "handle": a})
        if b:
            request({"action": "close", "agent": 20002, "handle": b})

if __name__ == "__main__":
    main()
