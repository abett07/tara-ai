//! Explicit foreground owner-only synthetic session preview. No MCP capability,
//! arbitrary URLs, host desktop access, website credentials or durable screenshot history.
use crate::desktop_frame_meta::{FrameMeta, validate_frame};
use crate::desktop_session_status::{SessionStatus, can_transition};
use base64::Engine;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Start,
    Article,
}
impl Page {
    pub fn target(self) -> &'static str {
        match self {
            Self::Start => "synthetic:start",
            Self::Article => "synthetic:article",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Start => "Synthetic start",
            Self::Article => "Synthetic article",
        }
    }
}
#[derive(Clone, Copy)]
pub enum Control {
    Takeover,
    Release,
    Click,
    Observe,
    Navigate(Page),
}
pub enum Event {
    State(SessionStatus),
    Observation(Box<crate::browser_agent::Observation>),
    Error(&'static str),
}
pub struct Viewer {
    pub bot: i64,
    pub state: SessionStatus,
    pub frame: Option<(u64, rune::Pixels)>,
    pub observation: Option<crate::browser_agent::Observation>,
    events: Receiver<Event>,
    frames: Receiver<(u64, Vec<u8>)>,
    commands: SyncSender<Control>,
    stop: Arc<AtomicBool>,
    pub waiting: bool,
}
impl Drop for Viewer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
async fn request(client: &reqwest::Client, key: &str, body: Value) -> Result<Value, ()> {
    let id = crate::native_session_auth::nonce()?;
    let action = body["action"].as_str().ok_or(())?.to_owned();
    let agent = body["agent"].as_i64().ok_or(())?;
    let mut r = client
        .post("http://127.0.0.1:8767/session")
        .bearer_auth(key)
        .header("x-tara-request-id", &id)
        .header(reqwest::header::CONNECTION, "close")
        .json(&body)
        .send()
        .await
        .map_err(|_| ())?;
    if !r.status().is_success() || r.content_length().is_some_and(|n| n > 140 * 1024) {
        return Err(());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = r.chunk().await.map_err(|_| ())? {
        if bytes.len().saturating_add(chunk.len()) > 140 * 1024 {
            return Err(());
        }
        bytes.extend_from_slice(&chunk);
    }
    let result: Value = serde_json::from_slice(&bytes).map_err(|_| ())?;
    verify_receipt(&result, &id, &action, agent)?;
    Ok(result)
}
pub(crate) fn parse_observation(value: &Value) -> Result<crate::browser_agent::Observation, ()> {
    let observation = crate::browser_agent::Observation {
        url: value["url"].as_str().ok_or(())?.to_owned(),
        title: value["title"].as_str().ok_or(())?.to_owned(),
        text: value["text"].as_str().ok_or(())?.to_owned(),
        links: value["links"]
            .as_array()
            .ok_or(())?
            .iter()
            .map(|v| v.as_str().map(str::to_owned).ok_or(()))
            .collect::<Result<Vec<_>, _>>()?,
        observed_at: value["observed_at"].as_u64().ok_or(())?,
        document_revision: value["document_revision"].as_u64().ok_or(())?,
        digest: value["digest"].as_str().ok_or(())?.to_owned(),
    };
    observation.verify().map_err(|_| ())?;
    Ok(observation)
}
pub(crate) fn verify_receipt(
    result: &Value,
    request_id: &str,
    action: &str,
    agent: i64,
) -> Result<(), ()> {
    let receipt = &result["receipt"];
    let hex = |v: &str| {
        v.len() == 32
            && v.bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    };
    if receipt["request"] != request_id
        || receipt["action"] != action
        || receipt["agent"] != agent
        || receipt["status"] != "completed"
        || receipt["fixture_only"] != true
        || !receipt["id"].as_str().is_some_and(hex)
    {
        return Err(());
    }
    Ok(())
}
fn decode(value: &Value, previous: Option<u64>) -> Result<(u64, Vec<u8>), ()> {
    let seq = value["frame"].as_u64().ok_or(())?;
    let encoded = value["png"].as_str().ok_or(())?;
    if encoded.len() > 132 * 1024 {
        return Err(());
    }
    let raw = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|_| ())?;
    if raw.len() > 96 * 1024 {
        return Err(());
    }
    let mut r = image::ImageReader::with_format(std::io::Cursor::new(raw), image::ImageFormat::Png);
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(640);
    limits.max_image_height = Some(360);
    limits.max_alloc = Some(4 * 1024 * 1024);
    r.limits(limits);
    let im = r.decode().map_err(|_| ())?.to_rgba8();
    if im.dimensions() != (640, 360) {
        return Err(());
    }
    let bytes = im.into_raw();
    validate_frame(
        FrameMeta {
            width: 640,
            height: 360,
            rgba_bytes: bytes.len(),
            sequence: seq,
        },
        previous,
    )
    .map_err(|_| ())?;
    Ok((seq, bytes))
}
impl Viewer {
    pub fn start(bot: i64, wake: Option<rune::Waker>) -> Result<Self, String> {
        if bot < 0 {
            return Err("Invalid agent.".into());
        }
        let path = std::env::var_os("TARA_NATIVE_AUTH_FILE")
            .ok_or("Configure a dedicated native viewer credential first.")?;
        let key = crate::native_session_auth::load(std::path::Path::new(&path))
            .map_err(|_| "Private native viewer credential is unavailable.")?;
        // One outstanding reviewed control at a time, plus start/close.
        // Unlike replaceable frames, custody acknowledgments cannot be dropped.
        let (event_tx, events) = mpsc::channel();
        let (frame_tx, frames) = mpsc::sync_channel(1);
        let (commands, cmd_rx) = mpsc::sync_channel(1);
        let stop = Arc::new(AtomicBool::new(false));
        let worker_stop = stop.clone();
        std::thread::Builder::new().name("tara-fixture-viewer".into()).spawn(move||{
            let publish=|e|{if event_tx.send(e).is_ok(){if let Some(w)=&wake{w();}}};
            let result=(||->Result<(),()>{
                let rt=tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_|())?;
                rt.block_on(async{
                    let client=reqwest::Client::builder().no_proxy().redirect(reqwest::redirect::Policy::none()).timeout(Duration::from_secs(8)).connect_timeout(Duration::from_secs(2)).build().map_err(|_|())?;
                    let started=request(&client,&key,json!({"action":"start","agent":bot})).await?;
                    let handle=started["handle"].as_str().filter(|v|v.len()==64&&v.bytes().all(|b|b.is_ascii_hexdigit()&&!b.is_ascii_uppercase())).ok_or(())?;
                    let mut human=false;let mut previous=None;
                    publish(Event::State(SessionStatus::ReadOnly));
                    let result=async{
                        while !worker_stop.load(Ordering::Acquire){
                            match cmd_rx.try_recv(){
                                Ok(command)=>{
                                    match command {
                                        Control::Observe => {
                                            let v=request(&client,&key,json!({"action":"observe","agent":bot,"handle":handle,"actor":if human{"human"}else{"agent"}})).await?;
                                            publish(Event::Observation(Box::new(parse_observation(&v)?)));
                                        }
                                        Control::Navigate(page) => {
                                            let v=request(&client,&key,json!({"action":"navigate","agent":bot,"handle":handle,"target":page.target(),"actor":if human{"human"}else{"agent"}})).await?;
                                            if v["target"]!=page.target(){return Err(());}
                                            let v=request(&client,&key,json!({"action":"observe","agent":bot,"handle":handle,"actor":if human{"human"}else{"agent"}})).await?;
                                            publish(Event::Observation(Box::new(parse_observation(&v)?)));
                                        }
                                        _ => {
                                            let action=match (command,human){(Control::Takeover,false)=>"takeover",(Control::Release,true)=>"release",(Control::Click,true)=>"click",_=>return Err(())};
                                            let v=request(&client,&key,json!({"action":action,"agent":bot,"handle":handle})).await?;
                                            if v["ok"]!=true{return Err(());}
                                            if action=="takeover"{human=true;}else if action=="release"{human=false;}
                                            publish(Event::State(if human{SessionStatus::HumanControl}else{SessionStatus::ReadOnly}));
                                        }
                                    }
                                }
                                Err(mpsc::TryRecvError::Disconnected)=>break,
                                Err(mpsc::TryRecvError::Empty)=>{}
                            }
                            if worker_stop.load(Ordering::Acquire){break;}
                            let v=request(&client,&key,json!({"action":"capture","agent":bot,"handle":handle,"actor":if human{"human"}else{"agent"}})).await?;
                            let (seq,bytes)=decode(&v,previous)?;
                            previous=Some(seq);let _=frame_tx.try_send((seq,bytes));if let Some(w)=&wake{w();}
                            tokio::time::sleep(Duration::from_millis(500)).await;
                        }
                        Ok(())
                    }.await;
                    let closed=request(&client,&key,json!({"action":"close","agent":bot,"handle":handle})).await.is_ok_and(|v|v["ok"]==true);
                    if result.is_err()||!closed{return Err(());}
                    Ok(())
                })
            })();
            if result.is_err(){publish(Event::Error("Session stopped or outcome uncertain. No automatic reconnect; the local worker attempts expiry cleanup."));}
            else{publish(Event::State(SessionStatus::Closed));}
        }).map_err(|_|"Could not start fixture viewer.")?;
        Ok(Self {
            bot,
            state: SessionStatus::Connecting,
            frame: None,
            observation: None,
            events,
            frames,
            commands,
            stop,
            waiting: false,
        })
    }
    pub fn control(&mut self, action: Control) -> bool {
        if self.waiting || self.stop.load(Ordering::Acquire) {
            return false;
        }
        let target = match (self.state, action) {
            (SessionStatus::ReadOnly, Control::Takeover) => SessionStatus::TakeoverRequested,
            (SessionStatus::HumanControl, Control::Release) => SessionStatus::ReadOnly,
            (SessionStatus::HumanControl, Control::Click) => SessionStatus::HumanControl,
            (SessionStatus::ReadOnly, Control::Observe) => SessionStatus::ReadOnly,
            (SessionStatus::ReadOnly, Control::Navigate(_)) => SessionStatus::ReadOnly,
            _ => return false,
        };
        if !can_transition(self.state, target, true) || self.commands.try_send(action).is_err() {
            return false;
        }
        if matches!(action, Control::Takeover) {
            self.state = target;
        }
        self.waiting = true;
        true
    }
    #[cfg(test)]
    pub fn request_close(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
    pub fn poll(&mut self) -> (bool, Option<&'static str>) {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(Event::State(s)) => {
                    if can_transition(self.state, s, true) {
                        self.state = s;
                        if matches!(s, SessionStatus::Closed | SessionStatus::Unknown) {
                            self.frame = None;
                        }
                        self.waiting = false;
                        changed = true;
                    } else {
                        self.state = SessionStatus::Unknown;
                        self.frame = None;
                        self.stop.store(true, Ordering::Release);
                        return (true, Some("Invalid viewer transition."));
                    }
                }
                Ok(Event::Observation(o)) => {
                    self.observation = Some(*o);
                    self.waiting = false;
                    changed = true;
                }
                Ok(Event::Error(e)) => {
                    self.state = SessionStatus::Unknown;
                    self.frame = None;
                    self.waiting = false;
                    return (true, Some(e));
                }
                Err(mpsc::TryRecvError::Empty) => {
                    if matches!(
                        self.state,
                        SessionStatus::ReadOnly
                            | SessionStatus::TakeoverRequested
                            | SessionStatus::HumanControl
                    ) && let Ok((seq, bytes)) = self.frames.try_recv()
                    {
                        self.frame = Some((seq, rune::Pixels::from_rgba(640, 360, bytes)));
                        changed = true;
                    }
                    return (changed, None);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    if !matches!(self.state, SessionStatus::Unknown | SessionStatus::Closed) {
                        self.state = SessionStatus::Unknown;
                        self.frame = None;
                        self.waiting = false;
                        return (true, Some("Viewer worker stopped."));
                    }
                    return (changed, None);
                }
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    #[ignore = "Requires explicit synthetic viewer acceptance and owner-local authenticated bridge"]
    fn actual_authenticated_fixture_viewer_takeover_release_and_close() {
        use super::*;
        assert_eq!(
            std::env::var("TARA_ACCEPT_NATIVE_VIEWER").as_deref(),
            Ok("1")
        );
        let mut v = Viewer::start(0, None).unwrap();
        let wait = |v: &mut Viewer, state: SessionStatus, frame: bool| {
            let deadline = std::time::Instant::now() + Duration::from_secs(12);
            loop {
                let (_, e) = v.poll();
                assert!(e.is_none(), "{e:?}");
                if v.state == state && !v.waiting && (!frame || v.frame.is_some()) {
                    break;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "Viewer transition did not complete"
                );
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        wait(&mut v, SessionStatus::ReadOnly, true);
        assert!(!v.control(Control::Click));
        assert!(v.control(Control::Takeover));
        wait(&mut v, SessionStatus::HumanControl, true);
        assert!(v.control(Control::Click));
        wait(&mut v, SessionStatus::HumanControl, true);
        assert!(v.control(Control::Release));
        wait(&mut v, SessionStatus::ReadOnly, true);
        assert!(!v.control(Control::Click));
        v.request_close();
        assert!(!v.control(Control::Takeover));
        wait(&mut v, SessionStatus::Closed, false);
        assert!(v.frame.is_none());
        println!(
            "NATIVE_VIEWER_EVIDENCE authenticated frames, explicit takeover, fixed click, release and verified close"
        );
    }
    #[test]
    fn receipts_bind_request_action_owner_and_fixture() {
        use super::*;
        let id = "a".repeat(32);
        let value = json!({"receipt":{"id":"b".repeat(32),"request":id,"agent":7,"action":"takeover","status":"completed","fixture_only":true}});
        assert!(verify_receipt(&value, &id, "takeover", 7).is_ok());
        assert!(verify_receipt(&value, &"c".repeat(32), "takeover", 7).is_err());
        assert!(verify_receipt(&value, &id, "click", 7).is_err());
        assert!(verify_receipt(&value, &id, "takeover", 8).is_err());
        for (field, replacement) in [
            ("status", json!("unknown")),
            ("fixture_only", json!(false)),
            ("id", json!("invalid")),
        ] {
            let mut invalid = value.clone();
            invalid["receipt"][field] = replacement;
            assert!(verify_receipt(&invalid, &id, "takeover", 7).is_err());
        }
        assert!(verify_receipt(&json!({}), &id, "takeover", 7).is_err());
    }
    #[test]
    fn decode_rejects_non_fixture_dimensions_and_stale_frames() {
        use super::*;
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(640, 360, image::Rgba([0, 0, 0, 255]))
            .write_to(&mut png, image::ImageFormat::Png)
            .unwrap();
        let v = json!({"frame":1,"png":base64::engine::general_purpose::STANDARD.encode(png.into_inner())});
        assert!(decode(&v, None).is_ok());
        assert!(decode(&v, Some(1)).is_err());
        assert!(decode(&json!({"frame":2,"png":"x"}), None).is_err());
    }
}
