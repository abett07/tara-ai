"""Minimal RFC 6455 WebSocket client (stdlib only), just enough for the Chrome DevTools Protocol.

Loopback ws:// only (the DevTools endpoint must never be reached over a network). Client frames are
masked, ping is answered with pong, fragments are reassembled, and message size is capped."""
import base64
import hashlib
import os
import socket
import struct
from urllib.parse import urlsplit

from .errors import WebSocketError

_GUID = b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11"
_LOOPBACK = ("127.0.0.1", "localhost", "::1")


def accept_key(key_b64):
    return base64.b64encode(hashlib.sha1(key_b64.encode("ascii") + _GUID).digest()).decode("ascii")


def encode_frame(opcode, payload, mask=True, key=None, fin=True):
    head = bytes([(0x80 if fin else 0) | opcode])
    n = len(payload)
    mbit = 0x80 if mask else 0
    if n < 126:
        head += bytes([mbit | n])
    elif n < 65536:
        head += bytes([mbit | 126]) + struct.pack(">H", n)
    else:
        head += bytes([mbit | 127]) + struct.pack(">Q", n)
    if not mask:
        return head + payload
    key = key or os.urandom(4)
    return head + key + bytes(b ^ key[i % 4] for i, b in enumerate(payload))


class WebSocketClient:
    def __init__(self, sock, max_message=16 * 1024 * 1024):
        self.sock, self.max_message, self.closed, self._buf = sock, max_message, False, b""

    @classmethod
    def connect(cls, url, timeout=10.0, max_message=16 * 1024 * 1024, connector=None, key_bytes=None):
        """connector(host, port, timeout) -> socket-like with sendall/recv/settimeout/close (injectable)."""
        try:
            u = urlsplit(url)
            host, port = (u.hostname or ""), (u.port or 80)
        except ValueError:
            raise WebSocketError("bad websocket url") from None
        if u.scheme != "ws" or host not in _LOOPBACK:
            raise WebSocketError("only loopback ws:// endpoints are allowed")
        connector = connector or (lambda h, p, t: socket.create_connection((h, p), timeout=t))
        sock = connector(host, port, timeout)
        try:
            sock.settimeout(timeout)
            key = base64.b64encode(key_bytes or os.urandom(16)).decode("ascii")
            path = (u.path or "/") + ("?" + u.query if u.query else "")
            req = ("GET %s HTTP/1.1\r\nHost: %s:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
                   "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n" % (path, host, port, key))
            sock.sendall(req.encode("ascii"))
            raw = b""
            while b"\r\n\r\n" not in raw:
                chunk = sock.recv(4096)
                if not chunk:
                    raise WebSocketError("connection closed during handshake")
                raw += chunk
                if len(raw) > 65536:
                    raise WebSocketError("handshake response too large")
            head, _, rest = raw.partition(b"\r\n\r\n")
            lines = head.decode("latin-1").split("\r\n")
            if len(lines[0].split()) < 2 or lines[0].split()[1] != "101":
                raise WebSocketError("websocket upgrade refused (status %s)" % (lines[0].split()[1:2] or ["?"])[0])
            hdrs = {}
            for ln in lines[1:]:
                k, _, v = ln.partition(":")
                hdrs[k.strip().lower()] = v.strip()
            if hdrs.get("sec-websocket-accept") != accept_key(key):
                raise WebSocketError("bad Sec-WebSocket-Accept")
        except Exception:
            try:
                sock.close()
            except Exception:
                pass
            raise
        c = cls(sock, max_message)
        c._buf = rest
        return c

    # ---- io helpers ----
    def _read(self, n):
        while len(self._buf) < n:
            try:
                chunk = self.sock.recv(65536)
            except socket.timeout:
                raise TimeoutError("websocket read timed out") from None
            except OSError as e:
                self.closed = True
                raise WebSocketError("websocket read failed: %s" % type(e).__name__) from None
            if not chunk:
                self.closed = True
                raise WebSocketError("websocket closed by peer")
            self._buf += chunk
        out, self._buf = self._buf[:n], self._buf[n:]
        return out

    def _send(self, opcode, payload):
        if self.closed:
            raise WebSocketError("websocket is closed")
        try:
            self.sock.sendall(encode_frame(opcode, payload))
        except OSError as e:
            self.closed = True
            raise WebSocketError("websocket write failed: %s" % type(e).__name__) from None

    def send_text(self, text):
        data = text.encode("utf-8")
        if len(data) > self.max_message:
            raise WebSocketError("message too large to send")
        self._send(0x1, data)

    def recv_text(self, timeout=None):
        """Next complete text message. TimeoutError if nothing arrives (clean); a timeout inside a frame closes the socket."""
        if timeout is not None:
            self.sock.settimeout(timeout)
        parts, total, kind = [], 0, None
        while True:
            b0, b1 = self._read(2)           # a timeout here consumes nothing
            try:
                fin, opcode, masked, n = bool(b0 & 0x80), b0 & 0x0F, bool(b1 & 0x80), b1 & 0x7F
                if b0 & 0x70:
                    raise WebSocketError("reserved bits set")
                if n == 126:
                    n = struct.unpack(">H", self._read(2))[0]
                elif n == 127:
                    n = struct.unpack(">Q", self._read(8))[0]
                if n > self.max_message or total + n > self.max_message:
                    self.closed = True
                    raise WebSocketError("incoming message exceeds the size cap")
                key = self._read(4) if masked else None
                payload = self._read(n) if n else b""
            except TimeoutError:
                self.closed = True
                raise WebSocketError("timed out inside a frame") from None
            if key:
                payload = bytes(b ^ key[i % 4] for i, b in enumerate(payload))
            if opcode == 0x9:
                self._send(0xA, payload[:125])
                continue
            if opcode == 0xA:
                continue
            if opcode == 0x8:
                self.closed = True
                raise WebSocketError("websocket closed by peer")
            if opcode in (0x1, 0x2):
                if kind is not None:
                    raise WebSocketError("unexpected new data frame inside a fragmented message")
                kind = opcode
            elif opcode == 0x0:
                if kind is None:
                    raise WebSocketError("continuation without a start frame")
            else:
                raise WebSocketError("unknown opcode")
            parts.append(payload)
            total += len(payload)
            if fin:
                break
        data = b"".join(parts)
        try:
            return data.decode("utf-8")
        except UnicodeDecodeError:
            raise WebSocketError("invalid utf-8 in text message") from None

    def close(self):
        if not self.closed:
            try:
                self.sock.sendall(encode_frame(0x8, b"\x03\xe8"))
            except Exception:
                pass
        self.closed = True
        try:
            self.sock.close()
        except Exception:
            pass
