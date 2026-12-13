import socket
import unittest
from mediator import checked_pin, Denied

class PinTests(unittest.TestCase):
    def test_exact_fixture_pin(self):
        self.assertEqual(checked_pin("172.30.0.2", [(socket.AF_INET,"172.30.0.2")]),"172.30.0.2")
    def test_denied_addresses(self):
        for value in ("127.0.0.1","169.254.169.254","0.0.0.0","224.0.0.1","192.0.2.1",
                      "100.64.0.1","::1","::ffff:172.30.0.2","2001:db8::1","8.8.8.8"):
            with self.subTest(value=value),self.assertRaises(Denied):
                checked_pin(value, [(socket.AF_INET,value)])
    def test_rebinding_and_mixed_answers(self):
        for answers in ([],[(socket.AF_INET,"172.30.0.3")],
                        [(socket.AF_INET,"172.30.0.2"),(socket.AF_INET,"172.30.0.3")],
                        [(socket.AF_INET,"172.30.0.2"),(socket.AF_INET6,"::ffff:172.30.0.2")]):
            with self.subTest(answers=answers),self.assertRaises(Denied):
                checked_pin("172.30.0.2",answers)

# All protocol exercises use memory streams; no socket is created.
import contextlib
import io
import signal
from types import SimpleNamespace
from unittest.mock import Mock, patch
import mediator
from mediator import Handler, Server, fetch, deadline, PATHS, MAX_BYTES


class Timer:
    """Deterministic one-shot interval timer and monotonic clock."""
    def __init__(self):
        self.now = 100.0
        self.end = None
        self.handler = signal.SIG_DFL
        self.period = 0

    def getitimer(self, *_):
        return (max(0, self.end - self.now) if self.end is not None else 0, self.period)

    def setitimer(self, kind, seconds, interval=0):
        self.end = self.now + seconds if seconds else None
        self.period = interval

    def setsignal(self, kind, handler):
        old, self.handler = self.handler, handler
        return old

    def advance(self, seconds):
        self.now += seconds
        if self.end is not None and self.now >= self.end:
            self.end = None
            self.handler(signal.SIGALRM, None)

    @contextlib.contextmanager
    def installed(self):
        with contextlib.ExitStack() as stack:
            stack.enter_context(patch('mediator.time.monotonic', side_effect=lambda: self.now))
            stack.enter_context(patch('mediator.signal.getsignal', side_effect=lambda *_: self.handler))
            stack.enter_context(patch('mediator.signal.signal', side_effect=self.setsignal))
            stack.enter_context(patch('mediator.signal.getitimer', side_effect=self.getitimer))
            stack.enter_context(patch('mediator.signal.setitimer', side_effect=self.setitimer))
            yield self


def memory_handler(raw, server=None, handler_type=Handler):
    handler = object.__new__(handler_type)
    handler.rfile = io.BytesIO(raw)
    handler.wfile = io.BytesIO()
    handler.client_address = ('synthetic', 0)
    handler.server = server or SimpleNamespace(paths=PATHS, fetch=Mock(return_value=b'<p>fixture</p>'))
    return handler


