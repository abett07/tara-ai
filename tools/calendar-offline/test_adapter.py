import unittest,json
from dataclasses import replace
from adapter import Adapter,Review,Context,Response,Denied,SCOPE,ENDPOINT,FIELDS

class Fake:
    def __init__(self,response=None,hook=None):
        self.calls=[];self.response=response or Response(200,b'{"items":[]}');self.hook=hook
    def send(self,method,url,params):
        self.calls.append((method,url,params))
        if self.hook:self.hook()
        return self.response
class Cases(unittest.TestCase):
    def setUp(self):
        self.r=Review(1,2,3,4,5,6,"2026-12-14","2026-12-15",100,400,True)
        self.c=Context(1,2,3,4,5,True,False,(SCOPE,),101)
        self.f=Fake();self.a=Adapter(self.f,[self.r])
    def read(self,r=None,c=None):
        return self.a.read(r or self.r,lambda:c or self.c)
    def reject(self,r=None,c=None):
        with self.assertRaises(Denied):self.read(r,c)
        self.assertEqual(self.f.calls,[])
    def test_approved_exact_get(self):
        self.assertEqual(self.read(),[])
        self.assertEqual(self.f.calls,[("GET",ENDPOINT,{"timeMin":"2026-12-14T00:00:00Z","timeMax":"2026-12-15T00:00:00Z","singleEvents":"true","showDeleted":"false","orderBy":"startTime","maxResults":"20","timeZone":"UTC","fields":FIELDS})])
    def test_changed_review_window(self):
        self.reject(replace(self.r,end="2026-12-16"))
    def test_unregistered_review_id(self):
        self.reject(replace(self.r,review_id=99))
    def test_bool_context_owner_not_integer_identity(self):
        self.reject(c=replace(self.c,owner=True))
    def test_bool_review_owner_not_integer_identity(self):
        self.reject(replace(self.r,owner=True))
    def test_fractional_context_clock_rejected(self):
        self.reject(c=replace(self.c,now=101.5))
    def test_float_review_expiry_not_integer_identity(self):
        self.reject(replace(self.r,expires=400.0))
    def test_bool_grant_active_flag_not_integer(self):
        self.reject(c=replace(self.c,active=1))
    def test_response_expired_during_transport(self):
        state=[self.c]
        self.f.hook=lambda:state.__setitem__(0,replace(self.c,now=self.r.expires))
        with self.assertRaises(Denied):self.a.read(self.r,lambda:state[0])
        self.assertEqual(len(self.f.calls),1)
    def test_mixed_all_day_and_timed_event_rejected(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","start":{"date":"2026-12-14"},"end":{"dateTime":"2026-12-14T12:00:00Z"}}]}).encode())
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_utf16_response_rejected(self):
        self.f.response=Response(200,'{"items":[]}'.encode("utf-16"))
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_float_http_status_rejected(self):
        self.f.response=Response(200.0,b'{"items":[]}')
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_surrogate_in_event_title_rejected(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","summary":chr(0xd800),"start":{"date":"2026-12-14"},"end":{"date":"2026-12-15"}}]}).encode())
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_timed_event_positive(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","start":{"dateTime":"2026-12-14T10:00:00+01:00"},"end":{"dateTime":"2026-12-14T11:00:00+01:00"}}]}).encode())
        self.assertEqual(len(self.read()),1)
        self.assertEqual(len(self.f.calls),1)
    def test_clock_rollback_during_response(self):
        state=[self.c]
        self.f.hook=lambda:state.__setitem__(0,replace(self.c,now=100))
        with self.assertRaises(Denied):self.a.read(self.r,lambda:state[0])
        self.assertEqual(len(self.f.calls),1)
    def test_space_separated_datetime_rejected(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","start":{"dateTime":"2026-12-14 10:00:00Z"},"end":{"dateTime":"2026-12-14T11:00:00Z"}}]}).encode())
        with self.assertRaises(Denied):self.read()
    def test_offset_seconds_rejected(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","start":{"dateTime":"2026-12-14T10:00:00+01:00:01"},"end":{"dateTime":"2026-12-14T11:00:00+01:00"}}]}).encode())
        with self.assertRaises(Denied):self.read()
    def test_invalid_response_object_denied(self):
        self.f.response=object()
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_fractional_rfc3339_positive(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","start":{"dateTime":"2026-12-14T10:00:00.123Z"},"end":{"dateTime":"2026-12-14T11:00:00.456Z"}}]}).encode())
        self.assertEqual(len(self.read()),1)
    def test_review_consumed_across_adapter_reopen(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"fixture.sqlite3"
            first=Adapter(self.f,[self.r],ledger_path=path)
            self.assertEqual(first.read(self.r,lambda:self.c),[])
            second=Adapter(self.f,[self.r],ledger_path=path)
            with self.assertRaises(Denied):second.read(self.r,lambda:self.c)
            self.assertEqual(len(self.f.calls),1)
    def test_failed_transport_stays_consumed_on_reopen(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"fixture.sqlite3"
            self.f.response=Response(500,b'{}')
            first=Adapter(self.f,[self.r],ledger_path=path)
            with self.assertRaises(Denied):first.read(self.r,lambda:self.c)
            self.f.response=Response(200,b'{"items":[]}')
            second=Adapter(self.f,[self.r],ledger_path=path)
            with self.assertRaises(Denied):second.read(self.r,lambda:self.c)
            self.assertEqual(len(self.f.calls),1)
    def test_shared_ledger_two_instances_one_dispatch(self):
        import tempfile,concurrent.futures,threading
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"fixture.sqlite3"
            adapters=[Adapter(self.f,[self.r],ledger_path=path) for _ in range(2)]
            start=threading.Barrier(2)
            def attempt(a):
                start.wait(timeout=2)
                try:a.read(self.r,lambda:self.c);return True
                except Denied:return False
            with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
                outcomes=list(pool.map(attempt,adapters))
            self.assertEqual(sorted(outcomes),[False,True])
            self.assertEqual(len(self.f.calls),1)
    def test_unavailable_ledger_fails_closed(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"missing"/"fixture.sqlite3"
            with self.assertRaises(Denied):
                Adapter(self.f,[self.r],ledger_path=path).read(self.r,lambda:self.c)
            self.assertEqual(self.f.calls,[])
    def test_removed_fixture_ledger_denied_before_send(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            path=Path(d)/"fixture.sqlite3"
            a=Adapter(self.f,[self.r],ledger_path=path)
            path.unlink()
            with self.assertRaises(Denied):a.read(self.r,lambda:self.c)
            self.assertEqual(self.f.calls,[])
            self.assertFalse(path.exists())
    def test_symlink_fixture_ledger_denied(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p)
            alias=Path(d)/"alias.sqlite3";alias.symlink_to(p)
            with self.assertRaises(Denied):Adapter(self.f,[self.r],ledger_path=alias)
            self.assertEqual(self.f.calls,[])
    def test_hardlink_fixture_ledger_denied(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p)
            alias=Path(d)/"alias.sqlite3";alias.hardlink_to(p)
            with self.assertRaises(Denied):Adapter(self.f,[self.r],ledger_path=alias)
            self.assertEqual(self.f.calls,[])
    def test_unsafe_existing_ledger_mode_denied(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p)
            p.chmod(0o644)
            with self.assertRaises(Denied):Adapter(self.f,[self.r],ledger_path=p)
            self.assertEqual(self.f.calls,[])
    def test_policy_read_failure_before_dispatch_denied(self):
        def unavailable():raise OSError("fixture policy unavailable")
        with self.assertRaises(Denied):self.a.read(self.r,unavailable)
        self.assertEqual(self.f.calls,[])
    def test_policy_read_failure_after_dispatch_denied_and_consumed(self):
        def current():
            if self.f.calls:raise OSError("fixture policy unavailable")
            return self.c
        with self.assertRaises(Denied):self.a.read(self.r,current)
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_policy_wrong_object_denied(self):
        class ContextAlias:
            def __getattr__(self,name):return getattr(context,name)
        context=self.c
        with self.assertRaises(Denied):self.a.read(self.r,lambda:ContextAlias())
        self.assertEqual(self.f.calls,[])
    def test_explicit_reopen_missing_ledger_denied(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            a=Adapter(self.f,[self.r],ledger_path=p)
            a.read(self.r,lambda:self.c)
            p.unlink()
            with self.assertRaises(Denied):
                Adapter(self.f,[self.r],ledger_path=p,ledger_create=False)
            self.assertFalse(p.exists())
            self.assertEqual(len(self.f.calls),1)
    def test_explicit_reopen_missing_schema_denied(self):
        import tempfile,sqlite3
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p)
            with sqlite3.connect(p) as db:db.execute("DROP TABLE consumed")
            with self.assertRaises(Denied):
                Adapter(self.f,[self.r],ledger_path=p,ledger_create=False)
            self.assertEqual(self.f.calls,[])
    def test_explicit_reopen_retains_consumption(self):
        import tempfile
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p).read(self.r,lambda:self.c)
            a=Adapter(self.f,[self.r],ledger_path=p,ledger_create=False)
            with self.assertRaises(Denied):a.read(self.r,lambda:self.c)
            self.assertEqual(len(self.f.calls),1)
    def test_ledger_delete_trigger_rejected_at_reopen(self):
        import tempfile,sqlite3
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            Adapter(self.f,[self.r],ledger_path=p)
            with sqlite3.connect(p) as db:
                db.execute("CREATE TRIGGER erase AFTER INSERT ON consumed BEGIN DELETE FROM consumed; END")
            with self.assertRaises(Denied):
                Adapter(self.f,[self.r],ledger_path=p,ledger_create=False)
            self.assertEqual(self.f.calls,[])
    def test_ledger_trigger_added_after_open_rejected(self):
        import tempfile,sqlite3
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            a=Adapter(self.f,[self.r],ledger_path=p)
            with sqlite3.connect(p) as db:
                db.execute("CREATE TRIGGER erase AFTER INSERT ON consumed BEGIN DELETE FROM consumed; END")
            with self.assertRaises(Denied):a.read(self.r,lambda:self.c)
            self.assertEqual(self.f.calls,[])
    def test_ledger_schema_dropped_after_open_rejected(self):
        import tempfile,sqlite3
        from pathlib import Path
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"fixture.sqlite3"
            a=Adapter(self.f,[self.r],ledger_path=p)
            with sqlite3.connect(p) as db:db.execute("DROP TABLE consumed")
            with self.assertRaises(Denied):a.read(self.r,lambda:self.c)
            self.assertEqual(self.f.calls,[])
    def test_pre_epoch_review_denied(self):
        r=replace(self.r,start="1969-12-30",end="1969-12-31")
        a=Adapter(self.f,[r])
        with self.assertRaises(Denied):a.read(r,lambda:self.c)
        self.assertEqual(self.f.calls,[])
    def test_cancelled_status_denied(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","status":"cancelled","start":{"date":"2026-12-14"},"end":{"date":"2026-12-15"}}]}).encode())
        with self.assertRaises(Denied):self.read()
    def test_summary_byte_bound(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","summary":"é"*257,"start":{"date":"2026-12-14"},"end":{"date":"2026-12-15"}}]}).encode())
        with self.assertRaises(Denied):self.read()
    def test_confirmed_status_and_boundary_summary(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","status":"confirmed","summary":"é"*256,"start":{"date":"2026-12-14"},"end":{"date":"2026-12-15"}}]}).encode())
        self.assertEqual(len(self.read()),1)
    def test_no_approval(self):self.reject(replace(self.r,approved=False))
    def test_gmail_scope(self):self.reject(c=replace(self.c,scopes=("https://www.googleapis.com/auth/gmail.metadata",)))
    def test_extra_scope(self):self.reject(c=replace(self.c,scopes=(SCOPE,"https://www.googleapis.com/auth/calendar")))
    def test_owner_changed(self):self.reject(c=replace(self.c,owner=2))
    def test_chat_changed(self):self.reject(c=replace(self.c,chat=9))
    def test_grant_changed(self):self.reject(c=replace(self.c,grant=9))
    def test_revision_changed(self):self.reject(c=replace(self.c,revision=9))
    def test_revoked(self):self.reject(c=replace(self.c,active=False))
    def test_pause(self):self.reject(c=replace(self.c,paused=True))
    def test_pause_generation(self):self.reject(c=replace(self.c,pause_revision=6))
    def test_expired(self):self.reject(c=replace(self.c,now=400))
    def test_before_issue(self):self.reject(c=replace(self.c,now=99))
    def test_overlong_window(self):self.reject(replace(self.r,end="2027-01-01"))
    def test_noncanonical_date(self):self.reject(replace(self.r,start="20261214"))
    def test_replay(self):
        self.read()
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_redirect(self):
        self.f.response=Response(302,b'{}',True)
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_next_link(self):
        self.f.response=Response(200,b'{"items":[],"nextLink":"https://example.invalid/"}')
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
    def test_no_auto_pagination(self):
        self.f.response=Response(200,b'{"items":[],"nextPageToken":"token"}')
        self.assertEqual(self.read(),[]);self.assertEqual(len(self.f.calls),1)
    def test_response_bounds(self):
        self.f.response=Response(200,b' '*65537)
        with self.assertRaises(Denied):self.read()
    def test_duplicate_json(self):
        self.f.response=Response(200,b'{"items":[],"items":[]}')
        with self.assertRaises(Denied):self.read()
    def test_revoke_during_response(self):
        state=[self.c]
        self.f.hook=lambda:state.__setitem__(0,replace(self.c,active=False))
        with self.assertRaises(Denied):self.a.read(self.r,lambda:state[0])
        self.assertEqual(len(self.f.calls),1)
    def test_projection(self):
        self.f.response=Response(200,json.dumps({"items":[{"id":"a","summary":"meeting","start":{"date":"2026-12-14"},"end":{"date":"2026-12-15"}}]}).encode())
        self.assertEqual(self.read()[0]["summary"],"meeting")
    def test_private_field(self):
        self.f.response=Response(200,b'{"items":[{"id":"a","description":"private"}]}')
        with self.assertRaises(Denied):self.read()
    def test_too_many_events(self):
        self.f.response=Response(200,json.dumps({"items":[{}]*21}).encode())
        with self.assertRaises(Denied):self.read()
    def test_retry_after_transport_failure(self):
        self.f.response=Response(500,b'{}')
        with self.assertRaises(Denied):self.read()
        self.f.response=Response(200,b'{"items":[]}')
        with self.assertRaises(Denied):self.read()
        self.assertEqual(len(self.f.calls),1)
if __name__=="__main__":unittest.main()
