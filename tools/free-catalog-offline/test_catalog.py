import hashlib,json,unittest
from catalog import admit,Denied
def base():
    return {"issued":100,"expires":200,"fallback":False,"routes":[{"id":"fixture-free-a","input_cost":0,"output_cost":0,"request_cost":0,"other_cost":0,"privacy_reviewed":True}]}
def call(obj,**kw):
    raw=json.dumps(obj).encode()
    return admit(raw,kw.get("digest",hashlib.sha256(raw).hexdigest()),kw.get("now",150),kw.get("routes",("fixture-free-a",)),kw.get("privacy",True))
class Cases(unittest.TestCase):
    def test_positive_scoped(self):self.assertEqual(call(base()),"SCOPED_CATALOG_FIXTURE_ONLY")
    def test_paid_suffix_is_not_proof(self):
        a=base();a["routes"][0]["id"]="other:free"
        with self.assertRaises(Denied):call(a)
    def test_nonzero(self):
        for k in ("input_cost","output_cost","request_cost","other_cost"):
            a=base();a["routes"][0][k]=1
            with self.assertRaises(Denied):call(a)
    def test_unknown_price(self):
        for value in (None,"0",False,0.0):
            a=base();a["routes"][0]["input_cost"]=value
            with self.assertRaises(Denied):call(a)
    def test_missing_price(self):
        a=base();del a["routes"][0]["other_cost"]
        with self.assertRaises(Denied):call(a)
    def test_fallback(self):
        a=base();a["fallback"]=True
        with self.assertRaises(Denied):call(a)
    def test_expired(self):
        with self.assertRaises(Denied):call(base(),now=200)
    def test_changed_digest(self):
        with self.assertRaises(Denied):call(base(),digest="0"*64)
    def test_privacy(self):
        with self.assertRaises(Denied):call(base(),privacy=False)
    def test_route_privacy(self):
        a=base();a["routes"][0]["privacy_reviewed"]=False
        with self.assertRaises(Denied):call(a)
    def test_duplicate_route(self):
        a=base();a["routes"]*=2
        with self.assertRaises(Denied):call(a)
    def test_duplicate_json_key(self):
        raw=b'{"issued":100,"issued":101}'
        with self.assertRaises(Denied):admit(raw,hashlib.sha256(raw).hexdigest(),150,("fixture-free-a",),True)
    def test_unreviewed_fallback_field(self):
        a=base();a["routes"][0]["next"]="paid"
        with self.assertRaises(Denied):call(a)
    def test_missing_reviewed_route(self):
        with self.assertRaises(Denied):call(base(),routes=("fixture-free-a","fixture-free-b"))
    def test_catalog_lifetime(self):
        a=base();a["expires"]=401
        with self.assertRaises(Denied):call(a)
if __name__=="__main__":unittest.main(verbosity=2)