class RequestTests(unittest.TestCase):
    def assert_denied(self, raw):
        handler = memory_handler(raw)
        handler.handle()
        handler.server.fetch.assert_not_called()
        self.assertIn(b' 403 ', handler.wfile.getvalue().split(b'\r\n')[0])
        self.assertTrue(handler.close_connection)

    def test_valid_fixture_requests_and_one_response_only(self):
        for path in PATHS:
            for version in (b'HTTP/1.0', b'HTTP/1.1'):
                raw = b'GET ' + path.encode() + b' ' + version + b'\r\nHost: mediator:8080\r\nAccept-Encoding: identity\r\nConnection: keep-alive\r\n\r\n'
                handler = memory_handler(raw + raw)
                handler.handle()
                handler.server.fetch.assert_called_once_with(path)
                result = handler.wfile.getvalue()
                self.assertIn(b' 200 ', result.split(b'\r\n')[0])
                self.assertIn(b"default-src 'none'", result)
                self.assertIn(b'Cache-Control: no-store', result)

    def test_raw_request_line_is_never_normalized(self):
        targets = (b'//page', b'///page', b'/./page', b'/%70age', b'/page?', b'/page#x',
                   b'http://fixture.invalid:8081/page', b'fixture.invalid:8081', b'/page\x00',
                   b'/page\t', b'/page ', b'/page\\', b'/page\xff')
        lines = [b'GET ' + p + b' HTTP/1.1\r\n' for p in targets]
        lines += [b'GET\t/page HTTP/1.1\r\n', b' GET /page HTTP/1.1\r\n',
                  b'GET /page HTTP/01.1\r\n', b'GET /page HTTP/1.2\r\n',
                  b'GET /page\r\n', b'GET /page HTTP/1.1\n', b'GET /page HTTP/1.1\r\r\n',
                  b'POST /page HTTP/1.1\r\n', b'CONNECT /page HTTP/1.1\r\n']
        for line in lines:
            with self.subTest(line=line):
                self.assert_denied(line + b'Host: mediator:8080\r\n\r\n')

    def test_malformed_headers_cannot_hide_sensitive_fields(self):
        bad = (b'Broken\r\n', b' Host: other\r\n', b'Host : other\r\n',
               b'Authorization : secret\r\n', b': empty\r\n', b'X\x00: x\r\n',
               b'X: bad\x00value\r\n', b'X: bad\x7fvalue\r\n', b'X: \xff\r\n',
               b'X: value\n', b'X: value\r', b'\tcontinued\r\n', b'X: x\r\nX: y\r\n')
        for header in bad:
            with self.subTest(header=header):
                self.assert_denied(b'GET /page HTTP/1.1\r\nHost: mediator:8080\r\n' + header + b'Cookie: hidden\r\n\r\n')
                # Also reject the defect without a forbidden header behind it.
                self.assert_denied(b'GET /page HTTP/1.1\r\nHost: mediator:8080\r\n' + header + b'\r\n')

    def test_sensitive_framing_and_duplicate_headers(self):
        for name in ('Content-Length', 'Transfer-Encoding', 'Upgrade', 'Authorization',
                     'Cookie', 'Proxy-Authorization', 'Range', 'Expect', 'TE', 'Trailer',
                     'Proxy-Connection', 'hOsT'):
            for value in ('', '0', 'chunked'):
                with self.subTest(name=name, value=value):
                    self.assert_denied(('GET /page HTTP/1.1\r\nHost: mediator:8080\r\n' + name + ': ' + value + '\r\n\r\n').encode())
        for headers in (b'', b'Host: wrong\r\n', b'Host: mediator:8080\n',
                        b'Host: mediator:8080\r\nConnection: upgrade\r\n',
                        b'Host: mediator:8080\r\nConnection: close\r\nconnection: close\r\n'):
            self.assert_denied(b'GET /page HTTP/1.1\r\n' + headers + b'\r\n')

    def test_incomplete_or_excessive_headers(self):
        for headers in (b'Host: mediator:8080\r\n', b'Host: mediator:8080',
                        b'Host: mediator:8080\r\nX: ' + b'a' * 65536 + b'\r\n\r\n',
                        b'Host: mediator:8080\r\n' + b''.join(f'X-{n}: x\r\n'.encode() for n in range(100)) + b'\r\n'):
            self.assert_denied(b'GET /page HTTP/1.1\r\n' + headers)


