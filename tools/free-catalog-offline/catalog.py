"""Offline policy fixture; never enables a provider or makes a request."""
import hashlib
import json

class Denied(Exception):
    pass

def _unique(pairs):
    d={}
    for k,v in pairs:
        if k in d:
            raise Denied("duplicate key")
        d[k]=v
    return d

def admit(raw, expected_digest, now, approved_routes, privacy_ack):
    """Return a scoped fixture result only. All inputs are synthetic."""
    if type(raw) is not bytes or not 0<len(raw)<=65536:
        raise Denied("catalog size")
    if type(now) is not int or now<0 or privacy_ack is not True:
        raise Denied("fixture context")
    if type(expected_digest) is not str or hashlib.sha256(raw).hexdigest()!=expected_digest:
        raise Denied("catalog digest")
    try:
        obj=json.loads(raw.decode("utf-8"),object_pairs_hook=_unique)
    except (ValueError,UnicodeError) as e:
        raise Denied("invalid catalog") from e
    if type(obj) is not dict or set(obj)!={"issued","expires","routes","fallback"}:
        raise Denied("catalog schema")
    a,b=obj["issued"],obj["expires"]
    if type(a) is not int or type(b) is not int or not 0<=a<=now<b or b-a>300:
        raise Denied("catalog expiry")
    if obj["fallback"] is not False or type(obj["routes"]) is not list or not 1<=len(obj["routes"])<=32:
        raise Denied("fallback or route list")
    if type(approved_routes) is not tuple or not approved_routes or any(type(x) is not str or not x for x in approved_routes) or len(set(approved_routes))!=len(approved_routes):
        raise Denied("reviewed routes")
    ids=[]
    for r in obj["routes"]:
        if type(r) is not dict or set(r)!={"id","input_cost","output_cost","request_cost","other_cost","privacy_reviewed"}:
            raise Denied("route schema")
        ident=r["id"]
        if type(ident) is not str or ident not in approved_routes or ident in ids:
            raise Denied("unreviewed route")
        if any(type(r[k]) is not int or r[k]!=0 for k in ("input_cost","output_cost","request_cost","other_cost")):
            raise Denied("unknown or nonzero price")
        if r["privacy_reviewed"] is not True:
            raise Denied("privacy")
        ids.append(ident)
    if tuple(ids)!=approved_routes:
        raise Denied("changed route list")
    return "SCOPED_CATALOG_FIXTURE_ONLY"
