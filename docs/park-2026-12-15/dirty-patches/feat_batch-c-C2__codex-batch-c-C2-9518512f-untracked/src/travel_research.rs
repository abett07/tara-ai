//! SR-209: bounded travel research contracts, with no I/O or booking authority.
//!
//! Lead hooks: `RequestReview::prepare` previews exact search/read input;
//! `into_intent` consumes the review after rechecking scope, input and expiry.
//! The returned intent MUST pass the existing registered-operation approval,
//! policy, claim and durable completion path. Local review is not tool approval.
//! Resolve source origin from trusted stored runs/documents, never model JSON.
//! Retrieval evidence below is a binding contract, not proof that I/O occurred.
//! Search snippets remain Discovery, never page observations or price quotes.
//!
//! `ResearchReview::prepare` binds the complete draft and current owned source
//! records. Re-resolve those records inside the lead's save transaction and call
//! `accept`; persist its returned receipt atomically with the local report.
//! Clear reviews on navigation/cancel. Reopen/export are historical inspection;
//! neither updates freshness nor permits fetching. External authorized retrieval
//! and native/store acceptance remain required; SR-209 remains P without them.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

type Result<T> = std::result::Result<T, String>;
pub const MAX_JSON_BYTES: usize = 256 * 1024;
pub const MAX_SOURCES: usize = 20;
pub const MAX_OBSERVATIONS: usize = 40;
const REVIEW_TTL: Duration = Duration::from_secs(300);
pub const LIMITATIONS: &str = "HISTORICAL TRAVEL RESEARCH — supplied material and search discovery are explicitly distinguished from approved public page retrieval. Extracted fields are untrusted source assertions, not verified quotes, availability or recommendations. Dates, currency scale, taxes, restrictions and unknowns remain explicit. Numeric comparisons do not establish equivalent offers. No booking, reservation, payment, currency conversion or automatic retrieval. External authorized retrieval and independent acceptance are still required for SR-209 closure.";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub owner_id: i64,
    pub chat_id: i64,
}