class DeadlineTests(unittest.TestCase):
    def test_nested_budgets_restore_elapsed_outer_and_handler(self):
        timer = Timer()
        with timer.installed():
            with deadline(4):
                timer.advance(1)
                with deadline(1.5):
                    timer.advance(1)
                self.assertAlmostEqual(timer.getitimer()[0], 2)
                with self.assertRaises(TimeoutError):
                    with deadline(10):
                        timer.advance(2.01)
            self.assertIsNone(timer.end)
            self.assertEqual(timer.handler, signal.SIG_DFL)

    def test_shorter_inner_budget_and_exception_cleanup(self):
        timer = Timer()
        with timer.installed():
            with deadline(4):
                with self.assertRaises(TimeoutError):
                    with deadline(1.5):
                        timer.advance(1.51)
                self.assertAlmostEqual(timer.getitimer()[0], 2.49)
            with self.assertRaises(ValueError):
                with deadline(1):
                    raise ValueError()
            self.assertIsNone(timer.end)
            self.assertEqual(timer.handler, signal.SIG_DFL)

    def test_whole_front_request_budget_discards_drip(self):
        timer = Timer()
        handler = memory_handler(b'GET /page HTTP/1.1\r\nHost: mediator:8080\r\n\r\n')
        source = handler.rfile
        class Drip:
            def readline(self, size):
                timer.advance(2.01)
                return source.readline(size)
        handler.rfile = Drip()
        server = object.__new__(Server)
        server.finish_request = Mock(side_effect=lambda *_: handler.handle())
        server.shutdown_request = Mock()
        with timer.installed():
            server.process_request('memory', ('synthetic', 0))
        handler.server.fetch.assert_not_called()
        server.shutdown_request.assert_called_once_with('memory')

    def test_upstream_budget_includes_resolution_connect_headers_body_and_close(self):
        for stage in ('resolve', 'connect', 'request', 'getresponse', 'read', 'close'):
            with self.subTest(stage=stage):
                timer = Timer()
                response = Mock(status=200)
                response.getheaders.return_value = [('Content-Length', '1'), ('Content-Type', 'text/html')]
                response.getheader.side_effect = lambda k: '1' if k == 'Content-Length' else 'text/html'
                response.read.return_value = b'x'
                conn = Mock()
                conn.sock.getpeername.return_value = ('172.30.0.2', 8081)
                conn.getresponse.return_value = response
                target = response if stage == 'read' else conn
                if stage != 'resolve':
                    getattr(target, stage).side_effect = lambda *a, **k: timer.advance(1.51)
                def resolve(_):
                    if stage == 'resolve':
                        timer.advance(1.51)
                    return '172.30.0.2'
                with timer.installed(), patch('mediator.resolve', side_effect=resolve), self.assertRaises(TimeoutError):
                    fetch('/page', '172.30.0.2', connection=lambda _: conn)
                if stage == 'resolve':
                    conn.connect.assert_not_called()
                else:
                    conn.close.assert_called_once()


class ResponseBoundsTests(unittest.TestCase):
    def exercise(self, headers, body=b'x', status=200):
        response = Mock(status=status)
        response.getheaders.return_value = headers
        response.getheader.side_effect = lambda name: next(
            (value for key, value in headers if key.lower() == name.lower()), None)
        response.read.return_value = body
        conn = Mock()
        conn.sock.getpeername.return_value = ('172.30.0.2', 8081)
        conn.getresponse.return_value = response
        self.conn, self.response = conn, response
        with Timer().installed(), patch('mediator.resolve', return_value='172.30.0.2'):
            return fetch('/page', '172.30.0.2', connection=lambda _: conn)

    def test_exact_bound_and_constructed_upstream_headers(self):
        headers = [('Content-Length', str(MAX_BYTES)), ('Content-Type', 'text/html')]
        self.assertEqual(self.exercise(headers, b'x' * MAX_BYTES), b'x' * MAX_BYTES)
        self.response.read.assert_called_once_with(MAX_BYTES + 1)
        self.conn.request.assert_called_once_with('GET', '/page', headers={
            'Host': 'fixture.invalid', 'Connection': 'close', 'Accept': 'text/html'})
        self.conn.close.assert_called_once()

    def test_response_denials_keep_fixed_bounds(self):
        valid = [('Content-Length', '1'), ('Content-Type', 'text/html')]
        cases = [(valid, b'x', 302), (valid, b'', 200), (valid, b'xx', 200),
                 (valid + [('content-length', '1')], b'x', 200),
                 (valid + [('Content-Type', 'text/html')], b'x', 200),
                 ([('Content-Type', 'text/html')], b'x', 200)]
        for length in ('0', str(MAX_BYTES + 1), '-1', '+1', '1, 1', '000001', '１'):
            cases.append(([('Content-Length', length), ('Content-Type', 'text/html')], b'x', 200))
        for name in ('Set-Cookie', 'Location', 'Transfer-Encoding', 'Content-Encoding', 'Upgrade'):
            cases.append((valid + [(name, 'forbidden')], b'x', 200))
        cases.append(([('Content-Length', '1'), ('Content-Type', 'application/json')], b'x', 200))
        for headers, body, status in cases:
            with self.subTest(headers=headers, body=body, status=status):
                with self.assertRaises(Denied):
                    self.exercise(headers, body, status)
                self.conn.close.assert_called_once()

if __name__ == "__main__":
    unittest.main()
