import pathlib
import tempfile
import time
import unittest
from unittest.mock import patch
from mediator import Denied
from tls_mediator import Lease, deadline, TLSServer, TLSHandler
from test_mediator import Timer, memory_handler
from unittest.mock import Mock
from mediator import PATHS, Server

class LeaseTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.addCleanup(self.dir.cleanup)
        self.path = pathlib.Path(self.dir.name)/"grant"
        self.gen = "a"*32
        self.expiry = int(time.time())+120
        self.write()
    def write(self, generation=None, expiry=None):
        self.path.write_text(f"{generation or self.gen} {expiry if expiry is not None else self.expiry}\n")
        self.path.chmod(0o600)
    def test_removal_latches_even_if_restored(self):
        lease = Lease(self.path,self.gen)
        self.path.unlink()
        with self.assertRaises(Denied): lease.check()
        self.write()
        with self.assertRaises(Denied): lease.check()
    def test_wrong_generation_or_expiry(self):
        for generation, expiry in (("b"*32,self.expiry),(self.gen,int(time.time())-1),(self.gen,int(time.time())+600)):
            self.write(generation,expiry)
            with self.assertRaises(Denied): Lease(self.path,self.gen)
    def test_mutation_and_unsafe_file_latch(self):
        lease = Lease(self.path,self.gen)
        self.write(expiry=self.expiry+1)
        with self.assertRaises(Denied): lease.check()
        self.write()
        with self.assertRaises(Denied): lease.check()
        self.path.chmod(0o666)
        with self.assertRaises(Denied): Lease(self.path,self.gen)
        self.path.unlink()
        self.path.symlink_to("/dev/null")
        with self.assertRaises(Denied): Lease(self.path,self.gen)
    def test_monotonic_expiry(self):
        lease=Lease(self.path,self.gen)
        with patch("tls_mediator.time.monotonic",return_value=lease.monotonic_expiry+1):
            with self.assertRaises(Denied): lease.check()
    def test_revocation_during_fetch_discards_response(self):
        server=object.__new__(TLSServer)
        server.lease=Lease(self.path,self.gen)
        server.pin="172.30.0.2"
        def revoke(*args,**kwargs):
            self.path.unlink()
            return b"synthetic result"
        with patch("tls_mediator.fetch",side_effect=revoke),self.assertRaises(Denied):
            server.fetch("/page")
        self.assertTrue(server.lease.revoked)
    def test_wall_deadline_and_nesting(self):
        timer = Timer()
        with timer.installed():
            with self.assertRaises(TimeoutError):
                with deadline(.1):
                    with deadline(1):
                        timer.advance(.11)
            self.assertIsNone(timer.end)
            with deadline(.5): pass

    def test_tls_uses_shared_request_deadline(self):
        self.assertIs(TLSServer.process_request, Server.process_request)

    def test_malformed_tls_request_does_not_check_lease_or_fetch(self):
        server = Mock(paths=PATHS | {"/slow", "/short"})
        handler = memory_handler(b"GET //page HTTP/1.1\r\nHost: mediator:8080\r\n\r\n",
                                 server, TLSHandler)
        handler.handle()
        server.fetch.assert_not_called()
        server.lease.check.assert_not_called()

    def test_expired_lease_denies_before_fetch(self):
        server = object.__new__(TLSServer)
        server.lease = Lease(self.path, self.gen)
        self.path.unlink()
        server.fetch = Mock()
        handler = memory_handler(b"GET /page HTTP/1.1\r\nHost: mediator:8080\r\n\r\n",
                                 server, TLSHandler)
        handler.handle()
        server.fetch.assert_not_called()
        self.assertIn(b" 403 ", handler.wfile.getvalue().split(b"\r\n")[0])

    def test_post_fetch_revocation_never_emits_body(self):
        server = object.__new__(TLSServer)
        server.pin = "172.30.0.2"
        server.lease = Lease(self.path, self.gen)
        def revoke(*args, **kwargs):
            self.path.unlink()
            return b"never emit this body"
        handler = memory_handler(b"GET /slow HTTP/1.1\r\nHost: mediator:8080\r\n\r\n",
                                 server, TLSHandler)
        with patch("tls_mediator.fetch", side_effect=revoke):
            handler.handle()
        self.assertIn(b" 502 ", handler.wfile.getvalue().split(b"\r\n")[0])
        self.assertNotIn(b"never emit this body", handler.wfile.getvalue())

if __name__=="__main__":
    unittest.main()
