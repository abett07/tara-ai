//! Standalone native-facing admission seam, deliberately not wired into the app.
//! No OAuth, HTTP implementation, credentials, trusted clock or durable authority.
use std::collections::BTreeSet;
const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.readonly";
const ENDPOINT: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
const FIELDS: &str = "timeZone,nextPageToken,items(id,status,summary,start(date,dateTime,timeZone),end(date,dateTime,timeZone))";
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    owner: u64, chat: u64, grant: u64, revision: u64, pause_revision: u64,
    id: u64, from: String, until: String, issued: u64, expires: u64, approved: bool,
}
#[derive(Clone, Debug)]
struct Context {
    owner: u64, chat: u64, grant: u64, revision: u64, pause_revision: u64,
    now: u64, active: bool, paused: bool, scopes: Vec<String>,
}
#[derive(Debug, PartialEq, Eq)]
struct Request { method: &'static str, endpoint: &'static str, params: Vec<(&'static str, String)> }
#[derive(Debug)]
struct Response { status: u16, redirected: bool, body: Vec<u8> }
#[derive(Debug, PartialEq, Eq)]
enum Denied { Admission, Consumed, Response }
struct Adapter { registered: Review, consumed: BTreeSet<(u64,u64,u64)> }
impl Adapter {
    fn new(registered: Review) -> Self { Self { registered, consumed: BTreeSet::new() } }
    fn read(&mut self, proposed: &Review, current: impl FnMut() -> Context,
            transport: impl FnMut(Request) -> Result<Response, Denied>) -> Result<Vec<u8>, Denied> {
        let _ = (&self.registered, &self.consumed, proposed, current, transport);
        Err(Denied::Admission)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    fn review() -> Review { Review { owner:1, chat:2, grant:3, revision:4, pause_revision:5,
        id:6, from:"2026-12-14".into(), until:"2026-12-15".into(), issued:100, expires:400, approved:true } }
    fn context() -> Context { Context { owner:1, chat:2, grant:3, revision:4, pause_revision:5,
        now:101, active:true, paused:false, scopes:vec![SCOPE.into()] } }
    fn response() -> Response { Response {status:200, redirected:false, body:b"{} ".to_vec()} }
    fn reject(r: Review, c: Context) {
        let mut a=Adapter::new(review()); let calls=Cell::new(0);
        assert_eq!(a.read(&r,||c.clone(),|_|{calls.set(calls.get()+1);Ok(response())}),Err(Denied::Admission));
        assert_eq!(calls.get(),0);
    }
    #[test] fn exact_approved_get() {
        let r=review();let mut a=Adapter::new(r.clone());let mut requests=Vec::new();
        assert_eq!(a.read(&r,context,|q|{requests.push(q);Ok(response())}),Ok(b"{} ".to_vec()));
        assert_eq!(requests,vec![Request{method:"GET",endpoint:ENDPOINT,params:vec![
            ("timeMin","2026-12-14T00:00:00Z".into()),("timeMax","2026-12-15T00:00:00Z".into()),
            ("singleEvents","true".into()),("showDeleted","false".into()),("orderBy","startTime".into()),
            ("maxResults","20".into()),("timeZone","UTC".into()),("fields",FIELDS.into())]}]);
    }
    #[test] fn gmail_scope_denied() {let mut c=context();c.scopes=vec!["https://www.googleapis.com/auth/gmail.metadata".into()];reject(review(),c);}
    #[test] fn extra_scope_denied() {let mut c=context();c.scopes.push("https://www.googleapis.com/auth/calendar".into());reject(review(),c);}
    #[test] fn changed_window_denied() {let mut r=review();r.until="2026-12-16".into();reject(r,context());}
    #[test] fn changed_chat_denied() {let mut c=context();c.chat=9;reject(review(),c);}
    #[test] fn revoked_or_paused_denied() {let mut c=context();c.active=false;reject(review(),c);let mut c=context();c.paused=true;reject(review(),c);}
    #[test] fn expired_denied() {let mut c=context();c.now=400;reject(review(),c);}
    #[test] fn pause_revision_denied() {let mut c=context();c.pause_revision=6;reject(review(),c);}
    #[test] fn invalid_registered_window_denied() {
        for (from,until) in [("2026-02-30","2026-03-01"),("2026-12-01","2026-12-16"),("2026-12-15","2026-12-14")] {
            let mut r=review();r.from=from.into();r.until=until.into();let mut a=Adapter::new(r.clone());
            assert_eq!(a.read(&r,context,|_|panic!("invalid window dispatched")),Err(Denied::Admission));
        }
    }
    #[test] fn replay_denied() {let r=review();let mut a=Adapter::new(r.clone());assert!(a.read(&r,context,|_|Ok(response())).is_ok());assert_eq!(a.read(&r,context,|_|panic!("replayed")),Err(Denied::Consumed));}
    #[test] fn failure_consumes_review() {let r=review();let mut a=Adapter::new(r.clone());assert_eq!(a.read(&r,context,|_|Err(Denied::Response)),Err(Denied::Response));assert_eq!(a.read(&r,context,|_|panic!("replayed failed response")),Err(Denied::Consumed));}
    #[test] fn redirect_and_oversize_denied() {
        for reply in [Response{status:200,redirected:true,body:vec![]},Response{status:200,redirected:false,body:vec![0;65537]}]{
            let r=review();let mut a=Adapter::new(r.clone());let mut reply=Some(reply);
            assert_eq!(a.read(&r,context,|_|Ok(reply.take().unwrap())),Err(Denied::Response));
        }
    }
    #[test] fn changed_context_after_send_denied() {
        let r=review();let mut a=Adapter::new(r.clone());let called=Cell::new(false);
        assert_eq!(a.read(&r,||{let mut c=context();if called.get(){c.active=false;}c},|_|{called.set(true);Ok(response())}),Err(Denied::Response));
        assert!(called.get());
    }
    #[test] fn clock_rollback_denied() {
        let r=review();let mut a=Adapter::new(r.clone());let called=Cell::new(false);
        assert_eq!(a.read(&r,||{let mut c=context();if called.get(){c.now=100;}c},|_|{called.set(true);Ok(response())}),Err(Denied::Response));
    }
}
