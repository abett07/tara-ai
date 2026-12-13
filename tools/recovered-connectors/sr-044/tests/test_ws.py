import unittest

from tara_browser.errors import WebSocketError
from tara_browser.ws import WebSocketClient, accept_key, encode_frame

from .helpers import FakeSock, handshake_server


def server_text(text, fin=True, op=1):
    return encode_frame(op, text.encode(), mask=False, fin=fin)


def client(incoming=b"", **kw):
    s = FakeSock(incoming)
    return WebSocketClient(s, **kw), s


class TestFrames(unittest.TestCase):
    def test_accept_key_rfc_vector(self):
        self.assertEqual(accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=")

    def test_client_frames_are_masked(self):
        c, s = client()
        c.send_text("hello")
        self.assertEqual(s.sent[0], 0x81)
        self.assertTrue(s.sent[1] & 0x80)
        self.assertNotIn(b"hello", bytes(s.sent))

    def test_roundtrip_masked_decode(self):
        c, _ = client(encode_frame(1, "h\u00e9llo".encode(), mask=True))
        self.assertEqual(c.recv_text(1), "h\u00e9llo")

    def test_medium_and_large_lengths(self):
        for n in (200, 70000):
            c, _ = client(server_text("x" * n))
            self.assertEqual(len(c.recv_text(1)), n)

    def test_ping_answered_with_pong_then_text(self):
        c, s = client(encode_frame(9, b"abc", mask=False) + server_text("ok"))
        self.assertEqual(c.recv_text(1), "ok")
        self.assertEqual(s.sent[0], 0x8A)

    def test_fragmented_message(self):
        c, _ = client(server_text("hel", fin=False) + encode_frame(0, b"lo", mask=False))
        self.assertEqual(c.recv_text(1), "hello")

    def test_size_cap(self):
        c = WebSocketClient(FakeSock(server_text("x" * 70000)), max_message=65536)
        with self.assertRaises(WebSocketError):
            c.recv_text(1)
        self.assertTrue(c.closed)

    def test_close_frame(self):
        c, _ = client(encode_frame(8, b"", mask=False))
        with self.assertRaises(WebSocketError):
            c.recv_text(1)
        with self.assertRaises(WebSocketError):
            c.send_text("x")

    def test_timeout_is_clean_and_retryable(self):
        c, s = client()
        with self.assertRaises(TimeoutError):
            c.recv_text(0.1)
        s.inbuf += server_text("late")
        self.assertEqual(c.recv_text(1), "late")

    def test_timeout_inside_frame_closes(self):
        c, _ = client(server_text("abcdef")[:4])
        with self.assertRaises(WebSocketError):
            c.recv_text(0.1)
        self.assertTrue(c.closed)

    def test_peer_eof(self):
        s = FakeSock(eof=True)
        with self.assertRaises(WebSocketError):
            WebSocketClient(s).recv_text(1)

    def test_bad_frames(self):
        for raw in (bytes([0xC1, 0]), bytes([0x80, 0]), encode_frame(3, b"", mask=False), server_text("a", fin=False) + server_text("b")):
            with self.assertRaises(WebSocketError):
                client(raw)[0].recv_text(1)

    def test_invalid_utf8(self):
        with self.assertRaises(WebSocketError):
            client(encode_frame(1, b"\xff\xfe", mask=False))[0].recv_text(1)


class TestConnect(unittest.TestCase):
    def _connect(self, url="ws://127.0.0.1:9222/devtools/browser/abc", **hs):
        socks = []

        def connector(h, p, t):
            s = FakeSock(on_send=handshake_server(**hs))
            socks.append((s, h, p))
            return s
        c = WebSocketClient.connect(url, timeout=3, connector=connector, key_bytes=b"0123456789abcdef")
        return c, socks[0]

    def test_handshake_ok(self):
        c, (s, h, p) = self._connect()
        self.assertEqual((h, p), ("127.0.0.1", 9222))
        req = bytes(s.sent).decode()
        self.assertIn("GET /devtools/browser/abc HTTP/1.1", req)
        self.assertIn("Sec-WebSocket-Version: 13", req)
        self.assertNotIn("Origin", req)
        c.send_text("hi")

    def test_non_loopback_and_wss_refused(self):
        for u in ("ws://10.0.0.5:9222/x", "ws://example.com:9222/x", "wss://127.0.0.1:9222/x", "http://127.0.0.1/x"):
            with self.assertRaises(WebSocketError):
                WebSocketClient.connect(u, connector=lambda *a: FakeSock())

    def test_upgrade_refused(self):
        with self.assertRaises(WebSocketError) as cm:
            self._connect(status="403 Forbidden")
        self.assertIn("403", str(cm.exception))

    def test_bad_accept_closes_socket(self):
        s = FakeSock(on_send=handshake_server(bad_accept=True))
        with self.assertRaises(WebSocketError):
            WebSocketClient.connect("ws://localhost:1/x", connector=lambda *a: s)
        self.assertTrue(s.closed)

    def test_leftover_bytes_after_handshake_kept(self):
        s = FakeSock()
        inner = handshake_server()

        def on_send(sock, data):
            inner(sock, data)
            sock.inbuf += server_text("early")
        s.on_send = on_send
        c = WebSocketClient.connect("ws://[::1]:5/x", connector=lambda *a: s)
        self.assertEqual(c.recv_text(1), "early")


if __name__ == "__main__":
    unittest.main()
