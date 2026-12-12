//! Read-only Google Calendar request contract and bounded response projection.
//! No OAuth grant, API enablement, network request or event mutation here.
use crate::{app::State, workspace::Section};
use rune::TextEdit;
use serde::{Deserialize, Serialize};
pub const SCOPE: &str = "https://www.googleapis.com/auth/calendar.events.readonly";
pub const ENDPOINT: &str = "https://www.googleapis.com/calendar/v3/calendars/primary/events";
const FIELDS: &str = "timeZone,nextPageToken,items(id,status,summary,start(date,dateTime,timeZone),end(date,dateTime,timeZone))";
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub owner: i64,
    pub from: String,
    pub until: String,
    pub start: i64,
    pub end: i64,
    pub pause_revision: i64,
    pub expires: u64,
}
fn date(s: &str) -> Result<i64, ()> {
    if s.len() != 10
        || s.as_bytes()[4] != b'-'
        || s.as_bytes()[7] != b'-'
        || !s
            .bytes()
            .enumerate()
            .all(|(i, b)| matches!(i, 4 | 7) || b.is_ascii_digit())
    {
        return Err(());
    }
    let time = format!("{s}T00:00:00Z")
        .parse::<jiff::Timestamp>()
        .map_err(|_| ())?;
    Ok(time.as_second())
}
pub fn prepare(
    owner: i64,
    from: &str,
    until: &str,
    pause_revision: i64,
    now: u64,
) -> Result<Plan, ()> {
    let start = date(from)?;
    let end = date(until)?;
    if owner < 0 || pause_revision < 0 || start < 0 || end <= start || end - start > 14 * 86400 {
        return Err(());
    }
    Ok(Plan {
        owner,
        from: from.into(),
        until: until.into(),
        start,
        end,
        pause_revision,
        expires: now.checked_add(300).ok_or(())?,
    })
}
impl Plan {
    pub fn parameters(&self) -> Vec<(&'static str, String)> {
        vec![
            ("timeMin", format!("{}T00:00:00Z", self.from)),
            ("timeMax", format!("{}T00:00:00Z", self.until)),
            ("singleEvents", "true".into()),
            ("showDeleted", "false".into()),
            ("orderBy", "startTime".into()),
            ("maxResults", "20".into()),
            ("timeZone", "UTC".into()),
            ("fields", FIELDS.into()),
        ]
    }
    pub fn valid_now(&self, owner: i64, pause_revision: i64, paused: bool, now: u64) -> bool {
        !paused
            && owner == self.owner
            && pause_revision == self.pause_revision
            && now < self.expires
            && self.expires >= 300
            && self.expires - now <= 300
            && prepare(
                owner,
                &self.from,
                &self.until,
                pause_revision,
                self.expires - 300,
            )
            .as_ref()
                == Ok(self)
    }
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EventTime {
    pub date: Option<String>,
    pub date_time: Option<String>,
    pub time_zone: Option<String>,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Event {
    pub id: String,
    pub status: Option<String>,
    pub summary: Option<String>,
    pub start: EventTime,
    pub end: EventTime,
}
#[derive(Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Page {
    pub time_zone: Option<String>,
    pub next_page_token: Option<String>,
    #[serde(default)]
    pub items: Vec<Event>,
}
fn safe(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && !s.chars().any(char::is_control)
}
pub fn project_response(plan: &Plan, raw: &[u8]) -> Result<Page, ()> {
    if raw.len() > 64 * 1024 {
        return Err(());
    }
    let p: Page = serde_json::from_slice(raw).map_err(|_| ())?;
    if p.items.len() > 20
        || p.next_page_token.as_ref().is_some_and(|s| !safe(s, 2048))
        || p.time_zone.as_ref().is_some_and(|s| !safe(s, 100))
    {
        return Err(());
    }
    let mut ids = std::collections::BTreeSet::new();
    for e in &p.items {
        if !safe(&e.id, 1024)
            || !ids.insert(&e.id)
            || e.summary.as_ref().is_some_and(|v| !safe(v, 512))
            || !matches!(e.status.as_deref(), None | Some("confirmed" | "tentative"))
        {
            return Err(());
        }
        for t in [&e.start, &e.end] {
            if t.time_zone.as_ref().is_some_and(|s| !safe(s, 100)) {
                return Err(());
            }
        }
        match (
            &e.start.date,
            &e.start.date_time,
            &e.end.date,
            &e.end.date_time,
        ) {
            (None, Some(a), None, Some(b)) => {
                if !safe(a, 64) || !safe(b, 64) {
                    return Err(());
                }
                let a = a.parse::<jiff::Timestamp>().map_err(|_| ())?.as_second();
                let b = b.parse::<jiff::Timestamp>().map_err(|_| ())?.as_second();
                if b <= a || a >= plan.end || b <= plan.start {
                    return Err(());
                }
            }
            (Some(a), None, Some(b), None) => {
                // Preserve all-day dates, never claim midnight UTC is the
                // event's actual instant. Allow a one-day zone margin.
                let a = date(a)?;
                let b = date(b)?;
                if b <= a || a >= plan.end + 86400 || b <= plan.start - 86400 {
                    return Err(());
                }
            }
            _ => return Err(()),
        }
    }
    Ok(p)
}
#[derive(Default)]
pub struct Panel {
    pub connector: crate::calendar_connector::Connector,
    pub from: TextEdit,
    pub until: TextEdit,
    pub preview: Option<Plan>,
    pub notice: String,
}
impl State {
    pub fn review_calendar_read_window(&mut self) {
        self.calendar_read.preview = None;
        self.calendar_read.connector.review = None;
        if !self.live_allowed()
            || self.section != Some(Section::Connectors)
            || self.dispatch_is_paused()
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let owner = self.active_bot_id();
        let plan = self
            .store
            .as_ref()
            .and_then(|s| crate::dispatch_pause::get(s.connection()).ok())
            .filter(|p| !p.paused)
            .and_then(|p| {
                prepare(
                    owner,
                    self.calendar_read.from.text.trim(),
                    self.calendar_read.until.text.trim(),
                    p.revision,
                    crate::runs::unix_now(),
                )
                .ok()
            });
        self.calendar_read.notice = if plan.is_some() {
            "Read window prepared locally. Choose an authorized Calendar grant and review before any request."
        } else {
            "Use valid UTC start/end dates, end exclusive, at most 14 days."
        }
        .into();
        self.calendar_read.preview = plan;
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune::{col, text};
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut out=col().gap(6.).child(text("Google Calendar · reviewed read-only access").font(k.ty.ui_medium))
    .child(text("Separate Google Calendar API enablement and consent are required. No Gmail credential reuse. Prepare a primary-calendar read window (UTC, maximum 14 days, first 20 events).").font(k.ty.small).wrap_anywhere())
    .child(TextInput::new(&s.calendar_read.from).label("UTC start date (YYYY-MM-DD)").width(None).on_edit(|s:&mut State|{s.calendar_read.preview=None;&mut s.calendar_read.from}).build(k).key("calendar-read-from"))
    .child(TextInput::new(&s.calendar_read.until).label("UTC end date, exclusive").width(None).on_edit(|s:&mut State|{s.calendar_read.preview=None;&mut s.calendar_read.until}).build(k).key("calendar-read-until"))
    .child(Button::new("Prepare read-only Calendar window").variant(ButtonVariant::Outline).on_press(State::review_calendar_read_window).build(k).key("calendar-read-preview"))
    .child(text(&s.calendar_read.notice).font(k.ty.small).wrap_anywhere());
    if let Some(p) = s
        .calendar_read
        .preview
        .as_ref()
        .filter(|p| p.owner == s.active_bot_id())
    {
        let current = s
            .store
            .as_ref()
            .and_then(|v| crate::dispatch_pause::get(v.connection()).ok())
            .is_some_and(|v| {
                p.valid_now(
                    s.active_bot_id(),
                    v.revision,
                    v.paused,
                    crate::runs::unix_now(),
                )
            });
        out=out.child(text(format!("{} · agent #{} · {} to {} UTC (exclusive)\nGET {ENDPOINT}\nScope: {SCOPE}\nNo descriptions, locations, attendees, writes or automatic pagination. No live request authorized.",if current{"Prepared"}else{"Expired or changed"},p.owner,p.from,p.until)).font(k.ty.small).wrap_anywhere());
        for (k1, v) in p.parameters() {
            out = out.child(text(format!("{k1} = {v}")).font(k.ty.small).wrap_anywhere());
        }
    }
    out.child(crate::calendar_connector::controls(s, k))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_read_window_and_response_reject_unreviewed_data() {
        let p = prepare(0, "2027-01-01", "2027-01-08", 2, 100).unwrap();
        assert!(p.valid_now(0, 2, false, 399));
        assert!(!p.valid_now(0, 2, false, 400));
        assert!(!p.valid_now(1, 2, false, 101));
        assert!(!p.valid_now(0, 3, false, 101));
        assert!(prepare(0, "2027-02-30", "2027-03-02", 2, 100).is_err());
        assert!(prepare(0, "2027-01-01", "2027-02-01", 2, 100).is_err());
        let raw=br#"{"timeZone":"UTC","items":[{"id":"fixture","status":"confirmed","summary":"Synthetic event","start":{"dateTime":"2027-01-02T10:00:00Z"},"end":{"dateTime":"2027-01-02T11:00:00Z"}},{"id":"all-day","start":{"date":"2027-01-03"},"end":{"date":"2027-01-04"}}],"nextPageToken":"unfetched"}"#;
        let page = project_response(&p, raw).unwrap();
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].start.date.as_deref(), Some("2027-01-03"));
        assert!(project_response(&p,br#"{"items":[{"id":"x","description":"unreviewed","start":{"date":"2027-01-02"},"end":{"date":"2027-01-03"}}]}"#).is_err());
        assert!(project_response(&p,br#"{"items":[{"id":"x","start":{"dateTime":"2027-02-01T10:00:00Z"},"end":{"dateTime":"2027-02-01T11:00:00Z"}}]}"#).is_err());
    }
}
