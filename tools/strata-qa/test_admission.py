import unittest
from dataclasses import replace
from types import SimpleNamespace
from admission import admit, Denied

def fixture():
    from admission import Review, Observed
    r=Review("0.1.79", "a"*64, "b"*64, 11489329152,
             "http://127.0.0.1:18094/v1", "qwen4-35b-a3b-compact", 6000000, 5120)
    o=Observed("0.1.79","a"*64,"b"*64,11489329152,
               "http://127.0.0.1:18094/v1","qwen4-35b-a3b-compact",12000000,6141,4096,4194300,500000,False,True)
    return r,o

class Cases(unittest.TestCase):
    def test_exact_fixture(self):
        r,o=fixture()
        self.assertEqual(admit(r,o),"SCOPED_FIXTURE_ADMISSION_ONLY")
    def test_wrong_engine(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,version="0.1.77"))
    def test_engine_digest(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,engine_sha="c"*64))
    def test_model_digest(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,model_sha="c"*64))
    def test_missing_model(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,model_bytes=0))
    def test_wrong_route(self):
        r,o=fixture()
        for url in ("http://localhost:18094/v1","http://127.0.0.1:20128/v1","https://example.invalid/v1"):
            with self.assertRaises(Denied):admit(r,replace(o,endpoint=url))
    def test_wrong_model(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,model="auto:free"))
    def test_guard_exact_threshold(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,swap_free=419430))
    def test_low_ram(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,mem_available=5999999))
    def test_gpu_budget(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,gpu_requested=5121))
    def test_listener_already_present(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,listener_present=True))
    def test_slot_missing(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,fixture_slot=False))
    def test_bool_alias(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(r,replace(o,gpu_requested=True))
    def test_no_approved_digest(self):
        r,o=fixture()
        with self.assertRaises(Denied):admit(replace(r,engine_sha=""),replace(o,engine_sha=""))
    def test_review_cannot_authorize_other_route(self):
        r,o=fixture();url="http://127.0.0.1:20128/v1"
        with self.assertRaises(Denied):admit(replace(r,endpoint=url),replace(o,endpoint=url))