/// Unknown is a required reason, never an implicit zero, empty string or false.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "state",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Fact<T> {
    Known(T),
    Unknown(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    Destination,
    Flight,
    Lodging,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dates {
    pub start: String,
    pub end: String,
    /// Exact civil-date basis: departure/return or check-in/check-out, etc.
    pub basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Context {
    pub destination: String,
    pub origin: Fact<String>,
    pub dates: Fact<Dates>,
    pub travelers: u8,
    pub rooms: Fact<u8>,
    pub requested_currency: Fact<String>,
    pub constraints: Fact<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    content = "value",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Target {
    Search(String),
    Inspect(String),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub scope: Scope,
    pub category: Category,
    pub context: Context,
    /// Exact public query or exact HTTPS URL displayed in review.
    pub target: Target,
}

/// Inert input for existing approval/dispatch; contains no authorization.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RetrievalIntent {
    PublicSearch { payload: String },
    PublicPage { url: String },
}

pub struct RequestReview {
    request: Request,
    created: Instant,
}

impl RequestReview {
    pub fn prepare(scope: &Scope, request: &Request) -> Result<Self> {
        request.validate(scope)?;
        Ok(Self {
            request: request.clone(),
            created: Instant::now(),
        })
    }

    pub fn display_json(&self) -> Result<String> {
        encode(&self.request)
    }

    pub fn into_intent(self, scope: &Scope, current: &Request) -> Result<RetrievalIntent> {
        current.validate(scope)?;
        if self.created.elapsed() >= REVIEW_TTL || self.request != *current {
            return Err("Research request changed or review expired; review again.".into());
        }
        match &current.target {
            Target::Search(query) => Ok(RetrievalIntent::PublicSearch {
                payload: crate::search::proposal("web", query).ok_or("Invalid public query")?,
            }),
            Target::Inspect(url) => Ok(RetrievalIntent::PublicPage { url: url.clone() }),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Origin {
    Supplied {
        document_id: i64,
        document_revision: u64,
        block_id: i64,
    },
    /// Search hit/snippet only; never eligible for an observation below.
    Discovery {
        run_id: i64,
        approval_id: i64,
        completed_event: u64,
        request_sha256: String,
        result_sha256: String,
    },
    /// Lead must verify exact completed approved FetchWebsite run, owner/chat,
    /// target URL, request digest, completion event and raw result digest.
    PublicPage {
        run_id: i64,
        approval_id: i64,
        completed_event: u64,
        request_sha256: String,
        result_sha256: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Source {
    pub id: String,
    /// Current source revision, resolved by lead; not selected by model output.
    pub revision: u64,
    pub scope: Scope,
    pub request: Request,
    pub origin: Origin,
    pub url: String,
    pub title: String,
    /// UTC Unix seconds of capture/import. Not proof of current availability.
    pub captured_at: u64,
    pub text: String,
    pub text_sha256: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Citation {
    pub source_id: String,
    pub source_revision: u64,
    pub text_sha256: String,
    /// UTF-8 byte offsets into exact captured source text, half-open.
    pub start: usize,
    pub end: usize,
    pub excerpt: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Price {
    pub amount_minor: u64,
    pub currency: String,
    /// Explicit decimal scale; no assumption that every currency has 2 decimals.
    pub minor_digits: u8,
    /// e.g. entire stay, per night, round trip per traveler. No conversion.
    pub basis: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Terms {
    pub taxes_and_fees: Fact<String>,
    pub cancellation_and_changes: Fact<String>,
    pub inclusions: Fact<String>,
    /// Exact cabin/fare/room/occupancy scope or other comparison qualification.
    pub offer_scope: Fact<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "category", rename_all = "snake_case", deny_unknown_fields)]
pub enum Details {
    Destination {
        name: String,
        findings: String,
    },
    Flight {
        carrier: Fact<String>,
        flight_numbers: Fact<String>,
        schedule_and_clock_basis: Fact<String>,
    },
    Lodging {
        property: String,
        address: Fact<String>,
        room_type: Fact<String>,
    },
}

impl Details {
    fn category(&self) -> Category {
        match self {
            Self::Destination { .. } => Category::Destination,
            Self::Flight { .. } => Category::Flight,
            Self::Lodging { .. } => Category::Lodging,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub id: String,
    pub context: Context,
    pub details: Details,
    /// UTC Unix seconds asserted by source, or an explicit unknown reason.
    pub observed_at: Fact<u64>,
    pub price: Fact<Price>,
    pub terms: Terms,
    pub citation: Citation,
    pub unresolved_questions: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    pub scope: Scope,
    pub title: String,
    /// All records are retained in receipts for exact historical inspection.
    pub sources: Vec<Source>,
    pub observations: Vec<Observation>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub schema: u8,
    pub saved_at: u64,
    pub draft: Draft,
    pub draft_sha256: String,
    pub limitations: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Inspection {
    pub supplied_source_ids: Vec<String>,
    pub discovery_source_ids: Vec<String>,
    pub retrieved_page_source_ids: Vec<String>,
    pub unknown_price_ids: Vec<String>,
    pub unknown_observation_time_ids: Vec<String>,
    pub limitations: String,
}

pub struct ResearchReview {
    draft: Draft,
    created: Instant,
}

impl ResearchReview {
    pub fn prepare(scope: &Scope, draft: &Draft, current: &[Source], now: u64) -> Result<Self> {
        draft.validate(scope, now)?;
        exact_sources(&draft.sources, current)?;
        Ok(Self {
            draft: draft.clone(),
            created: Instant::now(),
        })
    }

    pub fn display_json(&self) -> Result<String> {
        encode(&self.draft)
    }

    pub fn inspection(&self) -> Inspection {
        inspect(&self.draft)
    }

    /// Local save receipt only; consume inside a transaction and persist once.
    pub fn accept(
        self,
        scope: &Scope,
        draft: &Draft,
        current: &[Source],
        now: u64,
    ) -> Result<Receipt> {
        if self.created.elapsed() >= REVIEW_TTL || self.draft != *draft {
            return Err("Research changed or review expired; review again.".into());
        }
        draft.validate(scope, now)?;
        exact_sources(&draft.sources, current)?;
        Ok(Receipt {
            schema: 1,
            saved_at: now,
            draft: draft.clone(),
            draft_sha256: digest(draft)?,
            limitations: LIMITATIONS.into(),
        })
    }
}

impl Receipt {
    pub fn reopen_json(scope: &Scope, raw: &str) -> Result<Self> {
        if raw.len() > MAX_JSON_BYTES {
            return Err("Research receipt too large".into());
        }
        let receipt: Self = serde_json::from_str(raw).map_err(|_| "Invalid research receipt")?;
        receipt.draft.validate(scope, receipt.saved_at)?;
        if receipt.schema != 1
            || receipt.limitations != LIMITATIONS
            || receipt.draft_sha256 != digest(&receipt.draft)?
        {
            return Err("Research receipt content changed".into());
        }
        Ok(receipt)
    }

    pub fn export_json(&self, scope: &Scope) -> Result<String> {
        let raw = encode(self)?;
        Self::reopen_json(scope, &raw)?;
        Ok(raw)
    }

    pub fn inspection(&self) -> Inspection {
        inspect(&self.draft)
    }

    /// Unlike historical `inspection`, requires the lead's freshly resolved
    /// exact source set. A stale source never silently refreshes the receipt.
    pub fn inspect_current(
        &self,
        scope: &Scope,
        current: &[Source],
        now: u64,
    ) -> Result<Inspection> {
        // Revalidate the receipt envelope as well as the current source binding.
        Self::reopen_json(scope, &encode(self)?)?;
        self.draft.validate(scope, now)?;
        exact_sources(&self.draft.sources, current)?;
        Ok(inspect(&self.draft))
    }
}

fn inspect(draft: &Draft) -> Inspection {
    let mut out = Inspection {
        supplied_source_ids: vec![],
        discovery_source_ids: vec![],
        retrieved_page_source_ids: vec![],
        unknown_price_ids: vec![],
        unknown_observation_time_ids: vec![],
        limitations: LIMITATIONS.into(),
    };
    for source in &draft.sources {
        match source.origin {
            Origin::Supplied { .. } => &mut out.supplied_source_ids,
            Origin::Discovery { .. } => &mut out.discovery_source_ids,
            Origin::PublicPage { .. } => &mut out.retrieved_page_source_ids,
        }
        .push(source.id.clone());
    }
    for o in &draft.observations {
        if matches!(o.price, Fact::Unknown(_)) {
            out.unknown_price_ids.push(o.id.clone());
        }
        if matches!(o.observed_at, Fact::Unknown(_)) {
            out.unknown_observation_time_ids.push(o.id.clone());
        }
    }
    out
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NumericComparison {
    pub left_id: String,
    pub right_id: String,
    pub currency: String,
    pub minor_digits: u8,
    pub basis: String,
    /// Left minus right, no ranking, recommendation or package total.
    pub difference_minor: i128,
    pub limitations: String,
}

/// Exact-known date, occupancy, terms and price-basis equality only. This checks
/// supplied labels, not real offer equivalence. Re-resolve sources before use.
pub fn compare(
    scope: &Scope,
    draft: &Draft,
    current: &[Source],
    left: &str,
    right: &str,
    now: u64,
) -> Result<NumericComparison> {
    draft.validate(scope, now)?;
    exact_sources(&draft.sources, current)?;
    if left == right {
        return Err("Select distinct observations".into());
    }
    let a = draft
        .observations
        .iter()
        .find(|o| o.id == left)
        .ok_or("Missing left observation")?;
    let b = draft
        .observations
        .iter()
        .find(|o| o.id == right)
        .ok_or("Missing right observation")?;
    let (Fact::Known(ap), Fact::Known(bp)) = (&a.price, &b.price) else {
        return Err("Unknown price cannot be compared".into());
    };
    if a.details.category() == Category::Destination
        || a.details.category() != b.details.category()
        || a.context != b.context
        || !matches!(a.context.dates, Fact::Known(_))
        || (a.details.category() == Category::Flight && !matches!(a.context.origin, Fact::Known(_)))
        || (a.details.category() == Category::Lodging && !matches!(a.context.rooms, Fact::Known(_)))
        || a.terms != b.terms
        || !terms_known(&a.terms)
        || ap.currency != bp.currency
        || ap.minor_digits != bp.minor_digits
        || ap.basis != bp.basis
    {
        return Err(
            "Dates, category, occupancy, terms or currency/basis are unknown or differ".into(),
        );
    }
    Ok(NumericComparison {
        left_id: left.into(),
        right_id: right.into(),
        currency: ap.currency.clone(),
        minor_digits: ap.minor_digits,
        basis: ap.basis.clone(),
        difference_minor: i128::from(ap.amount_minor) - i128::from(bp.amount_minor),
        limitations: LIMITATIONS.into(),
    })
}

impl Request {
    pub fn validate(&self, scope: &Scope) -> Result<()> {
        scope_match(scope, &self.scope)?;
        context_ok(&self.context)?;
        match &self.target {
            Target::Search(query) => {
                text(query, 512, false)?;
                if query.trim() != query {
                    return Err("Query must be exact trimmed text".into());
                }
            }
            Target::Inspect(url) => url_ok(url)?,
        }
        Ok(())
    }

    pub fn sha256(&self) -> Result<String> {
        self.validate(&self.scope)?;
        digest(self)
    }
}

impl Draft {
    pub fn from_json(scope: &Scope, raw: &str, now: u64) -> Result<Self> {
        if raw.len() > MAX_JSON_BYTES {
            return Err("Research draft too large".into());
        }
        let draft: Self = serde_json::from_str(raw).map_err(|_| "Invalid research draft")?;
        draft.validate(scope, now)?;
        Ok(draft)
    }

    pub fn validate(&self, scope: &Scope, now: u64) -> Result<()> {
        scope_match(scope, &self.scope)?;
        text(&self.title, 160, false)?;
        if self.sources.is_empty()
            || self.sources.len() > MAX_SOURCES
            || self.observations.len() > MAX_OBSERVATIONS
        {
            return Err("Research source/observation count outside bounds".into());
        }
        let mut sources = BTreeSet::new();
        for s in &self.sources {
            scope_match(scope, &s.scope)?;
            s.request.validate(scope)?;
            if !sources.insert(&s.id)
                || !identifier(&s.id)
                || s.revision == 0
                || s.captured_at > now
            {
                return Err("Invalid source identity, revision or timestamp".into());
            }
            url_ok(&s.url)?;
            text(&s.title, 240, false)?;
            text(&s.text, 8192, true)?;
            if s.text_sha256 != crate::library::digest(s.text.as_bytes()) {
                return Err("Source text digest mismatch".into());
            }
            match &s.origin {
                Origin::Supplied {
                    document_id,
                    document_revision,
                    block_id,
                } => {
                    if *document_id <= 0 || *document_revision == 0 || *block_id <= 0 {
                        return Err("Invalid supplied source binding".into());
                    }
                }
                Origin::Discovery {
                    run_id,
                    approval_id,
                    completed_event,
                    request_sha256,
                    result_sha256,
                }
                | Origin::PublicPage {
                    run_id,
                    approval_id,
                    completed_event,
                    request_sha256,
                    result_sha256,
                } => {
                    if *run_id <= 0
                        || *approval_id <= 0
                        || *completed_event == 0
                        || request_sha256 != &s.request.sha256()?
                        || !hash_ok(result_sha256)
                    {
                        return Err("Invalid retrieval provenance binding".into());
                    }
                    match (&s.origin, &s.request.target) {
                        (Origin::Discovery { .. }, Target::Search(_)) => (),
                        (Origin::PublicPage { .. }, Target::Inspect(url)) if url == &s.url => (),
                        _ => return Err("Retrieval kind/URL differs from reviewed request".into()),
                    }
                }
            }
        }
        let mut observations = BTreeSet::new();
        for o in &self.observations {
            if !identifier(&o.id) || !observations.insert(&o.id) {
                return Err("Invalid or duplicate observation identity".into());
            }
            context_ok(&o.context)?;
            let c = &o.citation;
            let s = self
                .sources
                .iter()
                .find(|s| s.id == c.source_id)
                .ok_or("Missing observation source")?;
            if matches!(s.origin, Origin::Discovery { .. })
                || s.revision != c.source_revision
                || s.text_sha256 != c.text_sha256
                || c.start >= c.end
                || s.text.get(c.start..c.end) != Some(c.excerpt.as_str())
                || o.context != s.request.context
                || o.details.category() != s.request.category
            {
                return Err(
                    "Observation differs from exact source/request or cites discovery only".into(),
                );
            }
            text(&c.excerpt, 4096, true)?;
            fact(&o.observed_at, |at| {
                if *at <= s.captured_at {
                    Ok(())
                } else {
                    Err("Observation timestamp follows capture".into())
                }
            })?;
            fact(&o.price, |p| {
                currency(&p.currency)?;
                text(&p.basis, 240, false)?;
                if p.amount_minor > 9_000_000_000_000_000 || p.minor_digits > 4 {
                    return Err("Price outside bounds".into());
                }
                Ok(())
            })?;
            for f in [
                &o.terms.taxes_and_fees,
                &o.terms.cancellation_and_changes,
                &o.terms.inclusions,
                &o.terms.offer_scope,
            ] {
                fact_text(f)?;
            }
            match &o.details {
                Details::Destination { name, findings } => {
                    text(name, 240, false)?;
                    text(findings, 2000, true)?;
                }
                Details::Flight {
                    carrier,
                    flight_numbers,
                    schedule_and_clock_basis,
                } => {
                    fact_text(carrier)?;
                    fact_text(flight_numbers)?;
                    fact_text(schedule_and_clock_basis)?;
                }
                Details::Lodging {
                    property,
                    address,
                    room_type,
                } => {
                    text(property, 240, false)?;
                    fact_text(address)?;
                    fact_text(room_type)?;
                }
            }
            if o.unresolved_questions.len() > 12 {
                return Err("Too many unresolved questions".into());
            }
            for q in &o.unresolved_questions {
                text(q, 512, true)?;
            }
        }
        // Reserve envelope space so every valid draft can become a receipt.
        if encode(self)?.len() > MAX_JSON_BYTES - 4096 {
            return Err("Research draft exceeds receipt budget".into());
        }
        Ok(())
    }
}

fn exact_sources(selected: &[Source], current: &[Source]) -> Result<()> {
    if current.len() > MAX_SOURCES || selected.len() != current.len() {
        return Err("Current source set changed".into());
    }
    for source in selected {
        if current.iter().filter(|s| s.id == source.id).count() != 1 || !current.contains(source) {
            return Err("Source revision/content changed; review again".into());
        }
    }
    Ok(())
}

fn context_ok(c: &Context) -> Result<()> {
    text(&c.destination, 240, false)?;
    fact_text(&c.origin)?;
    fact(&c.dates, |d| {
        for value in [&d.start, &d.end] {
            if !value.parse::<jiff::civil::Date>().is_ok_and(|date| {
                (1970..=2100).contains(&date.year()) && date.to_string() == *value
            }) {
                return Err("Noncanonical travel date".into());
            }
        }
        text(&d.basis, 240, false)?;
        if d.start > d.end {
            return Err("Travel dates reversed".into());
        }
        Ok(())
    })?;
    if !(1..=20).contains(&c.travelers) {
        return Err("Travelers outside bounds".into());
    }
    fact(&c.rooms, |n| {
        if (1..=20).contains(n) {
            Ok(())
        } else {
            Err("Room count outside bounds".into())
        }
    })?;
    fact(&c.requested_currency, |s| currency(s))?;
    fact_text(&c.constraints)
}
fn terms_known(t: &Terms) -> bool {
    [
        &t.taxes_and_fees,
        &t.cancellation_and_changes,
        &t.inclusions,
        &t.offer_scope,
    ]
    .iter()
    .all(|f| matches!(f, Fact::Known(_)))
}
fn scope_match(expected: &Scope, actual: &Scope) -> Result<()> {
    if expected.owner_id < 0 || expected.chat_id < 0 || expected != actual {
        return Err("Research owner/chat scope mismatch".into());
    }
    Ok(())
}
fn fact<T>(value: &Fact<T>, known: impl FnOnce(&T) -> Result<()>) -> Result<()> {
    match value {
        Fact::Known(v) => known(v),
        Fact::Unknown(reason) => text(reason, 512, true),
    }
}
fn fact_text(value: &Fact<String>) -> Result<()> {
    fact(value, |s| text(s, 1000, true))
}
fn text(s: &str, max: usize, multiline: bool) -> Result<()> {
    if s.trim().is_empty()
        || s.len() > max
        || s.chars()
            .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    {
        return Err("Text empty or outside bounds".into());
    }
    Ok(())
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.:".contains(&b))
}
fn hash_ok(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
fn currency(s: &str) -> Result<()> {
    if s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase()) {
        Ok(())
    } else {
        Err("Explicit uppercase currency label required".into())
    }
}
fn url_ok(raw: &str) -> Result<()> {
    text(raw, 2048, false)?;
    if !raw.starts_with("https://")
        || !raw.is_ascii()
        || raw.bytes().any(|b| b.is_ascii_whitespace() || b == b'\\')
    {
        return Err("Exact HTTPS source link required".into());
    }
    let url = crate::tools::website(raw).ok_or("Invalid HTTPS source link")?;
    let host = url.host_str().ok_or("Missing source host")?;
    if url.port_or_known_default() != Some(443)
        || url.fragment().is_some()
        || !host.contains('.')
        || host.parse::<std::net::IpAddr>().is_ok()
        || host.ends_with('.')
        || host.ends_with(".local")
        || host.ends_with(".localhost")
    {
        return Err("Source URL outside public link shape".into());
    }
    // Display validation only; existing retrieval must resolve/pin public DNS.
    Ok(())
}
fn encode<T: Serialize>(value: &T) -> Result<String> {
    let raw = serde_json::to_string(value).map_err(|_| "Cannot serialize research")?;
    if raw.len() > MAX_JSON_BYTES {
        return Err("Research JSON too large".into());
    }
    Ok(raw)
}
fn digest<T: Serialize>(value: &T) -> Result<String> {
    Ok(crate::library::digest(encode(value)?.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(s: &str) -> Fact<String> {
        Fact::Known(s.into())
    }
    fn scope() -> Scope {
        Scope {
            owner_id: 1,
            chat_id: 2,
        }
    }
    fn fixture() -> Draft {
        // Entirely synthetic supplied material. No external execution is implied.
        let context = Context {
            destination: "Synthetic City".into(),
            origin: known("Synthetic Origin"),
            dates: Fact::Known(Dates {
                start: "2027-02-10".into(),
                end: "2027-02-12".into(),
                basis: "check-in/check-out civil dates".into(),
            }),
            travelers: 2,
            rooms: Fact::Known(1),
            requested_currency: known("USD"),
            constraints: known("Synthetic comparison"),
        };
        let request = Request {
            scope: scope(),
            category: Category::Lodging,
            context: context.clone(),
            target: Target::Inspect("https://example.org/synthetic".into()),
        };
        let text = "Synthetic supplied hotel observation: 10000 USD minor units; taxes included; nonrefundable; room only; two adults, one room. é".to_owned();
        let source = Source {
            id: "source-1".into(),
            revision: 1,
            scope: scope(),
            request,
            origin: Origin::Supplied {
                document_id: 1,
                document_revision: 1,
                block_id: 1,
            },
            url: "https://example.org/synthetic".into(),
            title: "Synthetic supplied fixture".into(),
            captured_at: 100,
            text_sha256: crate::library::digest(text.as_bytes()),
            text,
        };
        let observation = Observation {
            id: "hotel-1".into(),
            context,
            details: Details::Lodging {
                property: "Synthetic Hotel".into(),
                address: Fact::Unknown("Not supplied".into()),
                room_type: known("Synthetic room"),
            },
            observed_at: Fact::Known(90),
            price: Fact::Known(Price {
                amount_minor: 10000,
                currency: "USD".into(),
                minor_digits: 2,
                basis: "entire two-night stay, two adults, one room".into(),
            }),
            terms: Terms {
                taxes_and_fees: known("included"),
                cancellation_and_changes: known("nonrefundable"),
                inclusions: known("room only"),
                offer_scope: known("two adults, one room"),
            },
            citation: Citation {
                source_id: source.id.clone(),
                source_revision: source.revision,
                text_sha256: source.text_sha256.clone(),
                start: 0,
                end: source.text.len(),
                excerpt: source.text.clone(),
            },
            unresolved_questions: vec!["Confirm availability separately".into()],
        };
        Draft {
            scope: scope(),
            title: "Synthetic research".into(),
            sources: vec![source],
            observations: vec![observation],
        }
    }

    #[test]
    fn request_review_returns_only_inert_exact_existing_tool_inputs() {
        let mut request = fixture().sources.remove(0).request;
        request.target = Target::Search("Synthetic City hotel February 10-12 2027 USD".into());
        let review = RequestReview::prepare(&scope(), &request).unwrap();
        assert_eq!(
            serde_json::from_str::<Request>(&review.display_json().unwrap()).unwrap(),
            request
        );
        let RetrievalIntent::PublicSearch { payload } =
            review.into_intent(&scope(), &request).unwrap()
        else {
            panic!("expected search")
        };
        assert_eq!(
            Some(payload),
            crate::search::proposal("web", "Synthetic City hotel February 10-12 2027 USD")
        );
        request.target = Target::Inspect("https://example.org/exact?q=two%20nights".into());
        assert_eq!(
            RequestReview::prepare(&scope(), &request)
                .unwrap()
                .into_intent(&scope(), &request)
                .unwrap(),
            RetrievalIntent::PublicPage {
                url: "https://example.org/exact?q=two%20nights".into()
            }
        );
    }

    #[test]
    fn changed_expired_and_wrong_scope_requests_fail_closed() {
        let mut request = fixture().sources.remove(0).request;
        let review = RequestReview::prepare(&scope(), &request).unwrap();
        request.context.travelers = 3;
        assert!(review.into_intent(&scope(), &request).is_err());
        let mut review = RequestReview::prepare(&scope(), &request).unwrap();
        review.created = Instant::now() - REVIEW_TTL;
        assert!(review.into_intent(&scope(), &request).is_err());
        let wrong = Scope {
            owner_id: 9,
            ..scope()
        };
        assert!(RequestReview::prepare(&wrong, &request).is_err());
        for target in [
            Target::Search("x".repeat(513)),
            Target::Search("x\ny".into()),
            Target::Search(" padded ".into()),
            Target::Inspect("http://example.org".into()),
            Target::Inspect("https://user@example.org".into()),
            Target::Inspect("https://127.0.0.1/".into()),
            Target::Inspect("https://example.org:8443/".into()),
        ] {
            request.target = target;
            assert!(RequestReview::prepare(&scope(), &request).is_err());
        }
    }

    #[test]
    fn supplied_receipt_roundtrip_keeps_exact_sources_unknowns_and_warning() {
        let draft = fixture();
        let review = ResearchReview::prepare(&scope(), &draft, &draft.sources, 110).unwrap();
        let inspection = review.inspection();
        assert_eq!(inspection.supplied_source_ids, ["source-1"]);
        assert!(inspection.retrieved_page_source_ids.is_empty());
        let receipt = review
            .accept(&scope(), &draft, &draft.sources, 111)
            .unwrap();
        let raw = receipt.export_json(&scope()).unwrap();
        assert_eq!(Receipt::reopen_json(&scope(), &raw).unwrap(), receipt);
        assert_eq!(
            receipt
                .inspect_current(&scope(), &draft.sources, 111)
                .unwrap(),
            receipt.inspection()
        );
        let mut stale = draft.sources.clone();
        stale[0].revision += 1;
        assert!(receipt.inspect_current(&scope(), &stale, 111).is_err());
        assert_eq!(receipt.draft, draft);
        assert!(raw.contains("HISTORICAL TRAVEL RESEARCH"));
        assert!(raw.contains("Not supplied"));
        assert_eq!(
            Draft::from_json(&scope(), &encode(&draft).unwrap(), 110).unwrap(),
            draft
        );
        let mut tampered = receipt.clone();
        tampered.draft.observations[0].id = "different".into();
        assert!(tampered.export_json(&scope()).is_err());
        assert!(
            Receipt::reopen_json(
                &Scope {
                    chat_id: 3,
                    ..scope()
                },
                &raw
            )
            .is_err()
        );
        let extra = raw.replacen("\"schema\":1", "\"extra\":true,\"schema\":1", 1);
        assert!(Receipt::reopen_json(&scope(), &extra).is_err());
    }

    #[test]
    fn save_rechecks_exact_draft_source_content_revision_scope_and_expiry() {
        let original = fixture();
        for change in 0..5 {
            let review =
                ResearchReview::prepare(&scope(), &original, &original.sources, 110).unwrap();
            let mut current = original.sources.clone();
            match change {
                0 => current[0].revision += 1,
                1 => current[0].text.push('!'),
                2 => current[0].scope.chat_id += 1,
                3 => current.clear(),
                _ => {
                    current[0].origin = Origin::Supplied {
                        document_id: 2,
                        document_revision: 1,
                        block_id: 1,
                    }
                }
            }
            assert!(review.accept(&scope(), &original, &current, 111).is_err());
        }
        let review = ResearchReview::prepare(&scope(), &original, &original.sources, 110).unwrap();
        let mut changed = original.clone();
        changed.observations[0].terms.inclusions = known("breakfast");
        assert!(
            review
                .accept(&scope(), &changed, &original.sources, 111)
                .is_err()
        );
        let mut review =
            ResearchReview::prepare(&scope(), &original, &original.sources, 110).unwrap();
        review.created = Instant::now() - REVIEW_TTL;
        assert!(
            review
                .accept(&scope(), &original, &original.sources, 111)
                .is_err()
        );
    }

    #[test]
    fn exact_utf8_citations_and_timestamps_cannot_drift() {
        for change in 0..8 {
            let mut draft = fixture();
            match change {
                0 => draft.observations[0].citation.excerpt.push('!'),
                1 => draft.observations[0].citation.source_revision += 1,
                2 => draft.observations[0].citation.end -= 1, // splits final é
                3 => draft.observations[0].citation.source_id = "missing".into(),
                4 => draft.observations[0].observed_at = Fact::Known(101),
                5 => draft.sources[0].captured_at = 111,
                6 => draft.sources[0].text_sha256 = "a".repeat(64),
                _ => draft.observations[0].context.travelers = 1,
            }
            assert!(draft.validate(&scope(), 110).is_err(), "mutation {change}");
        }
    }

    #[test]
    fn discovery_never_becomes_price_observation_or_page_retrieval() {
        let mut draft = fixture();
        let source = &mut draft.sources[0];
        source.request.target = Target::Search("synthetic search".into());
        source.origin = Origin::Discovery {
            run_id: 1,
            approval_id: 2,
            completed_event: 3,
            request_sha256: source.request.sha256().unwrap(),
            result_sha256: "a".repeat(64),
        };
        assert!(draft.validate(&scope(), 110).is_err());
        draft.observations.clear();
        draft.validate(&scope(), 110).unwrap();
        let inspection = inspect(&draft);
        assert_eq!(inspection.discovery_source_ids, ["source-1"]);
        assert!(inspection.retrieved_page_source_ids.is_empty());
        // Same claimed receipt metadata cannot change the request kind.
        let Origin::Discovery {
            run_id,
            approval_id,
            completed_event,
            request_sha256,
            result_sha256,
        } = draft.sources[0].origin.clone()
        else {
            unreachable!()
        };
        draft.sources[0].origin = Origin::PublicPage {
            run_id,
            approval_id,
            completed_event,
            request_sha256,
            result_sha256,
        };
        assert!(draft.validate(&scope(), 110).is_err());
    }

    #[test]
    fn page_provenance_binds_request_digest_url_and_completion_metadata() {
        let mut draft = fixture();
        draft.sources[0].origin = Origin::PublicPage {
            run_id: 1,
            approval_id: 2,
            completed_event: 3,
            request_sha256: draft.sources[0].request.sha256().unwrap(),
            result_sha256: "a".repeat(64),
        };
        draft.validate(&scope(), 110).unwrap();
        // Synthetic metadata here tests structure only, never live evidence.
        assert_eq!(inspect(&draft).retrieved_page_source_ids, ["source-1"]);
        for change in 0..3 {
            let mut bad = draft.clone();
            match change {
                0 => bad.sources[0].url.push_str("?other"),
                1 => bad.sources[0].request.context.travelers += 1,
                _ => {
                    if let Origin::PublicPage {
                        completed_event, ..
                    } = &mut bad.sources[0].origin
                    {
                        *completed_event = 0;
                    }
                }
            }
            assert!(bad.validate(&scope(), 110).is_err());
        }
    }

    #[test]
    fn compare_only_exact_known_terms_dates_occupancy_currency_and_scale() {
        let mut draft = fixture();
        let mut second = draft.observations[0].clone();
        second.id = "hotel-2".into();
        if let Fact::Known(p) = &mut second.price {
            p.amount_minor = 12000;
        }
        draft.observations.push(second);
        let diff = compare(&scope(), &draft, &draft.sources, "hotel-1", "hotel-2", 110).unwrap();
        assert_eq!(diff.difference_minor, -2000);
        assert_eq!(diff.currency, "USD");
        for change in 0..7 {
            let mut bad = draft.clone();
            let second = &mut bad.observations[1];
            match change {
                0 => second.price = Fact::Unknown("Not supplied".into()),
                1 => second.terms.inclusions = Fact::Unknown("Not supplied".into()),
                2 => second.terms.cancellation_and_changes = known("refundable"),
                3 => {
                    if let Fact::Known(p) = &mut second.price {
                        p.currency = "EUR".into();
                    }
                }
                4 => {
                    if let Fact::Known(p) = &mut second.price {
                        p.minor_digits = 0;
                    }
                }
                5 => {
                    if let Fact::Known(p) = &mut second.price {
                        p.basis = "per night".into();
                    }
                }
                _ => second.context.dates = Fact::Unknown("not supplied".into()),
            }
            assert!(compare(&scope(), &bad, &bad.sources, "hotel-1", "hotel-2", 110).is_err());
        }
        assert!(compare(&scope(), &draft, &draft.sources, "hotel-1", "hotel-1", 110).is_err());
        let mut current = draft.sources.clone();
        current[0].revision += 1;
        assert!(compare(&scope(), &draft, &current, "hotel-1", "hotel-2", 110).is_err());
    }

    #[test]
    fn destination_and_flight_records_keep_category_specific_unknowns() {
        for category in [Category::Destination, Category::Flight] {
            let mut draft = fixture();
            draft.sources[0].request.category = category;
            draft.observations[0].details = match category {
                Category::Destination => Details::Destination {
                    name: "Synthetic City".into(),
                    findings: "Supplied synthetic destination description".into(),
                },
                Category::Flight => Details::Flight {
                    carrier: Fact::Unknown("Not supplied".into()),
                    flight_numbers: Fact::Unknown("Not supplied".into()),
                    schedule_and_clock_basis: Fact::Unknown("Not supplied".into()),
                },
                _ => unreachable!(),
            };
            draft.observations[0].price = Fact::Unknown("No price observed".into());
            draft.observations[0].observed_at =
                Fact::Unknown("Source did not supply observation time".into());
            draft.validate(&scope(), 110).unwrap();
            let inspection = inspect(&draft);
            assert_eq!(inspection.unknown_price_ids, ["hotel-1"]);
            assert_eq!(inspection.unknown_observation_time_ids, ["hotel-1"]);
        }
    }

    #[test]
    fn rejects_duplicates_bounds_noncanonical_dates_and_empty_unknowns() {
        for change in 0..8 {
            let mut draft = fixture();
            match change {
                0 => draft.sources.push(draft.sources[0].clone()),
                1 => draft.observations.push(draft.observations[0].clone()),
                2 => draft.sources = vec![draft.sources[0].clone(); MAX_SOURCES + 1],
                3 => draft.observations = vec![draft.observations[0].clone(); MAX_OBSERVATIONS + 1],
                4 => {
                    draft.sources[0].request.context.dates = Fact::Known(Dates {
                        start: "2027-02-29".into(),
                        end: "2027-03-01".into(),
                        basis: "civil".into(),
                    })
                }
                5 => draft.observations[0].price = Fact::Unknown(String::new()),
                6 => {
                    if let Fact::Known(p) = &mut draft.observations[0].price {
                        p.minor_digits = 5;
                    }
                }
                _ => draft.sources[0].text = "x".repeat(8193),
            }
            assert!(draft.validate(&scope(), 110).is_err());
        }
        assert!(Draft::from_json(&scope(), &" ".repeat(MAX_JSON_BYTES + 1), 110).is_err());
    }
}
