import pathlib
import tempfile
import time
import unittest
from unittest.mock import patch
from mediator import Denied
from tls_mediator import Lease, deadline, TLSServer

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
        before=time.monotonic()
        with self.assertRaises(TimeoutError):
            with deadline(.1):
                with deadline(1):
                    time.sleep(.5)
        self.assertLess(time.monotonic()-before,.5)
        with deadline(.5): pass

if __name__=="__main__":
    unittest.main()
