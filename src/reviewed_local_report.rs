//! Reviewed local document projections. No execution, transmission or provider access.
#[path = "gift_occasion_reminder.rs"]
pub mod gift_occasion_reminder;
use crate::{
    app::State,
    document_block_model::{BlockKind, Document, DocumentBlock},
    structured_store::{self, Content, Record},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Meeting,
    Invoice,
    Product,
    Grocery,
    Bill,
    Itinerary,
    Campaign,
    Sales,
    CustomerResponse,
    OrderReturn,
    EventLogistics,
    InsuranceTerms,
    LearningPlan,
    MealPlan,
    FitnessObservations,
    GiftPlan,
    AppointmentPlan,
    TravelOptions,
    InventoryObservations,
    ExpenseObservations,
    HouseholdObservations,
    HabitObservations,
}
impl Kind {
    pub const ALL: &'static [Self] = &[
        Self::Meeting,
        Self::Invoice,
        Self::Product,
        Self::Grocery,
        Self::Bill,
        Self::Itinerary,
        Self::Campaign,
        Self::Sales,
        Self::CustomerResponse,
        Self::OrderReturn,
        Self::EventLogistics,
        Self::InsuranceTerms,
        Self::LearningPlan,
        Self::MealPlan,
        Self::FitnessObservations,
        Self::GiftPlan,
        Self::AppointmentPlan,
        Self::TravelOptions,
        Self::InventoryObservations,
        Self::ExpenseObservations,
        Self::HouseholdObservations,
        Self::HabitObservations,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Meeting => "Meeting notes and action items",
            Self::Invoice => "Local invoice draft",
            Self::Product => "Local product comparison",
            Self::Grocery => "Local grocery aggregation",
            Self::Bill => "Local bill comparison",
            Self::Itinerary => "Local itinerary draft",
            Self::Campaign => "Local campaign performance",
            Self::Sales => "Local sales performance",
            Self::CustomerResponse => "Local customer response preparation",
            Self::OrderReturn => "Local order and return observations",
            Self::EventLogistics => "Local event logistics draft",
            Self::InsuranceTerms => "Local insurance term organization",
            Self::LearningPlan => "Local learning plan",
            Self::MealPlan => "Local meal and grocery plan",
            Self::FitnessObservations => "Local fitness activity observations",
            Self::GiftPlan => "Local gift and occasion plan",
            Self::AppointmentPlan => "Local appointment preparation",
            Self::TravelOptions => "Local travel option observations",
            Self::InventoryObservations => "Local inventory observations",
            Self::ExpenseObservations => "Local expense observations",
            Self::HouseholdObservations => "Local household responsibilities",
            Self::HabitObservations => "Local habit observations",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Meeting => "meeting",
            Self::Invoice => "invoice",
            Self::Product => "product",
            Self::Grocery => "grocery",
            Self::Bill => "bill",
            Self::Itinerary => "itinerary",
            Self::Campaign => "campaign",
            Self::Sales => "sales",
            Self::CustomerResponse => "customer_response",
            Self::OrderReturn => "order_return",
            Self::EventLogistics => "event_logistics",
            Self::InsuranceTerms => "insurance_terms",
            Self::LearningPlan => "learning_plan",
            Self::MealPlan => "meal_plan",
            Self::FitnessObservations => "fitness_observations",
            Self::GiftPlan => "gift_plan",
            Self::AppointmentPlan => "appointment_plan",
            Self::TravelOptions => "travel_options",
            Self::InventoryObservations => "inventory_observations",
            Self::ExpenseObservations => "expense_observations",
            Self::HouseholdObservations => "household_observations",
            Self::HabitObservations => "habit_observations",
        }
    }
    pub fn guidance(self) -> &'static str {
        match self {
            Self::HabitObservations => {
                "JSON: start/as_of (inclusive YYYY-MM-DD, at most 366 days), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: habit_alias, date, status (done/not_done/planned/unknown), note (or null). Unique habit/date pairs. Count selected supplied statuses, dates without selected evidence and consecutive supplied done dates. No inferred failures, health advice, completion mutation or reminders."
            }
            Self::HouseholdObservations => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: responsibility_alias, assignee_alias (or null), due (YYYY-MM-DD or null), status (pending/active/done/blocked/unknown), note (or null). Unique responsibility aliases. Supplied status and due-date comparisons only; unknown assignee stays unknown. No actual assignment, completion, reminder or dispatch."
            }
            Self::ExpenseObservations => {
                "JSON: start/end (inclusive YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: entry_alias, date, category, currency, direction (expense/refund), amount_minor (nonnegative integer or null), note (or null). Unique entry aliases. Separate currency/category subtotals; unknown entries remain unknown. No bank verification, tax classification, financial advice or payment."
            }
            Self::InventoryObservations => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: item_alias, location_alias, unit, observed (YYYY-MM-DD), quantity, threshold (nonnegative integer or null). Group same item/location/unit, reject duplicate observation dates, show supplied chronology, latest quantity and delta only for adjacent observations with known quantities. No live inventory, demand forecast, alerts, reorder or purchases."
            }
            Self::TravelOptions => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: option_alias, category (flight/lodging/transport/other), comparison_group (same intended scope), description, observed (YYYY-MM-DD), currency, total_minor (integer or null), terms (supplied text or null), questions (supplied text or null). Group exact category/scope/currency only; unknown costs not zero. No live lookup, availability, ranking across unlike options, booking or payment."
            }
            Self::AppointmentPlan => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: appointment_alias, date (YYYY-MM-DD or null), clock_basis (string or null), start/end (both HH:MM or null), status (proposed/confirmed/cancelled/unknown), preparation (supplied note or null), questions (supplied text or null). Supplied status only; no booking, medical advice, reminders or sending."
            }
            Self::GiftPlan => {
                "JSON: as_of (YYYY-MM-DD), occasion_alias, occasion_date, budget_currency, budget_minor (nonnegative integer or null), sources (1–20 complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: option_alias, description, currency, cost_minor (nonnegative integer or null), lead_days (0–365 or null), note (or null). Compare only same currency with supplied budget; calculate latest planning date from supplied lead days. No current price, availability, delivery promise, reminder scheduling or purchase."
            }
            Self::FitnessObservations => {
                "JSON: start/end (inclusive YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: activity_alias, date, activity, planned_minutes, observed_minutes (nonnegative integers or null). Distinct activity aliases; only supplied durations and signed differences. Missing durations unknown; no inferred activity completion, calorie, health or training advice, device access or scheduling."
            }
            Self::MealPlan => {
                "JSON: recipes (1–12 exact complete owned JSON blocks [{source_id,block_id,excerpt}]), meals (1–20 [{date,slot,recipe_alias,batches}]). Each recipe block: recipe_alias, servings_per_batch (1–100), ingredients [{name,unit,quantity (nonnegative integer or null)}]. Whole batches 1–10 only; sum exact ingredient/unit pairs with checked arithmetic. Missing quantities unknown; no unit conversion, nutrition, allergy assurance, purchasing or scheduling."
            }
            Self::LearningPlan => {
                "JSON: goal, daily_minutes (1–720), sources (1–20 complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: lesson_alias, activity, minutes (positive integer or null), prerequisites (lesson aliases), self_check (supplied question or null). Order only the explicit dependencies, reject cycles/missing prerequisites, show known minute subtotal and unknowns. No automatic scheduling, instruction generation, grading or mastery claim."
            }
            Self::InsuranceTerms => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]). Each block: option_alias, policy_type, observed (YYYY-MM-DD), currency, premium_minor (nonnegative integer or null), premium_period (month/year/one_time or null), deductible_minor (nonnegative integer or null), coverage_excerpt, exclusions_excerpt, questions (strings or null). Supplied terms only; no eligibility, adequacy, recommendation, coverage verification or policy change."
            }
            Self::EventLogistics => {
                "JSON: event_alias, event_date (YYYY-MM-DD), clock_basis (explicit local label), sources (1–20 exact complete owned JSON blocks [{source_id,block_id,excerpt}]), invitation_draft (supplied text or null). Each block: task_alias, resource_alias (or null), start/end (both HH:MM or null), status (planned/ready/blocked/unknown), note (or null). Flag overlapping time windows only for same explicit resource; unknown times/resources stay unknown. No attendance claims, calendar write, booking or invitation sending."
            }
            Self::OrderReturn => {
                "JSON: as_of (YYYY-MM-DD), sources (1–20 exact complete owned JSON blocks) [{source_id,block_id,excerpt}]. Each block: order_alias, merchant_alias, observed (YYYY-MM-DD), currency, status (ordered/shipped/delivered/return_requested/returned/cancelled/unknown), expected_delivery, return_deadline (dates or null), refund_requested_minor, refund_received_minor (nonnegative integer or null). No real tracking IDs, credentials, merchant lookup, eligibility, return initiation, or payment."
            }
            Self::CustomerResponse => {
                "JSON: case_ref (nonsecret alias), issue {source_id,block_id,excerpt}, evidence (0–12 exact selected excerpts with same fields), response_draft (explicitly supplied, not verified), open_questions (0–12 strings). Select only owned document excerpts; no names/contact details required, no external lookup, auto-response, send, refund or promise execution."
            }
            Self::Sales => {
                "Select exact complete JSON observation blocks from owned structured documents. Input rows: source_id, block_id, excerpt (entire block). Each block: segment, currency, prior/current {start,end,gross_minor,refund_minor,cost_minor,orders}, inclusive dates and nonnegative integers or null. No cross-currency or cross-segment totals, live CRM, forecast, tax or payment. Missing inputs remain unknown."
            }
            Self::Campaign => {
                "JSON rows: campaign, channel, start/end (inclusive YYYY-MM-DD), currency, spend_minor, impressions, clicks, conversions, attributed_revenue_minor (each nonnegative integer or null). Rows for the same campaign/channel must not overlap. Rates require supplied numerator and positive denominator. No inferred attribution, live ad access, forecasts or campaign changes."
            }
            Self::Itinerary => {
                "JSON rows: date (YYYY-MM-DD), destination, activity, clock_basis (user label or null), start/end (both HH:MM or both null), cost_minor (nonnegative integer or null), currency (uppercase code or null). Known times require a clock basis and same-day end after start. Compare overlaps only within the same date and exact clock basis. All activities unconfirmed; no bookings, routing or time-zone conversion."
            }
            Self::Bill => {
                "JSON rows: account (nonsecret nickname), currency, prior {start,end,amount_minor}, current {start,end,amount_minor}, increase_threshold_minor (positive integer or null). Dates inclusive YYYY-MM-DD; periods ordered and nonoverlapping. Amounts nonnegative integer minor units or null. Only explicit same-account/currency comparisons; no inferred cause or savings."
            }
            Self::Grocery => {
                "JSON rows: recipe, name, unit, quantity (nonnegative integer or null for unknown). Exact name/unit pairs only. No conversion, serving scaling or nutrition estimates. Include every supplied ingredient row; repeated rows are added."
            }
            Self::Product => {
                "JSON rows: name, group, currency, unit, price_minor (or null), specs (or null), quantity (or null), source_id, block_id, excerpt. Group/currency/unit must match for price comparison; quantity is preparation only. All observations user-supplied, not verified current prices."
            }
            Self::Invoice => {
                "JSON: invoice_ref, seller, customer, currency, issue_date, optional due_date, lines [{description,quantity,unit_minor}], optional tax_minor. Nonnegative integer minor units; positive integer quantity. Tax is unknown when omitted. No issuance or payment."
            }
            Self::Meeting => {
                "JSON: source_id, excerpts [{block_id,text}], actions [{text,role,due}]. Exact source excerpts; role and ISO civil due date optional. User action items only, no assignments."
            }
        }
    }
    pub fn example(self) -> &'static str {
        match self {
            Self::HabitObservations => {
                r#"{"start":"2027-03-01","as_of":"2027-03-07","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"habit_alias\":\"Example habit\",\"date\":\"2027-03-02\",\"status\":\"done\",\"note\":null}"}]}"#
            }
            Self::HouseholdObservations => {
                r#"{"as_of":"2027-03-01","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"responsibility_alias\":\"Example task\",\"assignee_alias\":null,\"due\":\"2027-03-02\",\"status\":\"pending\",\"note\":null}"}]}"#
            }
            Self::ExpenseObservations => {
                r#"{"start":"2027-03-01","end":"2027-03-31","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"entry_alias\":\"Example entry\",\"date\":\"2027-03-02\",\"category\":\"Supplies\",\"currency\":\"USD\",\"direction\":\"expense\",\"amount_minor\":1200,\"note\":null}"}]}"#
            }
            Self::InventoryObservations => {
                r#"{"as_of":"2027-03-01","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"item_alias\":\"Example item\",\"location_alias\":\"Shelf A\",\"unit\":\"each\",\"observed\":\"2027-02-20\",\"quantity\":5,\"threshold\":3}"}]}"#
            }
            Self::TravelOptions => {
                r#"{"as_of":"2027-03-01","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"option_alias\":\"Example stay\",\"category\":\"lodging\",\"comparison_group\":\"Same two-night stay\",\"description\":\"Supplied lodging option\",\"observed\":\"2027-02-20\",\"currency\":\"USD\",\"total_minor\":20000,\"terms\":null,\"questions\":\"Verify taxes and cancellation terms\"}"}]}"#
            }
            Self::AppointmentPlan => {
                r#"{"as_of":"2027-03-01","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"appointment_alias\":\"Example visit\",\"date\":\"2027-03-02\",\"clock_basis\":\"Example local clock\",\"start\":\"09:00\",\"end\":\"09:30\",\"status\":\"proposed\",\"preparation\":null,\"questions\":\"Confirm arrival instructions\"}"}]}"#
            }
            Self::GiftPlan => {
                r#"{"as_of":"2027-03-01","occasion_alias":"Example occasion","occasion_date":"2027-03-15","budget_currency":"USD","budget_minor":5000,"sources":[{"source_id":1,"block_id":1,"excerpt":"{\"option_alias\":\"Example gift\",\"description\":\"Supplied gift idea\",\"currency\":\"USD\",\"cost_minor\":3000,\"lead_days\":7,\"note\":null}"}]}"#
            }
            Self::FitnessObservations => {
                r#"{"start":"2027-03-01","end":"2027-03-07","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"activity_alias\":\"Example session\",\"date\":\"2027-03-02\",\"activity\":\"Walk\",\"planned_minutes\":30,\"observed_minutes\":null}"}]}"#
            }
            Self::MealPlan => {
                r#"{"recipes":[{"source_id":1,"block_id":1,"excerpt":"{\"recipe_alias\":\"Example rice\",\"servings_per_batch\":2,\"ingredients\":[{\"name\":\"rice\",\"unit\":\"g\",\"quantity\":150}]}"}],"meals":[{"date":"2027-03-01","slot":"dinner","recipe_alias":"Example rice","batches":2}]}"#
            }
            Self::LearningPlan => {
                r#"{"goal":"Review example material","daily_minutes":60,"sources":[{"source_id":1,"block_id":1,"excerpt":"{\"lesson_alias\":\"Basics\",\"activity\":\"Review the supplied notes\",\"minutes\":30,\"prerequisites\":[],\"self_check\":\"Explain the main idea in your own words\"}"}]}"#
            }
            Self::InsuranceTerms => {
                r#"{"as_of":"2027-03-01","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"option_alias\":\"Example option\",\"policy_type\":\"Example category\",\"observed\":\"2027-02-20\",\"currency\":\"USD\",\"premium_minor\":12000,\"premium_period\":\"month\",\"deductible_minor\":null,\"coverage_excerpt\":\"Supplied coverage description\",\"exclusions_excerpt\":null,\"questions\":\"Confirm exclusions with provider\"}"}]}"#
            }
            Self::EventLogistics => {
                r#"{"event_alias":"Example event","event_date":"2027-03-01","clock_basis":"Example local clock","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"task_alias\":\"Setup\",\"resource_alias\":\"Room A\",\"start\":\"09:00\",\"end\":\"10:00\",\"status\":\"planned\",\"note\":null}"}],"invitation_draft":"Please save the proposed date; details are not confirmed."}"#
            }
            Self::OrderReturn => {
                r#"{"as_of":"2027-02-10","sources":[{"source_id":1,"block_id":1,"excerpt":"{\"order_alias\":\"Example order\",\"merchant_alias\":\"Example merchant\",\"observed\":\"2027-02-01\",\"currency\":\"USD\",\"status\":\"delivered\",\"expected_delivery\":\"2027-02-01\",\"return_deadline\":\"2027-03-01\",\"refund_requested_minor\":null,\"refund_received_minor\":null}"}]}"#
            }
            Self::CustomerResponse => {
                r#"{"case_ref":"Example case","issue":{"source_id":1,"block_id":1,"excerpt":"Example issue excerpt"},"evidence":[],"response_draft":"Thank you for the note. We will review the supplied information before deciding next steps.","open_questions":["What additional evidence is needed?"]}"#
            }
            Self::Sales => {
                r#"[{"source_id":1,"block_id":1,"excerpt":"{\"segment\":\"Example\",\"currency\":\"USD\",\"prior\":{\"start\":\"2027-01-01\",\"end\":\"2027-01-31\",\"gross_minor\":10000,\"refund_minor\":1000,\"cost_minor\":4000,\"orders\":10},\"current\":{\"start\":\"2027-02-01\",\"end\":\"2027-02-28\",\"gross_minor\":12000,\"refund_minor\":500,\"cost_minor\":4500,\"orders\":12}}"}]"#
            }
            Self::Campaign => {
                r#"[{"campaign":"Example launch","channel":"Example channel","start":"2027-01-01","end":"2027-01-31","currency":"USD","spend_minor":10000,"impressions":1000,"clicks":50,"conversions":5,"attributed_revenue_minor":25000}]"#
            }
            Self::Itinerary => {
                r#"[{"date":"2027-03-01","destination":"Example town","activity":"Museum visit","clock_basis":"Example local clock","start":"10:00","end":"11:30","cost_minor":null,"currency":"USD"},{"date":"2027-03-01","destination":"Example town","activity":"Lunch","clock_basis":null,"start":null,"end":null,"cost_minor":null,"currency":null}]"#
            }
            Self::Bill => {
                r#"[{"account":"Example utility","currency":"USD","prior":{"start":"2027-01-01","end":"2027-01-31","amount_minor":8500},"current":{"start":"2027-02-01","end":"2027-02-28","amount_minor":10000},"increase_threshold_minor":1000}]"#
            }
            Self::Grocery => {
                r#"[{"recipe":"Example meal","name":"rice","unit":"g","quantity":250},{"recipe":"Another example","name":"rice","unit":"g","quantity":null}]"#
            }
            Self::Product => {
                r#"[{"name":"Example option","group":"Example product","currency":"USD","unit":"each","price_minor":null,"specs":null,"quantity":null,"source_id":1,"block_id":1,"excerpt":"Exact excerpt"}]"#
            }
            Self::Invoice => {
                r#"{"invoice_ref":"Example-1","seller":"Example seller","customer":"Example customer","currency":"USD","issue_date":"2027-01-01","due_date":null,"lines":[{"description":"Example service","quantity":2,"unit_minor":1500}],"tax_minor":null}"#
            }
            Self::Meeting => {
                r#"{"source_id":1,"excerpts":[{"block_id":1,"text":"Exact excerpt"}],"actions":[{"text":"Review next step","role":null,"due":null}]}"#
            }
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub id: i64,
    pub revision: i64,
    pub digest: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Review {
    pub bot: i64,
    pub chat: i64,
    pub kind: Kind,
    pub raw: String,
    pub title: String,
    pub content: Content,
    pub links: Vec<Link>,
}
fn valid(s: &str, max: usize, multi: bool) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.len() <= max
        && s.chars()
            .all(|c| !c.is_control() || (multi && matches!(c, '\n' | '\t')))
        && crate::intelligence::safe_identity(s)
}
fn date(s: &str) -> bool {
    s.parse::<jiff::civil::Date>()
        .is_ok_and(|d| d.to_string() == s && (1970..=2100).contains(&d.year()))
}
fn link(d: &Record) -> Link {
    Link {
        id: d.id,
        revision: d.revision,
        digest: crate::library::digest(d.content.encode().as_bytes()),
    }
}
fn exact_excerpt(docs: &[Record], id: i64, block: i64, excerpt: &str) -> rusqlite::Result<Link> {
    if !valid(excerpt, 2000, true) {
        return Err(invalid());
    }
    let doc = docs.iter().find(|d| d.id == id).ok_or_else(invalid)?;
    let Content::Document(d) = &doc.content else {
        return Err(invalid());
    };
    if !d
        .blocks
        .iter()
        .any(|b| b.id == block && b.text.contains(excerpt))
    {
        return Err(invalid());
    }
    Ok(link(doc))
}
fn reference(l: &Link) -> String {
    format!("Document #{} r{} · SHA-256 {}", l.id, l.revision, l.digest)
}
fn paragraph(blocks: &mut Vec<DocumentBlock>, text: String) {
    blocks.push(DocumentBlock {
        id: blocks.len() as i64 + 1,
        kind: BlockKind::Paragraph,
        text,
    });
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Excerpt {
    block_id: i64,
    text: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Action {
    text: String,
    role: Option<String>,
    due: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Meeting {
    source_id: i64,
    excerpts: Vec<Excerpt>,
    actions: Vec<Action>,
}
fn meeting(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    let m: Meeting = serde_json::from_str(raw).map_err(|_| invalid())?;
    if m.excerpts.is_empty() || m.excerpts.len() > 20 || m.actions.len() > 20 {
        return Err(invalid());
    }
    let mut links = vec![];
    let mut seen = std::collections::BTreeSet::new();
    paragraph(blocks,"Supplied meeting notes; selected quotations are unverified. No recording, transcription service or external assignment.".into());
    for e in m.excerpts {
        if !seen.insert((e.block_id, e.text.clone())) {
            return Err(invalid());
        }
        let l = exact_excerpt(docs, m.source_id, e.block_id, &e.text)?;
        paragraph(
            blocks,
            format!(
                "Selected excerpt · {} · block #{}\n{}",
                reference(&l),
                e.block_id,
                e.text
            ),
        );
        if !links.contains(&l) {
            links.push(l);
        }
    }
    paragraph(
        blocks,
        "User-entered action items (not inferred from source or assigned):".into(),
    );
    if m.actions.is_empty() {
        paragraph(blocks, "No action items supplied.".into());
    }
    for a in m.actions {
        if !valid(&a.text, 1000, true)
            || a.role.as_ref().is_some_and(|v| !valid(v, 120, false))
            || a.due.as_ref().is_some_and(|v| !date(v))
        {
            return Err(invalid());
        }
        paragraph(
            blocks,
            format!(
                "{}\nResponsible role: {}\nCivil due date: {}",
                a.text,
                a.role.as_deref().unwrap_or("Not supplied"),
                a.due.as_deref().unwrap_or("Not supplied")
            ),
        );
    }
    Ok(links)
}
fn currency(s: &str) -> bool {
    s.len() == 3 && s.bytes().all(|b| b.is_ascii_uppercase())
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InvoiceLine {
    description: String,
    quantity: i64,
    unit_minor: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Invoice {
    invoice_ref: String,
    seller: String,
    customer: String,
    currency: String,
    issue_date: String,
    due_date: Option<String>,
    lines: Vec<InvoiceLine>,
    tax_minor: Option<i64>,
}
fn invoice(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    let v: Invoice = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !valid(&v.invoice_ref, 80, false)
        || !valid(&v.seller, 160, false)
        || !valid(&v.customer, 160, false)
        || !currency(&v.currency)
        || !date(&v.issue_date)
        || v.due_date
            .as_ref()
            .is_some_and(|d| !date(d) || d < &v.issue_date)
        || v.lines.is_empty()
        || v.lines.len() > 40
        || v.tax_minor.is_some_and(|n| n < 0)
    {
        return Err(invalid());
    }
    paragraph(
        blocks,
        format!(
            "UNISSUED LOCAL INVOICE DRAFT — supplied labels and amounts, not verified billing or tax advice. No delivery, settlement or payment.\nReference: {}\nSeller: {}\nCustomer: {}\nCurrency label: {} (integer minor units; no currency conversion)\nIssue date (proposed): {}\nDue date: {}",
            v.invoice_ref,
            v.seller,
            v.customer,
            v.currency,
            v.issue_date,
            v.due_date.as_deref().unwrap_or("Not supplied")
        ),
    );
    let mut subtotal = 0i64;
    for (i, l) in v.lines.iter().enumerate() {
        if !valid(&l.description, 500, true) || l.quantity <= 0 || l.unit_minor < 0 {
            return Err(invalid());
        }
        let total = l.quantity.checked_mul(l.unit_minor).ok_or_else(invalid)?;
        subtotal = subtotal.checked_add(total).ok_or_else(invalid)?;
        paragraph(
            blocks,
            format!(
                "Line {} · {}\nQuantity: {} · Unit minor units: {} · Line total minor units: {}",
                i + 1,
                l.description,
                l.quantity,
                l.unit_minor,
                total
            ),
        );
    }
    let totals = match v.tax_minor {
        Some(t) => format!(
            "Subtotal minor units: {subtotal}\nSupplied tax minor units: {t}\nTotal including supplied tax minor units: {}",
            subtotal.checked_add(t).ok_or_else(invalid)?
        ),
        None => format!(
            "Subtotal minor units: {subtotal}\nTax: Unknown (not supplied)\nTotal including tax: Unknown"
        ),
    };
    paragraph(blocks, totals);
    Ok(vec![])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProductObservation {
    name: String,
    group: String,
    currency: String,
    unit: String,
    price_minor: Option<i64>,
    specs: Option<String>,
    quantity: Option<i64>,
    source_id: i64,
    block_id: i64,
    excerpt: String,
}
fn product(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let rows: Vec<ProductObservation> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if rows.is_empty() || rows.len() > 20 {
        return Err(invalid());
    }
    let mut groups: BTreeMap<(&str, &str, &str), Vec<i64>> = BTreeMap::new();
    let mut cart: BTreeMap<&str, (i64, usize)> = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut links = vec![];
    paragraph(blocks,"LOCAL COMPARISON — user-supplied observations and exact source quotations, not independently verified. No live prices, availability, recommendations, checkout or reservation. Comparison groups are user labels, not verified product equivalence.".into());
    for r in &rows {
        if !valid(&r.name, 160, false)
            || !valid(&r.group, 100, false)
            || !currency(&r.currency)
            || !valid(&r.unit, 64, false)
            || r.price_minor.is_some_and(|p| p < 0)
            || r.quantity.is_some_and(|q| q <= 0)
            || r.specs.as_ref().is_some_and(|v| !valid(v, 1000, true))
            || !seen.insert((&r.name, &r.group, &r.currency, &r.unit))
        {
            return Err(invalid());
        }
        let l = exact_excerpt(docs, r.source_id, r.block_id, &r.excerpt)?;
        if !links.contains(&l) {
            links.push(l.clone());
        }
        let values = groups.entry((&r.group, &r.currency, &r.unit)).or_default();
        if let Some(p) = r.price_minor {
            values.push(p);
        }
        let mut line = "Not selected".to_owned();
        if let Some(q) = r.quantity {
            let total = cart.entry(&r.currency).or_default();
            if let Some(p) = r.price_minor {
                let cost = q.checked_mul(p).ok_or_else(invalid)?;
                total.0 = total.0.checked_add(cost).ok_or_else(invalid)?;
                line = format!("Quantity {q}; estimated line subtotal {cost} minor units");
            } else {
                total.1 += 1;
                line = format!("Quantity {q}; subtotal unknown");
            }
        }
        paragraph(
            blocks,
            format!(
                "Option: {}\nUser comparison group: {} · Currency: {} · Price unit: {}\nSupplied price minor units: {}\nSupplied specifications: {}\nLocal selection: {}\nSelected source: {} · block #{}\n{}",
                r.name,
                r.group,
                r.currency,
                r.unit,
                r.price_minor
                    .map(|n| n.to_string())
                    .unwrap_or("Unknown".into()),
                r.specs.as_deref().unwrap_or("Unknown"),
                line,
                reference(&l),
                r.block_id,
                r.excerpt
            ),
        );
    }
    for ((group, cur, unit), values) in groups {
        let text = if values.len() >= 2 {
            format!(
                "Known observed range: {}–{} minor units ({} known prices)",
                values.iter().min().unwrap(),
                values.iter().max().unwrap(),
                values.len()
            )
        } else {
            "Insufficient known prices for a range".into()
        };
        paragraph(
            blocks,
            format!(
                "Group {group} · {cur} · {unit}: {text}. Unknowns excluded; no cross-group comparison."
            ),
        );
    }
    if cart.is_empty() {
        paragraph(blocks, "No local purchase quantities selected.".into());
    }
    for (cur, (known, missing)) in cart {
        paragraph(
            blocks,
            format!(
                "Local preparation subtotal · {cur}: known selected subtotal {known} minor units; {missing} selected line(s) unknown. Complete subtotal: {}. Taxes, shipping and fees not assessed; no order placed.",
                if missing == 0 {
                    known.to_string()
                } else {
                    "Unknown".into()
                }
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GroceryRow {
    recipe: String,
    name: String,
    unit: String,
    quantity: Option<i64>,
}
fn grocery(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    use crate::meal_grocery::{self, Ingredient};
    use std::collections::{BTreeMap, BTreeSet};
    let rows: Vec<GroceryRow> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if rows.is_empty() || rows.len() > meal_grocery::MAX_INGREDIENTS {
        return Err(invalid());
    }
    let mut known = vec![];
    let mut counts: BTreeMap<(String, String), (usize, usize)> = BTreeMap::new();
    let mut units: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut supplied = vec![];
    for r in &rows {
        if !valid(&r.recipe, 120, false)
            || !valid(&r.name, meal_grocery::MAX_LABEL_BYTES, false)
            || !valid(&r.unit, meal_grocery::MAX_LABEL_BYTES, false)
            || r.quantity.is_some_and(|n| n < 0)
        {
            return Err(invalid());
        }
        let count = counts.entry((r.name.clone(), r.unit.clone())).or_default();
        count.0 += 1;
        units.entry(&r.name).or_default().insert(&r.unit);
        if let Some(quantity) = r.quantity {
            known.push(Ingredient {
                name: r.name.clone(),
                unit: r.unit.clone(),
                quantity,
            });
        } else {
            count.1 += 1;
        }
        supplied.push(format!(
            "{} · {} · {} · {}",
            r.recipe,
            r.name,
            r.unit,
            r.quantity
                .map(|n| n.to_string())
                .unwrap_or("Unknown".into())
        ));
    }
    let sums = meal_grocery::combine(&known)
        .map_err(|_| invalid())?
        .into_iter()
        .map(|v| ((v.name, v.unit), v.quantity))
        .collect::<BTreeMap<_, _>>();
    paragraph(blocks,"LOCAL GROCERY LIST — user-supplied recipe rows only. Repeated rows are additive. Exact case-sensitive name/unit pairs; no unit conversion, serving adjustment, nutrition estimate or purchase. Missing quantities are not assumed zero.".into());
    let mut totals = vec![];
    for ((name, unit), (count, missing)) in counts {
        let sum = sums.get(&(name.clone(), unit.clone()));
        let known_text = sum.map(|n| n.to_string()).unwrap_or("None supplied".into());
        let total = if missing == 0 {
            known_text.clone()
        } else {
            "Unknown".into()
        };
        totals.push(format!("{name} · {unit}: known subtotal {known_text}; {missing}/{count} quantities unknown; complete quantity {total}.{}",if units.get(name.as_str()).is_some_and(|v|v.len()>1){" Multiple unit labels for this ingredient; kept separate."}else{""}));
    }
    paragraph(
        blocks,
        format!("Aggregated grocery quantities\n{}", totals.join("\n")),
    );
    paragraph(
        blocks,
        format!(
            "Exact supplied recipe rows (not verified recipes)\n{}",
            supplied.join("\n")
        ),
    );
    Ok(vec![])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BillPeriod {
    start: String,
    end: String,
    amount_minor: Option<i64>,
}
impl BillPeriod {
    fn valid(&self) -> bool {
        date(&self.start)
            && date(&self.end)
            && self.start <= self.end
            && !self.amount_minor.is_some_and(|v| v < 0)
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct BillRow {
    account: String,
    currency: String,
    prior: BillPeriod,
    current: BillPeriod,
    increase_threshold_minor: Option<i64>,
}
fn bill(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    let rows: Vec<BillRow> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if rows.is_empty() || rows.len() > 40 {
        return Err(invalid());
    }
    let mut seen = std::collections::BTreeSet::new();
    paragraph(blocks,"LOCAL BILL COMPARISON — supplied account nicknames and period totals only; no provider or bank retrieval, inferred cause, recurring monitoring, payment or guaranteed savings. Dates inclusive. Amount differences are not normalized for period duration, consumption, fees or rate changes. Currency labels are user-supplied; no conversion.".into());
    let mut increased = 0;
    let mut decreased = 0;
    let mut unchanged = 0;
    let mut unknown = 0;
    let mut flagged = 0;
    for r in rows {
        if !valid(&r.account, 120, false)
            || !currency(&r.currency)
            || !r.prior.valid()
            || !r.current.valid()
            || r.prior.end >= r.current.start
            || r.increase_threshold_minor.is_some_and(|v| v <= 0)
            || !seen.insert((r.account.clone(), r.currency.clone()))
        {
            return Err(invalid());
        }
        let delta = match (r.prior.amount_minor, r.current.amount_minor) {
            (Some(a), Some(b)) => Some(b.checked_sub(a).ok_or_else(invalid)?),
            _ => None,
        };
        let (direction, threshold) = match delta {
            None => {
                unknown += 1;
                ("Unknown comparison", "Not assessed: missing amount")
            }
            Some(d) => {
                let direction = if d > 0 {
                    increased += 1;
                    "Increased"
                } else if d < 0 {
                    decreased += 1;
                    "Decreased"
                } else {
                    unchanged += 1;
                    "Unchanged"
                };
                let threshold = match r.increase_threshold_minor {
                    None => "No threshold supplied",
                    Some(t) if d >= t => {
                        flagged += 1;
                        "Meets supplied increase threshold"
                    }
                    Some(_) => "Below supplied increase threshold",
                };
                (direction, threshold)
            }
        };
        let amount = |n: Option<i64>| n.map(|v| v.to_string()).unwrap_or_else(|| "Unknown".into());
        paragraph(
            blocks,
            format!(
                "{} · {} (integer minor units)\nPrior: {} through {} · {}\nCurrent: {} through {} · {}\nDifference (current minus prior): {} · {}\nIncrease threshold: {} · {}",
                r.account,
                r.currency,
                r.prior.start,
                r.prior.end,
                amount(r.prior.amount_minor),
                r.current.start,
                r.current.end,
                amount(r.current.amount_minor),
                amount(delta),
                direction,
                amount(r.increase_threshold_minor),
                threshold
            ),
        );
    }
    paragraph(
        blocks,
        format!(
            "Comparisons: {increased} increased · {decreased} decreased · {unchanged} unchanged · {unknown} unknown. {flagged} meet an explicitly supplied increase threshold. No cross-account or cross-currency total; no diagnosis of unexpected increases."
        ),
    );
    Ok(vec![])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ItineraryRow {
    date: String,
    destination: String,
    activity: String,
    clock_basis: Option<String>,
    start: Option<String>,
    end: Option<String>,
    cost_minor: Option<i64>,
    currency: Option<String>,
}
fn clock(s: &str) -> Option<u16> {
    let b = s.as_bytes();
    if b.len() != 5 || b[2] != b':' || ![b[0], b[1], b[3], b[4]].iter().all(u8::is_ascii_digit) {
        return None;
    }
    let h = u16::from(b[0] - b'0') * 10 + u16::from(b[1] - b'0');
    let m = u16::from(b[3] - b'0') * 10 + u16::from(b[4] - b'0');
    (h < 24 && m < 60).then_some(h * 60 + m)
}
fn itinerary(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let rows: Vec<ItineraryRow> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if rows.is_empty() || rows.len() > 40 {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut intervals = Vec::new();
    let mut costs: BTreeMap<&str, (i64, usize, usize)> = BTreeMap::new();
    let mut no_currency = 0usize;
    for r in &rows {
        if !date(&r.date)
            || !valid(&r.destination, 120, false)
            || !valid(&r.activity, 300, false)
            || r.clock_basis.as_ref().is_some_and(|v| !valid(v, 80, false))
            || r.currency.as_ref().is_some_and(|v| !currency(v))
            || r.cost_minor.is_some_and(|v| v < 0 || r.currency.is_none())
            || !seen.insert((
                &r.date,
                &r.destination,
                &r.activity,
                &r.clock_basis,
                &r.start,
                &r.end,
            ))
        {
            return Err(invalid());
        }
        let interval = match (&r.start, &r.end, &r.clock_basis) {
            (Some(a), Some(b), Some(_)) => {
                let start = clock(a).ok_or_else(invalid)?;
                let end = clock(b).ok_or_else(invalid)?;
                if end <= start {
                    return Err(invalid());
                }
                Some((start, end))
            }
            (None, None, _) => None,
            _ => return Err(invalid()),
        };
        intervals.push(interval);
        if let Some(cur) = r.currency.as_deref() {
            let entry = costs.entry(cur).or_default();
            if let Some(v) = r.cost_minor {
                entry.0 = entry.0.checked_add(v).ok_or_else(invalid)?;
                entry.1 += 1;
            } else {
                entry.2 += 1;
            }
        } else {
            no_currency += 1;
        }
    }
    let mut overlaps = vec![Vec::new(); rows.len()];
    let mut conflicts = 0usize;
    let mut assessed = 0usize;
    let mut unassessed = 0usize;
    for (i, a) in rows.iter().enumerate() {
        for (j, b) in rows.iter().enumerate().skip(i + 1) {
            if a.date != b.date {
                continue;
            }
            match (intervals[i], intervals[j]) {
                (Some((sa, ea)), Some((sb, eb))) if a.clock_basis == b.clock_basis => {
                    assessed += 1;
                    if sa < eb && sb < ea {
                        conflicts += 1;
                        overlaps[i].push(j + 1);
                        overlaps[j].push(i + 1);
                    }
                }
                _ => unassessed += 1,
            }
        }
    }
    paragraph(blocks,"UNCONFIRMED LOCAL ITINERARY DRAFT — user-supplied activities only. Dates are civil labels; clock bases are user labels, not validated time zones. Sorted by date, clock basis and supplied start, not by a global timeline. Only same-day same-clock intervals compared; touching endpoints do not overlap. No booking, maps, travel times, availability, prices or time-zone conversion verified.".into());
    paragraph(
        blocks,
        format!(
            "Same-day pairs: {assessed} compared; {conflicts} overlap(s); {unassessed} unassessed due to missing times or differing clock labels. Cross-day pairs not assessed. No overlap is not proof of feasibility."
        ),
    );
    let mut order = (0..rows.len()).collect::<Vec<_>>();
    order.sort_by_key(|&i| {
        (
            &rows[i].date,
            &rows[i].clock_basis,
            intervals[i].is_none(),
            intervals[i].map(|v| v.0),
            i,
        )
    });
    for i in order {
        let r = &rows[i];
        let time = match (&r.start, &r.end) {
            (Some(a), Some(b)) => format!("{a}–{b}"),
            _ => "Time not supplied".into(),
        };
        let cost = r
            .cost_minor
            .map(|v| v.to_string())
            .unwrap_or_else(|| "Unknown".into());
        let conflicts = if overlaps[i].is_empty() {
            "No assessed overlap".into()
        } else {
            format!(
                "Overlaps supplied row(s) {}",
                overlaps[i]
                    .iter()
                    .map(usize::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        };
        paragraph(
            blocks,
            format!(
                "Supplied row #{} · {} · {}\n{} · UNCONFIRMED\n{} · clock basis: {}\nCost: {} minor units · currency: {}\n{}",
                i + 1,
                r.date,
                r.destination,
                r.activity,
                time,
                r.clock_basis.as_deref().unwrap_or("Not supplied"),
                cost,
                r.currency.as_deref().unwrap_or("Not supplied"),
                conflicts
            ),
        );
    }
    for (cur, (sum, known, unknown)) in costs {
        paragraph(
            blocks,
            format!(
                "{cur}: known supplied cost subtotal {} minor units · {known} known / {unknown} unknown. Complete subtotal: {}. Not a quote or total trip cost.",
                if known == 0 {
                    "None supplied".into()
                } else {
                    sum.to_string()
                },
                if unknown == 0 {
                    sum.to_string()
                } else {
                    "Unknown".into()
                }
            ),
        );
    }
    if no_currency > 0 {
        paragraph(
            blocks,
            format!(
                "{no_currency} activity cost(s) unknown with no currency supplied; excluded from currency subtotals. No currency conversion."
            ),
        );
    }
    Ok(vec![])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CampaignRow {
    campaign: String,
    channel: String,
    start: String,
    end: String,
    currency: String,
    spend_minor: Option<i64>,
    impressions: Option<i64>,
    clicks: Option<i64>,
    conversions: Option<i64>,
    attributed_revenue_minor: Option<i64>,
}
fn ratio(a: Option<i64>, b: Option<i64>, scale: i128) -> String {
    match (a, b) {
        (Some(a), Some(b)) if b > 0 => {
            // Round to two decimal places using checked-domain integer arithmetic.
            let n = i128::from(a) * scale * 100;
            let d = i128::from(b);
            let rounded = (n + d / 2) / d;
            format!("{}.{:02}", rounded / 100, rounded % 100)
        }
        _ => "Unknown".into(),
    }
}
fn campaign(raw: &str, blocks: &mut Vec<DocumentBlock>) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeMap;
    let rows: Vec<CampaignRow> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if rows.is_empty() || rows.len() > 40 {
        return Err(invalid());
    }
    let mut periods: BTreeMap<(&str, &str), Vec<(&str, &str)>> = BTreeMap::new();
    let mut totals: BTreeMap<&str, [(i64, usize); 2]> = BTreeMap::new();
    paragraph(blocks,"LOCAL CAMPAIGN PERFORMANCE — supplied reporting rows, not verified ad-platform records. Dates inclusive; no overlapping periods for identical campaign/channel labels. Click and conversion ratios depend on supplied definitions; conversions need not be unique or click-attributed. No causal inference, deduplicated reach, optimization, forecasts or campaign changes. Amounts are integer minor units under supplied currency labels.".into());
    for r in &rows {
        let values = [
            r.spend_minor,
            r.impressions,
            r.clicks,
            r.conversions,
            r.attributed_revenue_minor,
        ];
        if !valid(&r.campaign, 120, false)
            || !valid(&r.channel, 80, false)
            || !date(&r.start)
            || !date(&r.end)
            || r.start > r.end
            || !currency(&r.currency)
            || values.iter().flatten().any(|v| *v < 0)
            || matches!((r.impressions,r.clicks),(Some(a),Some(b)) if b>a)
        {
            return Err(invalid());
        }
        let p = periods.entry((&r.campaign, &r.channel)).or_default();
        if p.iter()
            .any(|(a, b)| *a <= r.end.as_str() && r.start.as_str() <= *b)
        {
            return Err(invalid());
        }
        p.push((&r.start, &r.end));
        let t = totals.entry(&r.currency).or_default();
        for (i, v) in [r.spend_minor, r.attributed_revenue_minor]
            .into_iter()
            .enumerate()
        {
            if let Some(v) = v {
                t[i].0 = t[i].0.checked_add(v).ok_or_else(invalid)?;
                t[i].1 += 1;
            }
        }
        let amount = |n: Option<i64>| n.map(|v| v.to_string()).unwrap_or_else(|| "Unknown".into());
        paragraph(
            blocks,
            format!(
                "{} · {} · {} through {} · {}\nSpend: {} · Impressions: {} · Clicks: {} · Conversions: {} · Supplied attributed revenue: {}\nClick-through rate (%): {} · Conversions per click (%): {}\nCost per click (minor units): {} · Cost per conversion (minor units): {}\nSupplied revenue/spend ratio: {}",
                r.campaign,
                r.channel,
                r.start,
                r.end,
                r.currency,
                amount(r.spend_minor),
                amount(r.impressions),
                amount(r.clicks),
                amount(r.conversions),
                amount(r.attributed_revenue_minor),
                ratio(r.clicks, r.impressions, 100),
                ratio(r.conversions, r.clicks, 100),
                ratio(r.spend_minor, r.clicks, 1),
                ratio(r.spend_minor, r.conversions, 1),
                ratio(r.attributed_revenue_minor, r.spend_minor, 1)
            ),
        );
    }
    for (cur, t) in totals {
        let n = rows.iter().filter(|r| r.currency == cur).count();
        let summary = |x: (i64, usize)| {
            format!(
                "{} known subtotal; {}/{} supplied; complete row sum {}",
                if x.1 == 0 {
                    "None supplied".into()
                } else {
                    x.0.to_string()
                },
                x.1,
                n,
                if x.1 == n {
                    x.0.to_string()
                } else {
                    "Unknown".into()
                }
            )
        };
        paragraph(
            blocks,
            format!(
                "{cur} supplied row amounts only: spend {}. Attributed revenue {}. Distinct labels do not establish distinct underlying spend or attribution; no deduplicated account total or cross-currency sum.",
                summary(t[0]),
                summary(t[1])
            ),
        );
    }
    Ok(vec![])
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SalesSource {
    source_id: i64,
    block_id: i64,
    excerpt: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SalesPeriod {
    start: String,
    end: String,
    gross_minor: Option<i64>,
    refund_minor: Option<i64>,
    cost_minor: Option<i64>,
    orders: Option<i64>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SalesRow {
    segment: String,
    currency: String,
    prior: SalesPeriod,
    current: SalesPeriod,
}
fn sales_period(p: &SalesPeriod) -> rusqlite::Result<(jiff::civil::Date, jiff::civil::Date)> {
    if !date(&p.start)
        || !date(&p.end)
        || p.start > p.end
        || [p.gross_minor, p.refund_minor, p.cost_minor, p.orders]
            .iter()
            .flatten()
            .any(|v| *v < 0)
    {
        return Err(invalid());
    }
    Ok((
        p.start.parse().map_err(|_| invalid())?,
        p.end.parse().map_err(|_| invalid())?,
    ))
}
fn net(p: &SalesPeriod) -> Option<i128> {
    Some(i128::from(p.gross_minor?) - i128::from(p.refund_minor?))
}
fn contribution(p: &SalesPeriod) -> Option<i128> {
    Some(net(p)? - i128::from(p.cost_minor?))
}
fn display(v: Option<i128>) -> String {
    v.map(|n| n.to_string()).unwrap_or_else(|| "Unknown".into())
}
fn percent_change(prior: Option<i128>, current: Option<i128>) -> String {
    let (Some(p), Some(c)) = (prior, current) else {
        return "Unknown".into();
    };
    if p <= 0 {
        return "Unknown (nonpositive baseline)".into();
    }
    let delta = (c - p) * 10000;
    let sign = if delta < 0 { "-" } else { "" };
    let r = (delta.abs() + p / 2) / p;
    format!("{sign}{}.{:02}", r / 100, r % 100)
}
fn sales(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeSet;
    let sources: Vec<SalesSource> = serde_json::from_str(raw).map_err(|_| invalid())?;
    if sources.is_empty() || sources.len() > 20 {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut segments = BTreeSet::new();
    let mut links = vec![];
    paragraph(blocks,"LOCAL SALES PERFORMANCE — explicitly supplied complete observation blocks, not verified CRM or ledger data. Amounts are integer minor units. Net sales here means supplied gross less supplied refunds; contribution means that result less supplied cost, not net profit. Missing amounts are unknown; no exchange conversion, inferred taxes, forecasts, customer identity, or cross-segment totals. Period amount changes are not normalized for differing period length.".into());
    for source in sources {
        if !seen.insert((source.source_id, source.block_id)) || !valid(&source.excerpt, 2000, true)
        {
            return Err(invalid());
        }
        let doc = docs
            .iter()
            .find(|d| d.id == source.source_id)
            .ok_or_else(invalid)?;
        let Content::Document(d) = &doc.content else {
            return Err(invalid());
        };
        if !d
            .blocks
            .iter()
            .any(|b| b.id == source.block_id && b.text == source.excerpt)
        {
            return Err(invalid());
        }
        let r: SalesRow = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&r.segment, 100, false)
            || !currency(&r.currency)
            || !segments.insert(r.segment.clone())
        {
            return Err(invalid());
        }
        sales_period(&r.prior)?;
        sales_period(&r.current)?;
        if r.prior.end >= r.current.start {
            return Err(invalid());
        }
        let p = &r.prior;
        let c = &r.current;
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        let amount = |v: Option<i64>| display(v.map(i128::from));
        let delta = |p: Option<i128>, c: Option<i128>| display(p.zip(c).map(|(p, c)| c - p));
        paragraph(
            blocks,
            format!(
                "{} · {} · {} · block #{}
Prior {} through {}: gross {} · refunds {} · cost {} · orders {} · net sales {} · contribution {}
Current {} through {}: gross {} · refunds {} · cost {} · orders {} · net sales {} · contribution {}
Net sales change (minor units): {} · Net sales change (%): {}
Contribution change (minor units): {} · Order count change: {}",
                r.segment,
                r.currency,
                reference(&l),
                source.block_id,
                p.start,
                p.end,
                amount(p.gross_minor),
                amount(p.refund_minor),
                amount(p.cost_minor),
                amount(p.orders),
                display(net(p)),
                display(contribution(p)),
                c.start,
                c.end,
                amount(c.gross_minor),
                amount(c.refund_minor),
                amount(c.cost_minor),
                amount(c.orders),
                display(net(c)),
                display(contribution(c)),
                delta(net(p), net(c)),
                percent_change(net(p), net(c)),
                delta(contribution(p), contribution(c)),
                delta(p.orders.map(i128::from), c.orders.map(i128::from))
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CustomerSource {
    source_id: i64,
    block_id: i64,
    excerpt: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CustomerResponse {
    case_ref: String,
    issue: CustomerSource,
    evidence: Vec<CustomerSource>,
    response_draft: String,
    open_questions: Vec<String>,
}
fn customer_response(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeSet;
    let input: CustomerResponse = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !valid(&input.case_ref, 100, false)
        || !valid(&input.response_draft, 4000, true)
        || input.evidence.len() > 12
        || input.open_questions.len() > 12
    {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut links = vec![];
    paragraph(
        blocks,
        format!(
            "LOCAL CUSTOMER RESPONSE PREPARATION — case alias {}. Selected local evidence is user-supplied, not verified CRM or merchant data. The response is a supplied draft, not an approved message or factual finding. No contact discovery, sending, refund, commitment or external action.",
            input.case_ref
        ),
    );
    for (role, source) in std::iter::once(("Issue excerpt", input.issue)).chain(
        input
            .evidence
            .into_iter()
            .map(|s| ("Supporting excerpt", s)),
    ) {
        if !seen.insert((source.source_id, source.block_id, source.excerpt.clone())) {
            return Err(invalid());
        }
        let l = exact_excerpt(docs, source.source_id, source.block_id, &source.excerpt)?;
        paragraph(
            blocks,
            format!(
                "{role} · {} · block #{}\n{}",
                reference(&l),
                source.block_id,
                source.excerpt
            ),
        );
        if !links.contains(&l) {
            links.push(l);
        }
    }
    paragraph(
        blocks,
        format!(
            "Supplied response draft — NOT SENT; factual claims and commitments require separate review.\n{}",
            input.response_draft
        ),
    );
    let mut questions = BTreeSet::new();
    for q in input.open_questions {
        if !valid(&q, 512, false) || !questions.insert(q.clone()) {
            return Err(invalid());
        }
        paragraph(blocks, format!("Unresolved review question: {q}"));
    }
    if questions.is_empty() {
        paragraph(
            blocks,
            "No open questions supplied; this does not establish resolution.".into(),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrderInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OrderObservation {
    order_alias: String,
    merchant_alias: String,
    observed: String,
    currency: String,
    status: String,
    expected_delivery: Option<String>,
    return_deadline: Option<String>,
    refund_requested_minor: Option<i64>,
    refund_received_minor: Option<i64>,
}
fn order_return(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: OrderInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut seen = BTreeSet::new();
    let mut links = vec![];
    let mut rows: BTreeMap<String, Vec<(OrderObservation, Link, i64)>> = BTreeMap::new();
    for source in input.sources {
        if !seen.insert((source.source_id, source.block_id)) || !valid(&source.excerpt, 2000, true)
        {
            return Err(invalid());
        }
        let doc = docs
            .iter()
            .find(|d| d.id == source.source_id)
            .ok_or_else(invalid)?;
        let Content::Document(d) = &doc.content else {
            return Err(invalid());
        };
        if !d
            .blocks
            .iter()
            .any(|b| b.id == source.block_id && b.text == source.excerpt)
        {
            return Err(invalid());
        }
        let r: OrderObservation = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&r.order_alias, 100, false)
            || !valid(&r.merchant_alias, 100, false)
            || !date(&r.observed)
            || r.observed > input.as_of
            || !currency(&r.currency)
            || !matches!(
                r.status.as_str(),
                "ordered"
                    | "shipped"
                    | "delivered"
                    | "return_requested"
                    | "returned"
                    | "cancelled"
                    | "unknown"
            )
            || r.expected_delivery.as_deref().is_some_and(|d| !date(d))
            || r.return_deadline.as_deref().is_some_and(|d| !date(d))
            || [r.refund_requested_minor, r.refund_received_minor]
                .iter()
                .flatten()
                .any(|n| *n < 0)
        {
            return Err(invalid());
        }
        let group = rows.entry(r.order_alias.clone()).or_default();
        if group.iter().any(|(old, _, _)| {
            old.merchant_alias != r.merchant_alias
                || old.currency != r.currency
                || old.observed == r.observed
        }) {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        group.push((r, l, source.block_id));
    }
    paragraph(
        blocks,
        format!(
            "LOCAL ORDER AND RETURN OBSERVATIONS — as of {} (user-supplied date). Complete selected source blocks only, not verified order or carrier records. Latest means latest supplied observation. No live tracking, return eligibility, claim, merchant contact, refund initiation or payment. Amounts are supplied currency minor units; unknown is not zero.",
            input.as_of
        ),
    );
    for (alias, mut group) in rows {
        group.sort_by(|(a, _, _), (b, _, _)| a.observed.cmp(&b.observed));
        for (r, l, block) in &group {
            paragraph(
                blocks,
                format!(
                    "{} · {} · {} · {} · {} · block #{}\nSupplied status: {} · expected delivery: {} · supplied return deadline: {} · refund requested: {} · refund received: {}",
                    alias,
                    r.merchant_alias,
                    r.currency,
                    r.observed,
                    reference(l),
                    block,
                    r.status,
                    r.expected_delivery.as_deref().unwrap_or("Unknown"),
                    r.return_deadline.as_deref().unwrap_or("Unknown"),
                    display(r.refund_requested_minor.map(i128::from)),
                    display(r.refund_received_minor.map(i128::from))
                ),
            );
        }
        let (r, _, _) = group.last().ok_or_else(invalid)?;
        let compare = |d: Option<&str>| match d {
            None => "Unknown",
            Some(v) if v < input.as_of.as_str() => "Past supplied date",
            Some(v) if v == input.as_of.as_str() => "On supplied date",
            Some(_) => "Future supplied date",
        };
        paragraph(
            blocks,
            format!(
                "Latest supplied observation for {}: {} on {}. Expected-delivery date comparison: {}. Return-date comparison: {}. These date comparisons do not establish current delivery, eligibility, resolution or any refund.",
                alias,
                r.status,
                r.observed,
                compare(r.expected_delivery.as_deref()),
                compare(r.return_deadline.as_deref())
            ),
        );
    }
    Ok(links)
}
// Complete source blocks, not extracted or inferred claims.
fn full_source<'a>(docs: &'a [Record], source: &CustomerSource) -> rusqlite::Result<&'a Record> {
    if !valid(&source.excerpt, 2000, true) {
        return Err(invalid());
    }
    let doc = docs
        .iter()
        .find(|d| d.id == source.source_id)
        .ok_or_else(invalid)?;
    let Content::Document(d) = &doc.content else {
        return Err(invalid());
    };
    if !d
        .blocks
        .iter()
        .any(|b| b.id == source.block_id && b.text == source.excerpt)
    {
        return Err(invalid());
    }
    Ok(doc)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventInput {
    event_alias: String,
    event_date: String,
    clock_basis: String,
    sources: Vec<CustomerSource>,
    invitation_draft: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EventTask {
    task_alias: String,
    resource_alias: Option<String>,
    start: Option<String>,
    end: Option<String>,
    status: String,
    note: Option<String>,
}
fn clock_minutes(s: &str) -> Option<u16> {
    let b = s.as_bytes();
    if b.len() != 5 || b[2] != b':' || [0, 1, 3, 4].iter().any(|&i| !b[i].is_ascii_digit()) {
        return None;
    }
    let h = u16::from(b[0] - b'0') * 10 + u16::from(b[1] - b'0');
    let m = u16::from(b[3] - b'0') * 10 + u16::from(b[4] - b'0');
    (h < 24 && m < 60).then_some(h * 60 + m)
}
fn event_logistics(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeSet;
    let input: EventInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !valid(&input.event_alias, 100, false)
        || !date(&input.event_date)
        || !valid(&input.clock_basis, 100, false)
        || input.sources.is_empty()
        || input.sources.len() > 20
        || input
            .invitation_draft
            .as_ref()
            .is_some_and(|s| !valid(s, 2000, true))
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let task: EventTask = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&task.task_alias, 100, false)
            || !aliases.insert(task.task_alias.clone())
            || task
                .resource_alias
                .as_ref()
                .is_some_and(|s| !valid(s, 100, false))
            || !matches!(
                task.status.as_str(),
                "planned" | "ready" | "blocked" | "unknown"
            )
            || task.note.as_ref().is_some_and(|s| !valid(s, 512, true))
        {
            return Err(invalid());
        }
        let time = match (&task.start, &task.end) {
            (None, None) => None,
            (Some(a), Some(b)) => {
                let a = clock_minutes(a).ok_or_else(invalid)?;
                let b = clock_minutes(b).ok_or_else(invalid)?;
                if a >= b {
                    return Err(invalid());
                }
                Some((a, b))
            }
            _ => return Err(invalid()),
        };
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((task, time, l, source.block_id));
    }
    rows.sort_by(|(a, at, _, _), (b, bt, _, _)| {
        at.map(|t| t.0)
            .unwrap_or(1440)
            .cmp(&bt.map(|t| t.0).unwrap_or(1440))
            .then(a.task_alias.cmp(&b.task_alias))
    });
    paragraph(
        blocks,
        format!(
            "LOCAL EVENT LOGISTICS DRAFT — {} · {} · {}. Supplied tasks and statuses only. No venue availability, attendance, booking, calendar write or sending is verified or performed.",
            input.event_alias, input.event_date, input.clock_basis
        ),
    );
    for (t, _, l, block) in &rows {
        paragraph(
            blocks,
            format!(
                "{} · supplied status {} · resource {} · {}–{} · {} · block #{}\nNote: {}",
                t.task_alias,
                t.status,
                t.resource_alias.as_deref().unwrap_or("Unknown"),
                t.start.as_deref().unwrap_or("Unknown"),
                t.end.as_deref().unwrap_or("Unknown"),
                reference(l),
                block,
                t.note.as_deref().unwrap_or("Unknown")
            ),
        );
    }
    let mut conflicts = vec![];
    for (i, (a, at, _, _)) in rows.iter().enumerate() {
        for (b, bt, _, _) in rows.iter().skip(i + 1) {
            if let (Some(resource), Some((as_, ae)), Some((bs, be))) = (&a.resource_alias, at, bt) {
                if b.resource_alias.as_ref() == Some(resource) && as_ < be && bs < ae {
                    conflicts.push(format!(
                        "{} / {} ({})",
                        a.task_alias, b.task_alias, resource
                    ));
                }
            }
        }
    }
    let incomplete = rows
        .iter()
        .filter(|(t, time, _, _)| time.is_none() || t.resource_alias.is_none())
        .count();
    paragraph(
        blocks,
        format!(
            "Supplied same-resource overlap pairs: {}. {} tasks lack a time window or resource; absence of a detected overlap is not clearance.",
            conflicts.len(),
            incomplete
        ),
    );
    // Keep individual report blocks bounded even for a dense conflict graph.
    for chunk in conflicts.chunks(8) {
        paragraph(blocks, format!("Overlap candidates: {}", chunk.join("; ")));
    }
    if let Some(draft) = input.invitation_draft {
        paragraph(
            blocks,
            format!("Supplied invitation draft — NOT SENT; not a confirmed event.\n{draft}"),
        );
    } else {
        paragraph(blocks, "No invitation draft supplied.".into());
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InsuranceInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InsuranceObservation {
    option_alias: String,
    policy_type: String,
    observed: String,
    currency: String,
    premium_minor: Option<i64>,
    premium_period: Option<String>,
    deductible_minor: Option<i64>,
    coverage_excerpt: Option<String>,
    exclusions_excerpt: Option<String>,
    questions: Option<String>,
}
fn insurance_terms(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: InsuranceInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut links = vec![];
    let mut rows: BTreeMap<String, Vec<(InsuranceObservation, Link, i64)>> = BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: InsuranceObservation =
            serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.option_alias, 100, false)
            || !valid(&t.policy_type, 100, false)
            || !date(&t.observed)
            || t.observed > input.as_of
            || !currency(&t.currency)
            || t.premium_minor.is_some() != t.premium_period.is_some()
            || t.premium_period
                .as_deref()
                .is_some_and(|s| !matches!(s, "month" | "year" | "one_time"))
            || [t.premium_minor, t.deductible_minor]
                .iter()
                .flatten()
                .any(|n| *n < 0)
            || [&t.coverage_excerpt, &t.exclusions_excerpt, &t.questions]
                .into_iter()
                .flatten()
                .any(|s| !valid(s, 1000, true))
        {
            return Err(invalid());
        }
        let group = rows.entry(t.option_alias.clone()).or_default();
        if group.iter().any(|(prior, _, _)| {
            prior.observed == t.observed
                || prior.policy_type != t.policy_type
                || prior.currency != t.currency
        }) {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        group.push((t, l, source.block_id));
    }
    paragraph(
        blocks,
        format!(
            "LOCAL INSURANCE TERM ORGANIZATION — as of {} (supplied date). Selected source observations only, not verified policy or quote terms. No coverage, eligibility, adequacy, price ranking, recommendation, claim decision or policy change. Monetary values are supplied currency minor units; unknown is not zero.",
            input.as_of
        ),
    );
    for (alias, mut group) in rows {
        group.sort_by(|(a, _, _), (b, _, _)| a.observed.cmp(&b.observed));
        let latest = group.last().ok_or_else(invalid)?.0.observed.clone();
        for (t, l, block) in group {
            paragraph(
                blocks,
                format!(
                    "{} · {} · {} · {} · {} · {} · block #{}\nSupplied premium: {} · period: {} · supplied deductible: {}\nSupplied coverage description: {}\nSupplied exclusions description: {}\nQuestions for independent verification: {}",
                    alias,
                    t.policy_type,
                    t.currency,
                    t.observed,
                    if t.observed == latest {
                        "Latest supplied observation"
                    } else {
                        "Earlier supplied observation"
                    },
                    reference(&l),
                    block,
                    display(t.premium_minor.map(i128::from)),
                    t.premium_period.as_deref().unwrap_or("Unknown"),
                    display(t.deductible_minor.map(i128::from)),
                    t.coverage_excerpt.as_deref().unwrap_or("Unknown"),
                    t.exclusions_excerpt.as_deref().unwrap_or("Unknown"),
                    t.questions
                        .as_deref()
                        .unwrap_or("None supplied; not evidence of completeness")
                ),
            );
        }
    }
    paragraph(blocks,"No amounts have been annualized, combined or ranked. Missing exclusions do not mean no exclusions. A supplied premium or deductible does not establish actual coverage or total cost.".into());
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LearningInput {
    goal: String,
    daily_minutes: u32,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Lesson {
    lesson_alias: String,
    activity: String,
    minutes: Option<u32>,
    prerequisites: Vec<String>,
    self_check: Option<String>,
}
fn learning_plan(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: LearningInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !valid(&input.goal, 300, false)
        || !(1..=720).contains(&input.daily_minutes)
        || input.sources.is_empty()
        || input.sources.len() > 20
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut links = vec![];
    let mut rows = BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: Lesson = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        let unique = t.prerequisites.iter().collect::<BTreeSet<_>>();
        if !valid(&t.lesson_alias, 100, false)
            || !valid(&t.activity, 1000, true)
            || t.minutes.is_some_and(|m| !(1..=1440).contains(&m))
            || t.prerequisites.len() > 19
            || unique.len() != t.prerequisites.len()
            || t.prerequisites
                .iter()
                .any(|x| x == &t.lesson_alias || !valid(x, 100, false))
            || t.self_check.as_ref().is_some_and(|s| !valid(s, 512, true))
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        if rows
            .insert(t.lesson_alias.clone(), (t, l, source.block_id))
            .is_some()
        {
            return Err(invalid());
        }
    }
    if rows
        .values()
        .any(|(t, _, _)| t.prerequisites.iter().any(|p| !rows.contains_key(p)))
    {
        return Err(invalid());
    }
    let mut done = BTreeSet::new();
    let mut order = vec![];
    while order.len() < rows.len() {
        let next = rows
            .iter()
            .find(|(id, (t, _, _))| {
                !done.contains(*id) && t.prerequisites.iter().all(|p| done.contains(p))
            })
            .map(|(id, _)| id.clone())
            .ok_or_else(invalid)?;
        done.insert(next.clone());
        order.push(next);
    }
    paragraph(
        blocks,
        format!(
            "LOCAL LEARNING PLAN — supplied goal: {}. User-supplied daily budget: {} minutes. Dependency order only, lexical tie-break for independent lessons. No calendar assignment, grading, mastery inference, generated instruction or external access.",
            input.goal, input.daily_minutes
        ),
    );
    let mut known = 0u32;
    let mut unknown = 0;
    for (i, id) in order.iter().enumerate() {
        let (t, l, block) = rows.get(id).ok_or_else(invalid)?;
        if let Some(m) = t.minutes {
            known = known.checked_add(m).ok_or_else(invalid)?;
        } else {
            unknown += 1;
        }
        paragraph(
            blocks,
            format!(
                "{}. {} · {} · block #{}\nSupplied activity: {}\nPrerequisites: {}\nMinutes: {}{}\nSupplied self-check: {}",
                i + 1,
                id,
                reference(l),
                block,
                t.activity,
                if t.prerequisites.is_empty() {
                    "None supplied".into()
                } else {
                    t.prerequisites.join(", ")
                },
                t.minutes.map(|m| m.to_string()).unwrap_or("Unknown".into()),
                if t.minutes.is_some_and(|m| m > input.daily_minutes) {
                    " · exceeds daily budget; requires separate planning"
                } else {
                    ""
                },
                t.self_check.as_deref().unwrap_or("Unknown")
            ),
        );
    }
    paragraph(
        blocks,
        format!(
            "Known minute subtotal: {known}. Unknown-duration lessons: {unknown}. Budget-equivalent minimum for known minutes: {} days (ceiling of subtotal / budget; not an actual schedule). {}",
            known.div_ceil(input.daily_minutes),
            if unknown > 0 {
                "Total duration remains unknown."
            } else {
                "All durations supplied; actual study time may differ."
            }
        ),
    );
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MealInput {
    recipes: Vec<CustomerSource>,
    meals: Vec<MealSlot>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MealSlot {
    date: String,
    slot: String,
    recipe_alias: String,
    batches: u32,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Recipe {
    recipe_alias: String,
    servings_per_batch: u32,
    ingredients: Vec<RecipeIngredient>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RecipeIngredient {
    name: String,
    unit: String,
    quantity: Option<i64>,
}
fn meal_plan(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let mut input: MealInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if input.recipes.is_empty()
        || input.recipes.len() > 12
        || input.meals.is_empty()
        || input.meals.len() > 20
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut links = vec![];
    let mut recipes = BTreeMap::new();
    for source in input.recipes {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let r: Recipe = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&r.recipe_alias, 100, false)
            || !(1..=100).contains(&r.servings_per_batch)
            || r.ingredients.is_empty()
            || r.ingredients.len() > 20
            || r.ingredients.iter().any(|i| {
                !valid(&i.name, 100, false)
                    || !valid(&i.unit, 32, false)
                    || i.quantity.is_some_and(|q| q < 0)
            })
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        if recipes
            .insert(r.recipe_alias.clone(), (r, l, source.block_id))
            .is_some()
        {
            return Err(invalid());
        }
    }
    let mut slots = BTreeSet::new();
    let mut used = BTreeSet::new();
    for m in &input.meals {
        if !date(&m.date)
            || !valid(&m.slot, 80, false)
            || !(1..=10).contains(&m.batches)
            || !recipes.contains_key(&m.recipe_alias)
            || !slots.insert((m.date.clone(), m.slot.clone(), m.recipe_alias.clone()))
        {
            return Err(invalid());
        }
        used.insert(m.recipe_alias.clone());
    }
    if used.len() != recipes.len() {
        return Err(invalid());
    }
    input.meals.sort_by(|a, b| {
        (&a.date, &a.slot, &a.recipe_alias).cmp(&(&b.date, &b.slot, &b.recipe_alias))
    });
    paragraph(blocks,"LOCAL MEAL AND GROCERY PLAN — supplied recipe batches and meal dates only. Quantities use exact name/unit labels and whole-batch multiplication. Unknown is not zero. No unit conversion, nutrition estimate, allergy assurance, diet recommendation, calendar scheduling, shopping cart or purchase.".into());
    let mut totals: BTreeMap<(String, String), (i64, usize, usize)> = BTreeMap::new();
    for m in input.meals {
        let (r, l, block) = recipes.get(&m.recipe_alias).ok_or_else(invalid)?;
        let servings = r
            .servings_per_batch
            .checked_mul(m.batches)
            .ok_or_else(invalid)?;
        paragraph(
            blocks,
            format!(
                "{} · {} · {} · {} batches · {} supplied servings · {} · block #{}",
                m.date,
                m.slot,
                m.recipe_alias,
                m.batches,
                servings,
                reference(l),
                block
            ),
        );
        let mut items = vec![];
        for i in &r.ingredients {
            let t = totals.entry((i.name.clone(), i.unit.clone())).or_default();
            t.2 += 1;
            let q = match i.quantity {
                Some(q) => {
                    let q = q.checked_mul(i64::from(m.batches)).ok_or_else(invalid)?;
                    t.0 = t.0.checked_add(q).ok_or_else(invalid)?;
                    q.to_string()
                }
                None => {
                    t.1 += 1;
                    "Unknown".into()
                }
            };
            items.push(format!("{} · {}: {}", i.name, i.unit, q));
        }
        paragraph(
            blocks,
            format!("Scaled supplied quantities\n{}", items.join("\n")),
        );
    }
    let mut entries = vec![];
    for ((name, unit), (sum, unknown, count)) in totals {
        entries.push(format!("{name} · {unit}: known subtotal {}; {unknown}/{count} meal ingredient rows unknown; complete quantity {}.",if unknown==count{"None supplied".into()}else{sum.to_string()},if unknown>0{"Unknown".into()}else{sum.to_string()}));
    }
    for chunk in entries.chunks(12) {
        paragraph(
            blocks,
            format!(
                "Grocery aggregation (exact labels only)\n{}",
                chunk.join("\n")
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FitnessInput {
    start: String,
    end: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FitnessObservation {
    activity_alias: String,
    date: String,
    activity: String,
    planned_minutes: Option<u32>,
    observed_minutes: Option<u32>,
}
fn fitness_observations(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: FitnessInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.start)
        || !date(&input.end)
        || input.start > input.end
        || input.sources.is_empty()
        || input.sources.len() > 20
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: FitnessObservation = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.activity_alias, 100, false)
            || !aliases.insert(t.activity_alias.clone())
            || !valid(&t.activity, 100, false)
            || !date(&t.date)
            || t.date < input.start
            || t.date > input.end
            || [t.planned_minutes, t.observed_minutes]
                .iter()
                .flatten()
                .any(|n| *n > 1440)
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((t, l, source.block_id));
    }
    rows.sort_by(|(a, _, _), (b, _, _)| {
        (&a.date, &a.activity_alias).cmp(&(&b.date, &b.activity_alias))
    });
    paragraph(
        blocks,
        format!(
            "LOCAL FITNESS ACTIVITY OBSERVATIONS — {} through {} inclusive. Selected supplied rows only, not verified activity or health records. No inference of completion, intensity, calorie expenditure, medical or training advice. No device access or scheduling.",
            input.start, input.end
        ),
    );
    let mut totals: BTreeMap<String, (u32, u32, usize, usize, usize)> = BTreeMap::new();
    for (t, l, block) in rows {
        let row = totals.entry(t.activity.clone()).or_default();
        row.4 += 1;
        if let Some(n) = t.planned_minutes {
            row.0 = row.0.checked_add(n).ok_or_else(invalid)?;
        } else {
            row.2 += 1;
        }
        if let Some(n) = t.observed_minutes {
            row.1 = row.1.checked_add(n).ok_or_else(invalid)?;
        } else {
            row.3 += 1;
        }
        let difference = t
            .planned_minutes
            .zip(t.observed_minutes)
            .map(|(p, o)| i64::from(o) - i64::from(p));
        paragraph(
            blocks,
            format!(
                "{} · {} · {} · {} · block #{}\nPlanned minutes: {} · Observed minutes: {} · Observed minus planned: {}",
                t.date,
                t.activity_alias,
                t.activity,
                reference(&l),
                block,
                display(t.planned_minutes.map(i128::from)),
                display(t.observed_minutes.map(i128::from)),
                display(difference.map(i128::from))
            ),
        );
    }
    for (activity, (p, o, pm, om, n)) in totals {
        let diff = (pm == 0 && om == 0).then_some(i64::from(o) - i64::from(p));
        paragraph(
            blocks,
            format!(
                "{activity} · {n} selected rows · planned known subtotal {p} ({pm} unknown) · observed known subtotal {o} ({om} unknown) · complete planned {} · complete observed {} · difference {}. Known subtotals are not complete totals when any row is unknown.",
                display((pm == 0).then_some(i128::from(p))),
                display((om == 0).then_some(i128::from(o))),
                display(diff.map(i128::from))
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GiftInput {
    as_of: String,
    occasion_alias: String,
    occasion_date: String,
    budget_currency: String,
    budget_minor: Option<i64>,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct GiftOption {
    option_alias: String,
    description: String,
    currency: String,
    cost_minor: Option<i64>,
    lead_days: Option<u32>,
    note: Option<String>,
}
fn gift_plan(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeSet;
    let input: GiftInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of)
        || !date(&input.occasion_date)
        || !valid(&input.occasion_alias, 100, false)
        || !currency(&input.budget_currency)
        || input.budget_minor.is_some_and(|v| v < 0)
        || input.sources.is_empty()
        || input.sources.len() > 20
    {
        return Err(invalid());
    }
    let occasion = input
        .occasion_date
        .parse::<jiff::civil::Date>()
        .map_err(|_| invalid())?;
    let as_of = input
        .as_of
        .parse::<jiff::civil::Date>()
        .map_err(|_| invalid())?;
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: GiftOption = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.option_alias, 100, false)
            || !aliases.insert(t.option_alias.clone())
            || !valid(&t.description, 1000, true)
            || !currency(&t.currency)
            || t.cost_minor.is_some_and(|v| v < 0)
            || t.lead_days.is_some_and(|v| v > 365)
            || t.note.as_ref().is_some_and(|v| !valid(v, 512, true))
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((t, l, source.block_id));
    }
    rows.sort_by(|(a, _, _), (b, _, _)| a.option_alias.cmp(&b.option_alias));
    paragraph(
        blocks,
        format!(
            "LOCAL GIFT AND OCCASION PLAN — {} on {} · as of {} · supplied individual option budget {} {} minor units. Options are alternatives, not a shopping cart. No verified price, availability, delivery promise, reminder creation or purchase.",
            input.occasion_alias,
            input.occasion_date,
            input.as_of,
            input.budget_currency,
            display(input.budget_minor.map(i128::from))
        ),
    );
    for (t, l, block) in rows {
        let budget = if t.currency != input.budget_currency {
            "Different currency; not compared".into()
        } else {
            match t.cost_minor.zip(input.budget_minor) {
                Some((c, b)) => format!(
                    "{} minor units remaining relative to supplied individual option budget",
                    i128::from(b) - i128::from(c)
                ),
                None => "Unknown; missing cost or budget".into(),
            }
        };
        let timing = match t.lead_days {
            Some(n) => {
                let due = occasion
                    .checked_sub(jiff::Span::new().days(i64::from(n)))
                    .map_err(|_| invalid())?;
                format!(
                    "{} calendar days supplied · latest planning date {} · {} (not a delivery guarantee)",
                    n,
                    due,
                    if due < as_of {
                        "Past supplied planning date"
                    } else if due == as_of {
                        "On supplied planning date"
                    } else {
                        "Future supplied planning date"
                    }
                )
            }
            None => "Unknown lead time and planning date".into(),
        };
        paragraph(
            blocks,
            format!(
                "{} · {} · block #{}\nSupplied description: {}\nSupplied cost: {} {} minor units · {}\n{}\nNote: {}",
                t.option_alias,
                reference(&l),
                block,
                t.description,
                t.currency,
                display(t.cost_minor.map(i128::from)),
                budget,
                timing,
                t.note.as_deref().unwrap_or("Unknown")
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppointmentInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppointmentObservation {
    appointment_alias: String,
    date: Option<String>,
    clock_basis: Option<String>,
    start: Option<String>,
    end: Option<String>,
    status: String,
    preparation: Option<String>,
    questions: Option<String>,
}
fn appointment_plan(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::BTreeSet;
    let input: AppointmentInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: AppointmentObservation =
            serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.appointment_alias, 100, false)
            || !aliases.insert(t.appointment_alias.clone())
            || t.date.as_deref().is_some_and(|d| !date(d))
            || t.clock_basis
                .as_ref()
                .is_some_and(|s| !valid(s, 100, false))
            || !matches!(
                t.status.as_str(),
                "proposed" | "confirmed" | "cancelled" | "unknown"
            )
            || [&t.preparation, &t.questions]
                .into_iter()
                .flatten()
                .any(|s| !valid(s, 700, true))
        {
            return Err(invalid());
        }
        let time = match (&t.start, &t.end) {
            (None, None) => None,
            (Some(a), Some(b)) => {
                if t.date.is_none() || t.clock_basis.is_none() {
                    return Err(invalid());
                }
                let a = clock_minutes(a).ok_or_else(invalid)?;
                let b = clock_minutes(b).ok_or_else(invalid)?;
                if a >= b {
                    return Err(invalid());
                }
                Some((a, b))
            }
            _ => return Err(invalid()),
        };
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((t, time, l, source.block_id));
    }
    rows.sort_by(|(a, at, _, _), (b, bt, _, _)| {
        a.date
            .as_deref()
            .unwrap_or("~")
            .cmp(b.date.as_deref().unwrap_or("~"))
            .then(at.cmp(bt))
            .then(a.appointment_alias.cmp(&b.appointment_alias))
    });
    paragraph(
        blocks,
        format!(
            "LOCAL APPOINTMENT PREPARATION — as of {} (supplied date). All status, preparation and questions are supplied observations, not verified appointments or clinical instructions. No medical advice, provider contact, booking, calendar write or reminder scheduling.",
            input.as_of
        ),
    );
    let mut overlaps = vec![];
    let mut incomplete = 0;
    for (i, (t, time, l, block)) in rows.iter().enumerate() {
        let date_status = match t.date.as_deref() {
            None => "Unknown",
            Some(d) if d < input.as_of.as_str() => "Past supplied date",
            Some(d) if d == input.as_of.as_str() => "On supplied date",
            Some(_) => "Future supplied date",
        };
        paragraph(
            blocks,
            format!(
                "{} · supplied status {} · {} · {} · {}–{} · {} · {} · block #{}\nSupplied preparation: {}\nQuestions to verify: {}",
                t.appointment_alias,
                t.status,
                t.date.as_deref().unwrap_or("Unknown"),
                t.clock_basis.as_deref().unwrap_or("Unknown"),
                t.start.as_deref().unwrap_or("Unknown"),
                t.end.as_deref().unwrap_or("Unknown"),
                date_status,
                reference(l),
                block,
                t.preparation.as_deref().unwrap_or("Unknown"),
                t.questions
                    .as_deref()
                    .unwrap_or("None supplied; not evidence of completeness")
            ),
        );
        if t.status == "cancelled" {
            continue;
        }
        if time.is_none() {
            incomplete += 1;
        }
        for (other, other_time, _, _) in rows.iter().skip(i + 1) {
            if other.status == "cancelled"
                || t.date != other.date
                || t.clock_basis != other.clock_basis
            {
                continue;
            }
            if let (Some((a, b)), Some((c, d))) = (time, other_time) {
                if a < d && c < b {
                    overlaps.push(format!(
                        "{} / {}",
                        t.appointment_alias, other.appointment_alias
                    ));
                }
            }
        }
    }
    paragraph(
        blocks,
        format!(
            "{} same-date and same-clock-basis non-cancelled overlap candidates; {incomplete} non-cancelled entries lack complete timing. Different clock labels are not compared; no cross-zone conversion or clearance claim.",
            overlaps.len()
        ),
    );
    for chunk in overlaps.chunks(8) {
        paragraph(blocks, format!("Overlap candidates: {}", chunk.join("; ")));
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TravelOptionsInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TravelOption {
    option_alias: String,
    category: String,
    comparison_group: String,
    description: String,
    observed: String,
    currency: String,
    total_minor: Option<i64>,
    terms: Option<String>,
    questions: Option<String>,
}
fn travel_options(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: TravelOptionsInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut groups: BTreeMap<(String, String, String), Vec<(TravelOption, Link, i64)>> =
        BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: TravelOption = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.option_alias, 100, false)
            || !aliases.insert(t.option_alias.clone())
            || !matches!(
                t.category.as_str(),
                "flight" | "lodging" | "transport" | "other"
            )
            || !valid(&t.comparison_group, 120, false)
            || !valid(&t.description, 700, true)
            || !date(&t.observed)
            || t.observed > input.as_of
            || !currency(&t.currency)
            || t.total_minor.is_some_and(|n| n < 0)
            || [&t.terms, &t.questions]
                .into_iter()
                .flatten()
                .any(|s| !valid(s, 700, true))
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        groups
            .entry((
                t.category.clone(),
                t.comparison_group.clone(),
                t.currency.clone(),
            ))
            .or_default()
            .push((t, l, source.block_id));
    }
    paragraph(
        blocks,
        format!(
            "LOCAL TRAVEL OPTION OBSERVATIONS — as of {} (supplied date). Selected owned source rows only, not live prices, availability or verified comparable terms. Totals in supplied currency minor units. No provider lookup, recommendation, booking, payment or guarantee.",
            input.as_of
        ),
    );
    for ((category, group, currency), mut rows) in groups {
        rows.sort_by(|(a, _, _), (b, _, _)| a.option_alias.cmp(&b.option_alias));
        let known = rows
            .iter()
            .filter_map(|(t, _, _)| t.total_minor)
            .collect::<Vec<_>>();
        paragraph(
            blocks,
            format!(
                "Supplied comparison group: {category} · {group} · {currency}. {} options, {} unknown totals. Known supplied range: {} to {}. Group labels do not verify identical taxes, dates, restrictions or inclusions.",
                rows.len(),
                rows.len() - known.len(),
                display(known.iter().min().copied().map(i128::from)),
                display(known.iter().max().copied().map(i128::from))
            ),
        );
        for (t, l, block) in rows {
            paragraph(
                blocks,
                format!(
                    "{} · supplied observation {} · {} · block #{}\nDescription: {}\nSupplied total: {}\nSupplied terms: {}\nQuestions: {}",
                    t.option_alias,
                    t.observed,
                    reference(&l),
                    block,
                    t.description,
                    display(t.total_minor.map(i128::from)),
                    t.terms.as_deref().unwrap_or("Unknown"),
                    t.questions
                        .as_deref()
                        .unwrap_or("None supplied; not evidence of completeness")
                ),
            );
        }
    }
    paragraph(blocks,"No cross-currency conversion, cross-group ranking, package sum or live availability check. Verify all terms independently before booking.".into());
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoryInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InventoryObservation {
    item_alias: String,
    location_alias: String,
    unit: String,
    observed: String,
    quantity: Option<i64>,
    threshold: Option<i64>,
}
fn inventory_observations(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: InventoryInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut links = vec![];
    let mut groups: BTreeMap<(String, String, String), Vec<(InventoryObservation, Link, i64)>> =
        BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: InventoryObservation =
            serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.item_alias, 100, false)
            || !valid(&t.location_alias, 100, false)
            || !valid(&t.unit, 32, false)
            || !date(&t.observed)
            || t.observed > input.as_of
            || [t.quantity, t.threshold].iter().flatten().any(|n| *n < 0)
        {
            return Err(invalid());
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        let group = groups
            .entry((
                t.item_alias.clone(),
                t.location_alias.clone(),
                t.unit.clone(),
            ))
            .or_default();
        if group.iter().any(|(old, _, _)| old.observed == t.observed) {
            return Err(invalid());
        }
        group.push((t, l, source.block_id));
    }
    paragraph(
        blocks,
        format!(
            "LOCAL INVENTORY OBSERVATIONS — as of {} (supplied date). Selected source observations only, not verified live inventory. Exact item/location/unit groups; no unit conversion, demand forecast, replenishment instruction, alerts or purchases. Unknown is not zero.",
            input.as_of
        ),
    );
    for ((item, location, unit), mut rows) in groups {
        rows.sort_by(|(a, _, _), (b, _, _)| a.observed.cmp(&b.observed));
        paragraph(
            blocks,
            format!(
                "Item {item} · Location {location} · Unit {unit}. {} selected observations.",
                rows.len()
            ),
        );
        let mut prior = None;
        for (t, l, block) in &rows {
            let delta = prior
                .zip(t.quantity)
                .map(|(p, q)| i128::from(q) - i128::from(p));
            paragraph(
                blocks,
                format!(
                    "{} · {} · block #{} · Supplied quantity: {} · Supplied threshold: {} · Change from immediately preceding selected observation: {}",
                    t.observed,
                    reference(l),
                    block,
                    display(t.quantity.map(i128::from)),
                    display(t.threshold.map(i128::from)),
                    display(delta)
                ),
            );
            prior = t.quantity;
        }
        let (t, _, _) = rows.last().ok_or_else(invalid)?;
        let status = match t.quantity.zip(t.threshold) {
            None => "Unknown",
            Some((q, k)) if q < k => "Below supplied threshold",
            Some((q, k)) if q == k => "At supplied threshold",
            Some(_) => "Above supplied threshold",
        };
        paragraph(
            blocks,
            format!(
                "Latest supplied observation {} · Quantity {} · {}. This comparison does not establish current stock or a replenishment decision.",
                t.observed,
                display(t.quantity.map(i128::from)),
                status
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpenseObservationsInput {
    start: String,
    end: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ExpenseObservation {
    entry_alias: String,
    date: String,
    category: String,
    currency: String,
    direction: String,
    amount_minor: Option<i64>,
    note: Option<String>,
}
#[derive(Default)]
struct ExpenseTotals {
    expense: i128,
    refund: i128,
    missing_expense: usize,
    missing_refund: usize,
    known_expense: usize,
    known_refund: usize,
}
impl ExpenseTotals {
    fn add(&mut self, t: &ExpenseObservation) -> rusqlite::Result<()> {
        match (t.direction.as_str(), t.amount_minor) {
            ("expense", Some(n)) => {
                self.expense = self
                    .expense
                    .checked_add(i128::from(n))
                    .ok_or_else(invalid)?;
                self.known_expense += 1;
            }
            ("refund", Some(n)) => {
                self.refund = self.refund.checked_add(i128::from(n)).ok_or_else(invalid)?;
                self.known_refund += 1;
            }
            ("expense", None) => self.missing_expense += 1,
            ("refund", None) => self.missing_refund += 1,
            _ => return Err(invalid()),
        }
        Ok(())
    }
    fn detail(&self) -> String {
        let subtotal = |n, k| {
            if k == 0 {
                "None supplied".into()
            } else {
                display(Some(n))
            }
        };
        format!(
            "Known expense subtotal: {} ({} unknown) · Known refund subtotal: {} ({} unknown) · Complete selected expense sum: {} · Complete selected refund sum: {} · Complete selected net expense: {}",
            subtotal(self.expense, self.known_expense),
            self.missing_expense,
            subtotal(self.refund, self.known_refund),
            self.missing_refund,
            display((self.missing_expense == 0).then_some(self.expense)),
            display((self.missing_refund == 0).then_some(self.refund)),
            display(
                (self.missing_expense == 0 && self.missing_refund == 0)
                    .then_some(self.expense - self.refund)
            )
        )
    }
}
fn expense_observations(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: ExpenseObservationsInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.start)
        || !date(&input.end)
        || input.start > input.end
        || input.sources.is_empty()
        || input.sources.len() > 20
    {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    let mut totals: BTreeMap<(String, String), ExpenseTotals> = BTreeMap::new();
    let mut currencies: BTreeMap<String, ExpenseTotals> = BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: ExpenseObservation = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.entry_alias, 100, false)
            || !aliases.insert(t.entry_alias.clone())
            || !date(&t.date)
            || t.date < input.start
            || t.date > input.end
            || !valid(&t.category, 100, false)
            || !currency(&t.currency)
            || !matches!(t.direction.as_str(), "expense" | "refund")
            || t.amount_minor.is_some_and(|n| n < 0)
            || t.note.as_ref().is_some_and(|s| !valid(s, 700, true))
        {
            return Err(invalid());
        }
        totals
            .entry((t.currency.clone(), t.category.clone()))
            .or_default()
            .add(&t)?;
        currencies.entry(t.currency.clone()).or_default().add(&t)?;
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((t, l, source.block_id));
    }
    rows.sort_by(|(a, _, _), (b, _, _)| (&a.date, &a.entry_alias).cmp(&(&b.date, &b.entry_alias)));
    paragraph(
        blocks,
        format!(
            "LOCAL EXPENSE OBSERVATIONS — {} through {} inclusive. Selected supplied rows only, not verified bank records or a complete ledger. Amounts are supplied currency minor units; categories and directions are supplied labels. No cross-currency conversion, inferred tax status, bank access, financial advice or payment.",
            input.start, input.end
        ),
    );
    for (t, l, block) in rows {
        paragraph(
            blocks,
            format!(
                "{} · {} · {} · {} · {} · {} · block #{}\nSupplied amount: {} · Supplied note: {}",
                t.date,
                t.entry_alias,
                t.category,
                t.currency,
                t.direction,
                reference(&l),
                block,
                display(t.amount_minor.map(i128::from)),
                t.note.as_deref().unwrap_or("Unknown")
            ),
        );
    }
    for ((currency, category), t) in totals {
        paragraph(
            blocks,
            format!("Category {category} · Currency {currency} · {}", t.detail()),
        );
    }
    for (currency, t) in currencies {
        paragraph(
            blocks,
            format!(
                "Currency {currency} · All selected categories · {}",
                t.detail()
            ),
        );
    }
    paragraph(blocks,"Net expense subtracts supplied refunds only; no assumption of linked original transactions. A complete selected sum is not a complete account balance or real-world spending total. Unknown is not zero.".into());
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HouseholdInput {
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HouseholdObservation {
    responsibility_alias: String,
    assignee_alias: Option<String>,
    due: Option<String>,
    status: String,
    note: Option<String>,
}
#[derive(Default)]
struct HouseholdCounts {
    pending: usize,
    active: usize,
    done: usize,
    blocked: usize,
    unknown: usize,
    past_open: usize,
    unknown_due: usize,
}
fn household_observations(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use std::collections::{BTreeMap, BTreeSet};
    let input: HouseholdInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.as_of) || input.sources.is_empty() || input.sources.len() > 20 {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut aliases = BTreeSet::new();
    let mut links = vec![];
    let mut rows = vec![];
    let mut groups: BTreeMap<Option<String>, HouseholdCounts> = BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: HouseholdObservation =
            serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.responsibility_alias, 100, false)
            || !aliases.insert(t.responsibility_alias.clone())
            || t.assignee_alias
                .as_ref()
                .is_some_and(|s| !valid(s, 100, false))
            || t.due.as_deref().is_some_and(|s| !date(s))
            || t.note.as_ref().is_some_and(|s| !valid(s, 700, true))
        {
            return Err(invalid());
        }
        let count = groups.entry(t.assignee_alias.clone()).or_default();
        match t.status.as_str() {
            "pending" => count.pending += 1,
            "active" => count.active += 1,
            "done" => count.done += 1,
            "blocked" => count.blocked += 1,
            "unknown" => count.unknown += 1,
            _ => return Err(invalid()),
        }
        if t.due.is_none() {
            count.unknown_due += 1;
        }
        if matches!(t.status.as_str(), "pending" | "active" | "blocked")
            && t.due.as_ref().is_some_and(|d| d < &input.as_of)
        {
            count.past_open += 1;
        }
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        rows.push((t, l, source.block_id));
    }
    rows.sort_by(|(a, _, _), (b, _, _)| {
        a.due
            .as_deref()
            .unwrap_or("~")
            .cmp(b.due.as_deref().unwrap_or("~"))
            .then(a.responsibility_alias.cmp(&b.responsibility_alias))
    });
    paragraph(
        blocks,
        format!(
            "LOCAL HOUSEHOLD RESPONSIBILITIES — as of {} (supplied date). Selected source observations only; supplied assignee labels are not identity verification or new assignment. No completion mutation, reminder, notification or dispatch. Unknown status is not done or pending.",
            input.as_of
        ),
    );
    for (t, l, block) in rows {
        let relation = match t.due.as_deref() {
            None => "Unknown due date",
            Some(d) if d < input.as_of.as_str() => "Past supplied due date",
            Some(d) if d == input.as_of.as_str() => "Due on supplied date",
            Some(_) => "Future supplied due date",
        };
        paragraph(
            blocks,
            format!(
                "{} · Assignee: {} · Supplied status: {} · Due: {} · {} · {} · block #{}\nSupplied note: {}",
                t.responsibility_alias,
                t.assignee_alias
                    .as_ref()
                    .map(|s| format!("Supplied alias {s}"))
                    .unwrap_or_else(|| "Unknown (no alias supplied)".into()),
                t.status,
                t.due.as_deref().unwrap_or("Unknown"),
                relation,
                reference(&l),
                block,
                t.note.as_deref().unwrap_or("Unknown")
            ),
        );
    }
    for (assignee, c) in groups {
        let name = assignee
            .map(|s| format!("Supplied alias {s}"))
            .unwrap_or_else(|| "Unknown (no alias supplied)".into());
        paragraph(
            blocks,
            format!(
                "Assignee group: {name} · Pending {} · Active {} · Done {} · Blocked {} · Unknown status {} · Known open with past supplied due date {} · Unknown due date {}",
                c.pending, c.active, c.done, c.blocked, c.unknown, c.past_open, c.unknown_due
            ),
        );
    }
    Ok(links)
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HabitObservationsInput {
    start: String,
    as_of: String,
    sources: Vec<CustomerSource>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HabitObservation {
    habit_alias: String,
    date: String,
    status: String,
    note: Option<String>,
}
fn habit_observations(
    docs: &[Record],
    raw: &str,
    blocks: &mut Vec<DocumentBlock>,
) -> rusqlite::Result<Vec<Link>> {
    use jiff::civil::Date;
    use std::collections::{BTreeMap, BTreeSet};
    let input: HabitObservationsInput = serde_json::from_str(raw).map_err(|_| invalid())?;
    if !date(&input.start)
        || !date(&input.as_of)
        || input.start > input.as_of
        || input.sources.is_empty()
        || input.sources.len() > 20
    {
        return Err(invalid());
    }
    let start: Date = input.start.parse().map_err(|_| invalid())?;
    let end: Date = input.as_of.parse().map_err(|_| invalid())?;
    // Date succession is checked using calendar arithmetic across month/year boundaries.
    let mut date_ord = BTreeMap::new();
    let mut d = start;
    for n in 0..366i64 {
        date_ord.insert(d.to_string(), n);
        if d == end {
            break;
        }
        d = d.tomorrow().map_err(|_| invalid())?;
    }
    if !date_ord.contains_key(&input.as_of) {
        return Err(invalid());
    }
    let mut ids = BTreeSet::new();
    let mut links = vec![];
    let mut groups: BTreeMap<String, Vec<(HabitObservation, Link, i64, i64)>> = BTreeMap::new();
    for source in input.sources {
        if !ids.insert((source.source_id, source.block_id)) {
            return Err(invalid());
        }
        let doc = full_source(docs, &source)?;
        let t: HabitObservation = serde_json::from_str(&source.excerpt).map_err(|_| invalid())?;
        if !valid(&t.habit_alias, 100, false)
            || !matches!(
                t.status.as_str(),
                "done" | "not_done" | "planned" | "unknown"
            )
            || t.note.as_ref().is_some_and(|s| !valid(s, 700, true))
        {
            return Err(invalid());
        }
        let ordinal = *date_ord.get(&t.date).ok_or_else(invalid)?;
        let l = link(doc);
        if !links.contains(&l) {
            links.push(l.clone());
        }
        let rows = groups.entry(t.habit_alias.clone()).or_default();
        if rows.iter().any(|(_, _, _, n)| *n == ordinal) {
            return Err(invalid());
        }
        rows.push((t, l, source.block_id, ordinal));
    }
    paragraph(
        blocks,
        format!(
            "LOCAL HABIT OBSERVATIONS — {} through {} inclusive, {} calendar dates. Selected source evidence only. Planned, unknown and dates without selected evidence are not failures or completion. No health advice, inferred adherence, completion mutation or reminders.",
            input.start,
            input.as_of,
            date_ord.len()
        ),
    );
    for (habit, mut rows) in groups {
        rows.sort_by_key(|(_, _, _, n)| *n);
        let entries = rows
            .iter()
            .map(|(t, _, _, n)| crate::habit_summary::HabitEntry {
                day: *n,
                done: t.status == "done",
            })
            .collect::<Vec<_>>();
        let summary = crate::habit_summary::summarize(
            &entries,
            i64::try_from(date_ord.len() - 1).map_err(|_| invalid())?,
        )
        .map_err(|_| invalid())?;
        let count = |status: &str| {
            rows.iter()
                .filter(|(t, _, _, _)| t.status == status)
                .count()
        };
        paragraph(
            blocks,
            format!(
                "Habit {habit} · Supplied done {} · Supplied not done {} · Planned {} · Unknown {} · Dates without selected evidence {} · Longest evidenced consecutive done dates {} · Evidenced consecutive done dates ending on as-of date {}. Zero evidenced dates is not proof of no activity.",
                summary.total_completed,
                count("not_done"),
                count("planned"),
                count("unknown"),
                date_ord.len() - rows.len(),
                summary.longest_streak,
                summary.current_streak
            ),
        );
        for (t, l, block, _) in rows {
            paragraph(
                blocks,
                format!(
                    "{} · Supplied status {} · {} · block #{} · Supplied note: {}",
                    t.date,
                    t.status,
                    reference(&l),
                    block,
                    t.note.as_deref().unwrap_or("Unknown")
                ),
            );
        }
    }
    Ok(links)
}
pub fn preview(
    c: &Connection,
    bot: i64,
    chat: i64,
    kind: Kind,
    title: &str,
    raw: &str,
) -> rusqlite::Result<Review> {
    if !valid(title,110,false)||raw.len()>65536||!c.query_row("SELECT EXISTS(SELECT 1 FROM chats WHERE id=? AND bot_id=? AND NOT EXISTS(SELECT 1 FROM archived_conversations WHERE chat_id=chats.id))",params![chat,bot],|r|r.get::<_,bool>(0))?{return Err(invalid());}
    let docs = structured_store::list(c, bot)?;
    let mut blocks = vec![];
    let links = match kind {
        Kind::Meeting => meeting(&docs, raw, &mut blocks)?,
        Kind::Invoice => invoice(raw, &mut blocks)?,
        Kind::Product => product(&docs, raw, &mut blocks)?,
        Kind::Grocery => grocery(raw, &mut blocks)?,
        Kind::Bill => bill(raw, &mut blocks)?,
        Kind::Itinerary => itinerary(raw, &mut blocks)?,
        Kind::Campaign => campaign(raw, &mut blocks)?,
        Kind::Sales => sales(&docs, raw, &mut blocks)?,
        Kind::CustomerResponse => customer_response(&docs, raw, &mut blocks)?,
        Kind::OrderReturn => order_return(&docs, raw, &mut blocks)?,
        Kind::EventLogistics => event_logistics(&docs, raw, &mut blocks)?,
        Kind::InsuranceTerms => insurance_terms(&docs, raw, &mut blocks)?,
        Kind::LearningPlan => learning_plan(&docs, raw, &mut blocks)?,
        Kind::MealPlan => meal_plan(&docs, raw, &mut blocks)?,
        Kind::FitnessObservations => fitness_observations(&docs, raw, &mut blocks)?,
        Kind::GiftPlan => gift_plan(&docs, raw, &mut blocks)?,
        Kind::AppointmentPlan => appointment_plan(&docs, raw, &mut blocks)?,
        Kind::TravelOptions => travel_options(&docs, raw, &mut blocks)?,
        Kind::InventoryObservations => inventory_observations(&docs, raw, &mut blocks)?,
        Kind::ExpenseObservations => expense_observations(&docs, raw, &mut blocks)?,
        Kind::HouseholdObservations => household_observations(&docs, raw, &mut blocks)?,
        Kind::HabitObservations => habit_observations(&docs, raw, &mut blocks)?,
    };
    let content = Content::Document(Document {
        title: format!("{} · {}", kind.label(), title),
        blocks,
    });
    content.validate().map_err(|_| invalid())?;
    Ok(Review {
        bot,
        chat,
        kind,
        raw: raw.into(),
        title: title.into(),
        content,
        links,
    })
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_reviewed_report_receipts(artifact_id INTEGER PRIMARY KEY REFERENCES local_structured_artifacts(id),bot_id INTEGER NOT NULL,chat_id INTEGER NOT NULL,kind TEXT NOT NULL,input_digest TEXT NOT NULL CHECK(length(input_digest)=64),content_digest TEXT NOT NULL CHECK(length(content_digest)=64),links TEXT NOT NULL CHECK(length(links)<=16384),link_count INTEGER NOT NULL CHECK(link_count BETWEEN 0 AND 40));")
}
pub fn save(tx: &Transaction<'_>, bot: i64, chat: i64, r: &Review) -> rusqlite::Result<i64> {
    if preview(tx, bot, chat, r.kind, &r.title, &r.raw)? != *r {
        return Err(invalid());
    }
    tx.execute_batch("SAVEPOINT reviewed_report_save")?;
    let result = (|| {
        structured_store::save(tx, bot, chat, None, &r.content)?;
        let id = tx.last_insert_rowid();
        tx.execute(
            "INSERT INTO local_reviewed_report_receipts VALUES(?,?,?,?,?,?,?,?)",
            params![
                id,
                bot,
                chat,
                r.kind.key(),
                crate::library::digest(r.raw.as_bytes()),
                crate::library::digest(r.content.encode().as_bytes()),
                serde_json::to_string(&r.links).map_err(|_| invalid())?,
                r.links.len()
            ],
        )?;
        Ok(id)
    })();
    match result {
        Ok(id) => {
            tx.execute_batch("RELEASE reviewed_report_save")?;
            Ok(id)
        }
        Err(e) => {
            tx.execute_batch("ROLLBACK TO reviewed_report_save; RELEASE reviewed_report_save")?;
            Err(e)
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub artifact: i64,
    pub kind: String,
    pub original: bool,
    pub links: usize,
    pub current: usize,
    pub retained_original: bool,
    pub retained_links: usize,
}
pub(crate) fn digest_valid(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}
// Historical metadata digests use canonical typed JSON; retained storage snapshots
// also have a separate digest over the exact stored bytes. Check both independently.
pub(crate) fn retained_document(
    c: &Connection,
    bot: i64,
    docs: &[Record],
    id: i64,
    revision: i64,
    expected: &str,
) -> rusqlite::Result<bool> {
    let Some(doc) = docs.iter().find(|d| d.id == id) else {
        // A foreign artifact or orphan history is corruption, not a missing source.
        if c.query_row("SELECT EXISTS(SELECT 1 FROM local_structured_artifacts WHERE id=?1) OR EXISTS(SELECT 1 FROM local_structured_versions WHERE artifact_id=?1)",[id],|r|r.get::<_,bool>(0))?{return Err(invalid());}
        return Ok(false);
    };
    if doc.bot != bot || revision > doc.revision || !matches!(doc.content, Content::Document(_)) {
        return Err(invalid());
    }
    let current_raw: String = c.query_row(
        "SELECT content FROM local_structured_artifacts WHERE id=? AND bot_id=? AND revision=?",
        params![id, bot, doc.revision],
        |r| r.get(0),
    )?;
    let current:(i64,String,String)=c.query_row("SELECT bot_id,content,digest FROM local_structured_versions WHERE artifact_id=? AND revision=?",params![id,doc.revision],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if current.0 != bot
        || current.1 != current_raw
        || !digest_valid(&current.2)
        || crate::library::digest(current.1.as_bytes()) != current.2
    {
        return Err(invalid());
    }
    let bounds:(i64,i64,i64)=c.query_row("SELECT count(*),min(revision),max(revision) FROM local_structured_versions WHERE artifact_id=?",[id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    if bounds.0 <= 0
        || bounds.0 > structured_store::HISTORY_LIMIT as i64
        || bounds.1 <= 0
        || bounds.2 != doc.revision
        || bounds
            .2
            .checked_sub(bounds.1)
            .and_then(|n| n.checked_add(1))
            != Some(bounds.0)
    {
        return Err(invalid());
    }
    let foreign: bool = c.query_row(
        "SELECT EXISTS(SELECT 1 FROM local_structured_versions WHERE artifact_id=? AND bot_id<>?)",
        params![id, bot],
        |r| r.get(0),
    )?;
    if foreign {
        return Err(invalid());
    }
    // Legacy migration can only seed the revision actually present, not earlier ones.
    if revision < bounds.1 {
        return Ok(false);
    }
    let row:(i64,String,String)=c.query_row("SELECT bot_id,content,digest FROM local_structured_versions WHERE artifact_id=? AND revision=?",params![id,revision],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?;
    let content = Content::parse(&row.1).map_err(|_| invalid())?;
    if row.0 != bot
        || !matches!(content, Content::Document(_))
        || !digest_valid(&row.2)
        || crate::library::digest(row.1.as_bytes()) != row.2
        || crate::library::digest(content.encode().as_bytes()) != expected
    {
        return Err(invalid());
    }
    Ok(true)
}
pub fn receipts(c: &Connection, bot: i64, docs: &[Record]) -> rusqlite::Result<Vec<Receipt>> {
    if structured_store::list(c, bot)? != docs {
        return Err(invalid());
    }
    // Include receipts pointing to this owner's artifacts even if their stored owner was altered.
    let mut q=c.prepare("SELECT r.artifact_id,r.bot_id,r.chat_id,r.kind,r.input_digest,r.content_digest,r.links,r.link_count FROM local_reviewed_report_receipts r LEFT JOIN local_structured_artifacts a ON a.id=r.artifact_id WHERE r.bot_id=?1 OR a.bot_id=?1 ORDER BY r.artifact_id LIMIT 33")?;
    let rows = q
        .query_map([bot], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, usize>(7)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 32 {
        return Err(invalid());
    }
    let mut out = vec![];
    for (id, owner, chat, kind, input_digest, digest, raw, n) in rows {
        let doc = docs.iter().find(|d| d.id == id).ok_or_else(invalid)?;
        let chat_owner: Option<i64> = c
            .query_row("SELECT bot_id FROM chats WHERE id=?", [chat], |r| r.get(0))
            .optional()?;
        if id <= 0
            || owner != bot
            || doc.bot != bot
            || chat <= 0
            || chat_owner.is_some_and(|o| o != bot)
            || !Kind::ALL.iter().any(|k| k.key() == kind)
            || !digest_valid(&input_digest)
            || !digest_valid(&digest)
            || raw.len() > 16384
            || n > 40
        {
            return Err(invalid());
        }
        let links: Vec<Link> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        let mut seen = std::collections::BTreeSet::new();
        if links.len() != n
            || links.iter().any(|l| {
                l.id <= 0
                    || l.id >= id
                    || l.revision <= 0
                    || !digest_valid(&l.digest)
                    || !seen.insert(l.id)
            })
        {
            return Err(invalid());
        }
        let retained_original = retained_document(c, bot, docs, id, 1, &digest)?;
        let original = retained_original && doc.revision == 1;
        let mut retained_links = 0;
        let mut current = 0;
        for l in &links {
            if retained_document(c, bot, docs, l.id, l.revision, &l.digest)? {
                retained_links += 1;
                if docs.iter().any(|d| d.bot == bot && link(d) == *l) {
                    current += 1;
                }
            }
        }
        out.push(Receipt {
            artifact: id,
            kind,
            original,
            links: n,
            current,
            retained_original,
            retained_links,
        });
    }
    Ok(out)
}
#[derive(Default)]
pub struct Panel {
    pub kind: Option<Kind>,
    pub title: TextEdit,
    pub input: TextEdit,
    pub review: Option<(Review, Instant)>,
    pub nonce: Option<String>,
    pub receipts: Vec<Receipt>,
    pub reminder: Box<gift_occasion_reminder::Panel>,
}
impl Panel {
    pub fn clear_draft(&mut self) {
        self.reminder.clear();
        self.kind = None;
        self.title.replace_text("");
        self.input.replace_text("");
        self.review = None;
        self.nonce = None;
    }
}
impl State {
    pub fn begin_local_report(&mut self, kind: Kind) {
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        self.local_report.clear_draft();
        self.local_report.kind = Some(kind);
        self.local_report.title.replace_text("Local draft");
        self.local_report.input.replace_text(kind.example());
    }
    pub fn review_local_report(&mut self) {
        self.local_report.review = None;
        self.local_report.nonce = None;
        if !self.live_allowed() || self.section != Some(Section::Spaces) || self.current().archived
        {
            return;
        }
        let Some(kind) = self.local_report.kind else {
            return;
        };
        match preview(
            self.store.as_ref().unwrap().connection(),
            self.active_bot_id(),
            self.current().id,
            kind,
            self.local_report.title.text.trim(),
            &self.local_report.input.text,
        ) {
            Ok(r) => {
                let Ok(nonce) = crate::native_session_auth::nonce() else {
                    self.table_notice = Some("Review token unavailable.".into());
                    return;
                };
                self.local_report.nonce = Some(nonce);
                self.local_report.review = Some((r, Instant::now() + Duration::from_secs(300)))
            }
            Err(_) => {
                self.table_notice =
                    Some("Local report input or source invalid. Nothing saved.".into())
            }
        }
    }
    #[cfg(test)]
    pub fn save_local_report(&mut self) {
        if let Some(nonce) = self.local_report.nonce.clone() {
            self.confirm_local_report(&nonce);
        }
    }
    pub fn confirm_local_report(&mut self, nonce: &str) {
        if self.local_report.nonce.as_deref() != Some(nonce) {
            return;
        }
        self.local_report.nonce = None;
        let Some((r, until)) = self.local_report.review.take() else {
            return;
        };
        if !self.live_allowed()
            || self.section != Some(Section::Spaces)
            || self.current().archived
            || self.active_bot_id() != r.bot
            || self.current().id != r.chat
            || self.local_report.kind != Some(r.kind)
            || self.local_report.title.text.trim() != r.title
            || self.local_report.input.text != r.raw
            || Instant::now() >= until
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let ok = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, r.bot, r.chat, &r))
            .is_ok();
        if ok {
            self.local_report.clear_draft();
        }
        self.refresh_tables();
        self.table_notice = Some(
            if ok {
                "Reviewed local report saved. No external action."
            } else {
                "Report or source changed; review again."
            }
            .into(),
        );
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::Store;
    #[test]
    fn customer_response_exact_source_no_unselected_context_and_stale_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-customer-response-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let source = Content::Document(Document {
            title: "Synthetic service case".into(),
            blocks: vec![
                DocumentBlock {
                    id: 1,
                    kind: BlockKind::Paragraph,
                    text: "Example issue excerpt. Unselected private context.".into(),
                },
                DocumentBlock {
                    id: 2,
                    kind: BlockKind::Paragraph,
                    text: "Example supporting evidence.".into(),
                },
            ],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"case_ref":"Example case","issue":{"source_id":doc.id,"block_id":1,"excerpt":"Example issue excerpt."},"evidence":[{"source_id":doc.id,"block_id":2,"excerpt":"Example supporting evidence."}],"response_draft":"Thank you for the note. We will review the issue.","open_questions":["Verify the supplied information"]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::CustomerResponse, "Case", &raw).unwrap();
        let body = r.content.encode();
        assert!(
            body.contains("NOT SENT")
                && body.contains("Example issue excerpt.")
                && body.contains("Example supporting evidence.")
                && body.contains("Unresolved review question")
        );
        assert!(!body.contains("Unselected private context"));
        assert_eq!(r.links, vec![link(&doc)]);
        for bad in [
            raw.replace("Example issue excerpt.", "Invented issue"),
            raw.replace("Example supporting evidence.", "Forged evidence"),
            raw.replace("Verify the supplied information", ""),
        ] {
            assert!(preview(c, bot, chat, Kind::CustomerResponse, "Case", &bad).is_err());
        }
        assert!(preview(c, bot + 1, chat, Kind::CustomerResponse, "Case", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::CustomerResponse);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let nonce = s.local_report.nonce.clone().unwrap();
        let mut changed = doc.content.clone();
        if let Content::Document(d) = &mut changed {
            d.title = "Updated source".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &changed)
            .unwrap();
        s.confirm_local_report(&nonce);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .len(),
            1
        );
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 2);
        assert_eq!(s.local_report.receipts[0].kind, "customer_response");
        assert_eq!(s.local_report.receipts[0].current, 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn gift_plan_exact_options_budget_dates_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-gift-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"option_alias":"A","description":"Example gift","currency":"USD","cost_minor":3000,"lead_days":7,"note":null}).to_string();
        let b=serde_json::json!({"option_alias":"B","description":"Other gift","currency":"EUR","cost_minor":null,"lead_days":null,"note":null}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic gifts".into(),
            blocks: [a.clone(), b.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"as_of":"2027-03-09","occasion_alias":"Example occasion","occasion_date":"2027-03-15","budget_currency":"USD","budget_minor":5000,"sources":[mk(1,&a),mk(2,&b)]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::GiftPlan, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("2000 minor units remaining")
                && out.contains("latest planning date 2027-03-08")
                && out.contains("Past supplied planning date")
                && out.contains("Different currency; not compared")
                && out.contains("Unknown lead time")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::GiftPlan,
                "Review",
                &raw.replace("3000", "3001")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::GiftPlan,
                "Review",
                &raw.replace("2027-03-15", "2027-02-30")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::GiftPlan, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::GiftPlan);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "gift_plan");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn report_provenance_retained_revisions_and_tamper() {
        let path = std::env::temp_dir().join(format!(
            "tara-report-provenance-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut st = Store::open(&path).unwrap();
        let mut s = State::from_store(st).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let src = Content::Document(Document {
            title: "Synthetic notes".into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: "Supplied evidence".into(),
            }],
        });
        st = s.store.take().unwrap();
        st.save_structured(bot, chat, None, &src).unwrap();
        let source = st.structured_artifacts(bot).unwrap().remove(0);
        let raw=serde_json::json!({"source_id":source.id,"excerpts":[{"block_id":1,"text":"Supplied evidence"}],"actions":[]}).to_string();
        let r = preview(st.connection(), bot, chat, Kind::Meeting, "Review", &raw).unwrap();
        let report = st.intelligence_write(|tx| save(tx, bot, chat, &r)).unwrap();
        let docs = st.structured_artifacts(bot).unwrap();
        let receipt = receipts(st.connection(), bot, &docs).unwrap().remove(0);
        assert!(
            receipt.original
                && receipt.retained_original
                && receipt.retained_links == 1
                && receipt.current == 1
        );
        let mut edited = src.clone();
        if let Content::Document(d) = &mut edited {
            d.title = "Edited source".into();
        }
        st.save_structured(bot, chat, Some(&source), &edited)
            .unwrap();
        let old = docs.iter().find(|d| d.id == report).unwrap();
        let mut edited_report = old.content.clone();
        if let Content::Document(d) = &mut edited_report {
            d.title = "Edited report".into();
        }
        st.save_structured(bot, chat, Some(old), &edited_report)
            .unwrap();
        let current = st.structured_artifacts(bot).unwrap();
        let receipt = receipts(st.connection(), bot, &current).unwrap().remove(0);
        assert!(
            !receipt.original
                && receipt.retained_original
                && receipt.retained_links == 1
                && receipt.current == 0
        );
        assert!(receipts(st.connection(), bot, &docs).is_err());
        // Simulate a legacy current-only baseline: pre-baseline history is unavailable, not verified.
        st.connection()
            .execute_batch("DROP TRIGGER structured_versions_no_delete")
            .unwrap();
        st.connection()
            .execute(
                "DELETE FROM local_structured_versions WHERE artifact_id=? AND revision=1",
                [source.id],
            )
            .unwrap();
        let receipt = receipts(st.connection(), bot, &current).unwrap().remove(0);
        assert!(receipt.retained_original && receipt.retained_links == 0 && receipt.current == 0);
        // Receipt metadata syntax and historical digest mismatch are fail-closed.
        st.connection()
            .execute(
                "UPDATE local_reviewed_report_receipts SET content_digest=? WHERE artifact_id=?",
                params!["a".repeat(64), report],
            )
            .unwrap();
        assert!(receipts(st.connection(), bot, &current).is_err());
        st.connection().execute("UPDATE local_reviewed_report_receipts SET content_digest=?,input_digest=? WHERE artifact_id=?",params![crate::library::digest(r.content.encode().as_bytes()),"z".repeat(64),report]).unwrap();
        assert!(receipts(st.connection(), bot, &current).is_err());
        drop(st);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn habit_observations_calendar_gaps_unknown_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-habit-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let row = |day: &str, status: &str| {
            serde_json::json!({"habit_alias":"Example","date":day,"status":status,"note":null})
                .to_string()
        };
        let a = row("2027-12-31", "done");
        let b = row("2028-01-01", "done");
        let c = row("2028-01-02", "unknown");
        let d = row("2028-01-04", "done");
        let dup = row("2028-01-04", "planned");
        let source = Content::Document(Document {
            title: "Synthetic habit observations".into(),
            blocks: [a.clone(), b.clone(), c.clone(), d.clone(), dup.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"start":"2027-12-31","as_of":"2028-01-04","sources":[mk(4,&d),mk(2,&b),mk(1,&a),mk(3,&c)]}).to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::HabitObservations, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(out.contains("Supplied done 3 · Supplied not done 0 · Planned 0 · Unknown 1 · Dates without selected evidence 1 · Longest evidenced consecutive done dates 2 · Evidenced consecutive done dates ending on as-of date 1"));
        assert_eq!(r.links, vec![link(&doc)]);
        let bad=serde_json::json!({"start":"2027-12-31","as_of":"2028-01-04","sources":[mk(4,&d),mk(5,&dup)]}).to_string();
        assert!(preview(con, bot, chat, Kind::HabitObservations, "Review", &bad).is_err());
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::HabitObservations,
                "Review",
                &raw.replace("2027-12-31", "2026-12-31")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::HabitObservations,
                "Review",
                &raw.replace("unknown", "done")
            )
            .is_err()
        );
        assert!(preview(con, bot + 1, chat, Kind::HabitObservations, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::HabitObservations);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "habit_observations");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn household_observations_exact_sources_unknown_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-household-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let row = |alias: &str, assignee: Option<&str>, due: Option<&str>, status: &str| {
            serde_json::json!({"responsibility_alias":alias,"assignee_alias":assignee,"due":due,"status":status,"note":null}).to_string()
        };
        let a = row("A", Some("Person"), Some("2027-02-28"), "blocked");
        let b = row("B", Some("Person"), Some("2027-02-28"), "done");
        let c = row("C", None, None, "unknown");
        let d = row("D", Some("Unknown"), Some("2027-02-28"), "unknown");
        let dup = row("A", None, None, "pending");
        let source = Content::Document(Document {
            title: "Synthetic responsibilities".into(),
            blocks: [a.clone(), b.clone(), c.clone(), d.clone(), dup.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"as_of":"2027-03-01","sources":[mk(1,&a),mk(2,&b),mk(3,&c),mk(4,&d)]}).to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::HouseholdObservations, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(out.contains("Assignee group: Supplied alias Person · Pending 0 · Active 0 · Done 1 · Blocked 1 · Unknown status 0 · Known open with past supplied due date 1")&&out.contains("Assignee group: Unknown (no alias supplied)")&&out.contains("Assignee group: Supplied alias Unknown"));
        assert_eq!(r.links, vec![link(&doc)]);
        let bad =
            serde_json::json!({"as_of":"2027-03-01","sources":[mk(1,&a),mk(5,&dup)]}).to_string();
        assert!(preview(con, bot, chat, Kind::HouseholdObservations, "Review", &bad).is_err());
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::HouseholdObservations,
                "Review",
                &raw.replace("blocked", "active")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot + 1,
                chat,
                Kind::HouseholdObservations,
                "Review",
                &raw
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::HouseholdObservations);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "household_observations");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn expense_observations_separate_currency_refund_unknown_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-expense-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let row = |alias: &str,
                   currency: &str,
                   category: &str,
                   direction: &str,
                   amount: Option<i64>| {
            serde_json::json!({"entry_alias":alias,"date":"2027-03-02","category":category,"currency":currency,"direction":direction,"amount_minor":amount,"note":null}).to_string()
        };
        let a = row("A", "USD", "Food", "expense", Some(1000));
        let b = row("B", "USD", "Food", "refund", Some(200));
        let c = row("C", "USD", "Travel", "expense", None);
        let d = row("D", "EUR", "Food", "expense", Some(500));
        let dup = row("A", "USD", "Food", "expense", Some(999));
        let source = Content::Document(Document {
            title: "Synthetic expense rows".into(),
            blocks: [a.clone(), b.clone(), c.clone(), d.clone(), dup.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"start":"2027-03-01","end":"2027-03-31","sources":[mk(1,&a),mk(2,&b),mk(3,&c),mk(4,&d)]}).to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::ExpenseObservations, "Review", &raw).unwrap();
        let Content::Document(rendered) = &r.content else {
            panic!()
        };
        assert!(
            rendered
                .blocks
                .iter()
                .any(|v| v.text.starts_with("Category Food · Currency USD")
                    && v.text.ends_with("net expense: 800"))
        );
        assert!(rendered.blocks.iter().any(|v| {
            v.text.starts_with("Currency USD · All selected categories")
                && v.text.ends_with("net expense: Unknown")
        }));
        assert!(rendered.blocks.iter().any(|v| {
            v.text.starts_with("Currency EUR · All selected categories")
                && v.text.ends_with("net expense: 500")
        }));
        assert_eq!(r.links, vec![link(&doc)]);
        let bad=serde_json::json!({"start":"2027-03-01","end":"2027-03-31","sources":[mk(1,&a),mk(5,&dup)]}).to_string();
        assert!(preview(con, bot, chat, Kind::ExpenseObservations, "Review", &bad).is_err());
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::ExpenseObservations,
                "Review",
                &raw.replace("1000", "1001")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::ExpenseObservations,
                "Review",
                &raw.replace("2027-03-31", "2027-03-01")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot + 1,
                chat,
                Kind::ExpenseObservations,
                "Review",
                &raw
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::ExpenseObservations);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "expense_observations");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn inventory_observations_chronology_unknown_scope_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-inventory-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let mkrow = |day: &str, qty: Option<i64>, unit: &str| {
            serde_json::json!({"item_alias":"Item","location_alias":"Shelf","unit":unit,"observed":day,"quantity":qty,"threshold":3}).to_string()
        };
        let a = mkrow("2027-02-20", Some(10), "each");
        let b = mkrow("2027-02-21", Some(5), "each");
        let c = mkrow("2027-02-22", None, "each");
        let d = mkrow("2027-02-23", Some(2), "each");
        let e = mkrow("2027-02-23", Some(1), "box");
        let duplicate = mkrow("2027-02-23", Some(4), "each");
        let source = Content::Document(Document {
            title: "Synthetic stock observations".into(),
            blocks: [
                a.clone(),
                b.clone(),
                c.clone(),
                d.clone(),
                e.clone(),
                duplicate.clone(),
            ]
            .into_iter()
            .enumerate()
            .map(|(i, text)| DocumentBlock {
                id: i as i64 + 1,
                kind: BlockKind::Paragraph,
                text,
            })
            .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"as_of":"2027-03-01","sources":[mk(4,&d),mk(1,&a),mk(3,&c),mk(2,&b),mk(5,&e)]}).to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::InventoryObservations, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("Unit box. 1 selected observations")
                && out.contains("Unit each. 4 selected observations")
                && out.contains("preceding selected observation: -5")
                && out.contains(
                    "Latest supplied observation 2027-02-23 · Quantity 2 · Below supplied threshold"
                )
        );
        let Content::Document(rendered) = &r.content else {
            panic!()
        };
        assert!(
            rendered
                .blocks
                .iter()
                .any(|v| v.text.starts_with("2027-02-23")
                    && v.text.contains("quantity: 2")
                    && v.text.ends_with("observation: Unknown"))
        );
        assert_eq!(r.links, vec![link(&doc)]);
        let bad = serde_json::json!({"as_of":"2027-03-01","sources":[mk(4,&d),mk(6,&duplicate)]})
            .to_string();
        assert!(preview(con, bot, chat, Kind::InventoryObservations, "Review", &bad).is_err());
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::InventoryObservations,
                "Review",
                &raw.replace("2027-03-01", "2027-02-22")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::InventoryObservations,
                "Review",
                &raw.replace("Shelf", "Other")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot + 1,
                chat,
                Kind::InventoryObservations,
                "Review",
                &raw
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::InventoryObservations);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "inventory_observations");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn travel_options_exact_sources_separate_groups_unknown_and_save() {
        let path = std::env::temp_dir().join(format!(
            "tara-travel-options-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"option_alias":"A","category":"lodging","comparison_group":"Two nights","description":"Supplied option","observed":"2027-02-20","currency":"USD","total_minor":20000,"terms":null,"questions":"Confirm taxes"}).to_string();
        let mut b: serde_json::Value = serde_json::from_str(&a).unwrap();
        b["option_alias"] = "B".into();
        b["total_minor"] = serde_json::Value::Null;
        let b = b.to_string();
        let mut c: serde_json::Value = serde_json::from_str(&a).unwrap();
        c["option_alias"] = "C".into();
        c["currency"] = "EUR".into();
        c["total_minor"] = 10000.into();
        let c = c.to_string();
        let source = Content::Document(Document {
            title: "Synthetic travel options".into(),
            blocks: [a.clone(), b.clone(), c.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw = serde_json::json!({"as_of":"2027-03-01","sources":[mk(1,&a),mk(2,&b),mk(3,&c)]})
            .to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::TravelOptions, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("USD. 2 options, 1 unknown totals")
                && out.contains("EUR. 1 options, 0 unknown totals")
                && out.contains("20000 to 20000")
                && out.contains("Supplied total: Unknown")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::TravelOptions,
                "Review",
                &raw.replace("20000", "20001")
            )
            .is_err()
        );
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::TravelOptions,
                "Review",
                &raw.replace("2027-03-01", "2027-02-19")
            )
            .is_err()
        );
        assert!(preview(con, bot + 1, chat, Kind::TravelOptions, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::TravelOptions);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "travel_options");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn appointment_plan_exact_scope_overlap_unknown_and_save() {
        let path = std::env::temp_dir().join(format!(
            "tara-appointment-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"appointment_alias":"A","date":"2027-03-02","clock_basis":"Local","start":"09:00","end":"09:30","status":"proposed","preparation":null,"questions":"Confirm instructions"}).to_string();
        let b=serde_json::json!({"appointment_alias":"B","date":"2027-03-02","clock_basis":"Local","start":"09:15","end":"10:00","status":"unknown","preparation":null,"questions":null}).to_string();
        let c=serde_json::json!({"appointment_alias":"C","date":null,"clock_basis":null,"start":null,"end":null,"status":"unknown","preparation":null,"questions":null}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic appointments".into(),
            blocks: [a.clone(), b.clone(), c.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw = serde_json::json!({"as_of":"2027-03-01","sources":[mk(1,&a),mk(2,&b),mk(3,&c)]})
            .to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::AppointmentPlan, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("1 same-date and same-clock-basis")
                && out.contains("1 non-cancelled entries lack")
                && out.contains("A / B")
                && out.contains("Confirm instructions")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::AppointmentPlan,
                "Review",
                &raw.replace("09:15", "09:16")
            )
            .is_err()
        );
        assert!(preview(con, bot + 1, chat, Kind::AppointmentPlan, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::AppointmentPlan);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "appointment_plan");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn fitness_observations_exact_sources_unknown_and_inert_save() {
        let path = std::env::temp_dir().join(format!(
            "tara-fitness-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"activity_alias":"A","date":"2027-03-01","activity":"Walk","planned_minutes":30,"observed_minutes":25}).to_string();
        let b=serde_json::json!({"activity_alias":"B","date":"2027-03-02","activity":"Walk","planned_minutes":40,"observed_minutes":null}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic activities".into(),
            blocks: [a.clone(), b.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"start":"2027-03-01","end":"2027-03-07","sources":[mk(1,&a),mk(2,&b)]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::FitnessObservations, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("Observed minus planned: -5")
                && out.contains("complete planned 70")
                && out.contains("complete observed Unknown")
                && out.contains("difference Unknown")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::FitnessObservations,
                "Review",
                &raw.replace("25", "26")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::FitnessObservations,
                "Review",
                &raw.replace("2027-03-07", "2027-03-01")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::FitnessObservations, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::FitnessObservations);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "fitness_observations");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn meal_plan_exact_batches_unknown_overflow_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-meal-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"recipe_alias":"Rice","servings_per_batch":2,"ingredients":[{"name":"rice","unit":"g","quantity":150},{"name":"salt","unit":"g","quantity":null}]}).to_string();
        let b=serde_json::json!({"recipe_alias":"Soup","servings_per_batch":3,"ingredients":[{"name":"rice","unit":"g","quantity":100},{"name":"salt","unit":"g","quantity":2}]}).to_string();
        let overflow=serde_json::json!({"recipe_alias":"Big","servings_per_batch":1,"ingredients":[{"name":"rice","unit":"g","quantity":i64::MAX}]}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic recipes".into(),
            blocks: [a.clone(), b.clone(), overflow.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"recipes":[mk(1,&a),mk(2,&b)],"meals":[{"date":"2027-03-01","slot":"dinner","recipe_alias":"Rice","batches":2},{"date":"2027-03-02","slot":"lunch","recipe_alias":"Soup","batches":1}]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::MealPlan, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(out.contains("4 supplied servings")&&out.contains("rice · g: known subtotal 400")&&out.contains("salt · g: known subtotal 2; 1/2 meal ingredient rows unknown; complete quantity Unknown"));
        assert_eq!(r.links, vec![link(&doc)]);
        let bad=serde_json::json!({"recipes":[mk(3,&overflow)],"meals":[{"date":"2027-03-01","slot":"dinner","recipe_alias":"Big","batches":2}]}).to_string();
        assert!(preview(c, bot, chat, Kind::MealPlan, "Review", &bad).is_err());
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::MealPlan,
                "Review",
                &raw.replace("150", "151")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::MealPlan, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::MealPlan);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "meal_plan");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn learning_plan_orders_dependencies_rejects_cycles_and_saves_inert() {
        let path = std::env::temp_dir().join(format!(
            "tara-learning-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let a=serde_json::json!({"lesson_alias":"Z basics","activity":"Review notes","minutes":45,"prerequisites":[],"self_check":null}).to_string();
        let b=serde_json::json!({"lesson_alias":"A practice","activity":"Practice","minutes":70,"prerequisites":["Z basics"],"self_check":"Explain result"}).to_string();
        let c=serde_json::json!({"lesson_alias":"B review","activity":"Review","minutes":null,"prerequisites":["A practice"],"self_check":null}).to_string();
        let cycle=serde_json::json!({"lesson_alias":"Z basics","activity":"Review notes","minutes":45,"prerequisites":["B review"],"self_check":null}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic lessons".into(),
            blocks: [a.clone(), b.clone(), c.clone(), cycle.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mk = |block, excerpt: &str| serde_json::json!({"source_id":doc.id,"block_id":block,"excerpt":excerpt});
        let raw=serde_json::json!({"goal":"Example goal","daily_minutes":60,"sources":[mk(2,&b),mk(1,&a),mk(3,&c)]}).to_string();
        let con = s.store.as_ref().unwrap().connection();
        let r = preview(con, bot, chat, Kind::LearningPlan, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(out.find("1. Z basics").unwrap() < out.find("2. A practice").unwrap());
        assert!(
            out.contains("Known minute subtotal: 115")
                && out.contains("Unknown-duration lessons: 1")
                && out.contains("exceeds daily budget")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        let bad=serde_json::json!({"goal":"Example goal","daily_minutes":60,"sources":[mk(2,&b),mk(4,&cycle),mk(3,&c)]}).to_string();
        assert!(preview(con, bot, chat, Kind::LearningPlan, "Review", &bad).is_err());
        let bad =
            serde_json::json!({"goal":"Example goal","daily_minutes":60,"sources":[mk(2,&b)]})
                .to_string();
        assert!(preview(con, bot, chat, Kind::LearningPlan, "Review", &bad).is_err());
        assert!(
            preview(
                con,
                bot,
                chat,
                Kind::LearningPlan,
                "Review",
                &raw.replace("Review notes", "Invented notes")
            )
            .is_err()
        );
        assert!(preview(con, bot + 1, chat, Kind::LearningPlan, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::LearningPlan);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "learning_plan");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn insurance_terms_exact_sources_unknown_chronology_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-insurance-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let template: serde_json::Value =
            serde_json::from_str(Kind::InsuranceTerms.example()).unwrap();
        let first = template["sources"][0]["excerpt"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut latest: serde_json::Value = serde_json::from_str(&first).unwrap();
        latest["observed"] = "2027-02-25".into();
        latest["premium_minor"] = 15000.into();
        let latest = latest.to_string();
        let source = Content::Document(Document {
            title: "Synthetic insurance observations".into(),
            blocks: [first.clone(), latest.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"as_of":"2027-03-01","sources":[{"source_id":doc.id,"block_id":2,"excerpt":latest},{"source_id":doc.id,"block_id":1,"excerpt":first}]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::InsuranceTerms, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("deductible: Unknown")
                && out.contains("exclusions description: Unknown")
                && out.contains("Latest supplied observation")
                && out.contains("No amounts have been annualized")
        );
        assert!(
            out.find("Earlier supplied observation").unwrap()
                < out.find("Latest supplied observation").unwrap()
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::InsuranceTerms,
                "Review",
                &raw.replace("15000", "15001")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::InsuranceTerms,
                "Review",
                &raw.replace("2027-03-01", "2027-02-23")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::InsuranceTerms, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::InsuranceTerms);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let nonce = s.local_report.nonce.clone().unwrap();
        let mut changed = doc.content.clone();
        if let Content::Document(d) = &mut changed {
            d.title = "Updated observations".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &changed)
            .unwrap();
        s.confirm_local_report(&nonce);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .len(),
            1
        );
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "insurance_terms");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn event_logistics_exact_source_overlap_unknown_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-event-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let template: serde_json::Value =
            serde_json::from_str(Kind::EventLogistics.example()).unwrap();
        let first = template["sources"][0]["excerpt"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut second: serde_json::Value = serde_json::from_str(&first).unwrap();
        second["task_alias"] = "Sound check".into();
        second["start"] = "09:30".into();
        second["end"] = "10:30".into();
        let second = second.to_string();
        let third=serde_json::json!({"task_alias":"Cleanup","resource_alias":null,"start":null,"end":null,"status":"unknown","note":null}).to_string();
        let source = Content::Document(Document {
            title: "Synthetic logistics".into(),
            blocks: [first.clone(), second.clone(), third.clone()]
                .into_iter()
                .enumerate()
                .map(|(i, text)| DocumentBlock {
                    id: i as i64 + 1,
                    kind: BlockKind::Paragraph,
                    text,
                })
                .collect(),
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"event_alias":"Example","event_date":"2027-03-01","clock_basis":"Example local clock","sources":[{"source_id":doc.id,"block_id":1,"excerpt":first},{"source_id":doc.id,"block_id":2,"excerpt":second},{"source_id":doc.id,"block_id":3,"excerpt":third}],"invitation_draft":"Please save the proposed date."}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::EventLogistics, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("overlap pairs: 1")
                && out.contains("1 tasks lack")
                && out.contains("NOT SENT")
                && out.contains("Setup / Sound check")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::EventLogistics,
                "Review",
                &raw.replace("09:30", "09:31")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::EventLogistics,
                "Review",
                &raw.replace("2027-03-01", "2027-02-30")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::EventLogistics, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::EventLogistics);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "event_logistics");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn order_return_exact_sources_chronology_unknown_and_receipt() {
        let path = std::env::temp_dir().join(format!(
            "tara-order-return-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let template: serde_json::Value =
            serde_json::from_str(Kind::OrderReturn.example()).unwrap();
        let first = template["sources"][0]["excerpt"]
            .as_str()
            .unwrap()
            .to_owned();
        let mut latest: serde_json::Value = serde_json::from_str(&first).unwrap();
        latest["observed"] = "2027-02-05".into();
        latest["status"] = "return_requested".into();
        latest["refund_requested_minor"] = 1200.into();
        let latest = latest.to_string();
        let source = Content::Document(Document {
            title: "Synthetic order observations".into(),
            blocks: vec![
                DocumentBlock {
                    id: 1,
                    kind: BlockKind::Paragraph,
                    text: first.clone(),
                },
                DocumentBlock {
                    id: 2,
                    kind: BlockKind::Paragraph,
                    text: latest.clone(),
                },
            ],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"as_of":"2027-02-10","sources":[{"source_id":doc.id,"block_id":2,"excerpt":latest},{"source_id":doc.id,"block_id":1,"excerpt":first}]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::OrderReturn, "Review", &raw).unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("return_requested on 2027-02-05")
                && out.contains("Past supplied date")
                && out.contains("Future supplied date")
                && out.contains("refund received: Unknown")
        );
        assert!(
            out.find("Supplied status: delivered").unwrap()
                < out.find("Supplied status: return_requested").unwrap()
        );
        assert_eq!(r.links, vec![link(&doc)]);
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::OrderReturn,
                "Review",
                &raw.replace("2027-02-10", "2027-02-03")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::OrderReturn,
                "Review",
                &raw.replace("1200", "1201")
            )
            .is_err()
        );
        assert!(preview(c, bot + 1, chat, Kind::OrderReturn, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::OrderReturn);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.local_report.receipts[0].kind, "order_return");
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    fn sales_fixture() -> (std::path::PathBuf, State, Record, String) {
        let path = std::env::temp_dir().join(format!(
            "tara-sales-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let template: Vec<serde_json::Value> = serde_json::from_str(Kind::Sales.example()).unwrap();
        let excerpt = template[0]["excerpt"].as_str().unwrap().to_owned();
        let source = Content::Document(Document {
            title: "Supplied sales observations".into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: excerpt.clone(),
            }],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw =
            serde_json::json!([{"source_id":doc.id,"block_id":1,"excerpt":excerpt}]).to_string();
        (path, s, doc, raw)
    }
    #[test]
    fn sales_exact_source_arithmetic_nonce_and_restart() {
        let (path, mut s, doc, raw) = sales_fixture();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let r = preview(
            s.store.as_ref().unwrap().connection(),
            bot,
            chat,
            Kind::Sales,
            "Review",
            &raw,
        )
        .unwrap();
        let out = r.content.encode();
        assert!(
            out.contains("net sales 9000")
                && out.contains("net sales 11500")
                && out.contains("Net sales change (minor units): 2500")
                && out.contains("Net sales change (%): 27.78")
                && out.contains("Contribution change (minor units): 2000")
                && out.contains("Order count change: 2")
        );
        assert_eq!(r.links, vec![link(&doc)]);
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Sales);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let old = s.local_report.nonce.clone().unwrap();
        s.review_local_report();
        let nonce = s.local_report.nonce.clone().unwrap();
        assert_ne!(old, nonce);
        s.confirm_local_report(&old);
        assert_eq!(s.structured_artifacts.len(), 1);
        s.confirm_local_report(&nonce);
        assert_eq!(s.structured_artifacts.len(), 2);
        s.confirm_local_report(&nonce);
        assert_eq!(s.structured_artifacts.len(), 2);
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert_eq!(s.local_report.receipts[0].kind, "sales");
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn sales_rejects_forged_excerpt_duplicate_scope_and_stale_source() {
        let (path, mut s, doc, raw) = sales_fixture();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let c = s.store.as_ref().unwrap().connection();
        for bad in [
            raw.replace("12000", "12001"),
            raw.replace("Example", "Foreign"),
            raw.replace("\"block_id\":1", "\"block_id\":2"),
        ] {
            assert!(preview(c, bot, chat, Kind::Sales, "Review", &bad).is_err());
        }
        let v: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let dup = serde_json::json!([v[0], v[0]]).to_string();
        assert!(preview(c, bot, chat, Kind::Sales, "Review", &dup).is_err());
        assert!(preview(c, bot + 1, chat, Kind::Sales, "Review", &raw).is_err());
        assert!(preview(c, bot, chat + 1, Kind::Sales, "Review", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Sales);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let nonce = s.local_report.nonce.clone().unwrap();
        let mut changed = doc.content.clone();
        if let Content::Document(d) = &mut changed {
            d.title = "New source revision".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &changed)
            .unwrap();
        s.confirm_local_report(&nonce);
        assert_eq!(
            s.store
                .as_ref()
                .unwrap()
                .structured_artifacts(bot)
                .unwrap()
                .len(),
            1
        );
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn sales_missing_negative_baseline_and_invalid_periods() {
        let mut r:SalesRow=serde_json::from_str(r#"{"segment":"A","currency":"USD","prior":{"start":"2027-01-01","end":"2027-01-31","gross_minor":0,"refund_minor":100,"cost_minor":null,"orders":0},"current":{"start":"2027-02-01","end":"2027-02-28","gross_minor":100,"refund_minor":null,"cost_minor":50,"orders":1}}"#).unwrap();
        assert_eq!(net(&r.prior), Some(-100));
        assert_eq!(contribution(&r.prior), None);
        assert_eq!(net(&r.current), None);
        assert_eq!(
            percent_change(Some(-100), Some(100)),
            "Unknown (nonpositive baseline)"
        );
        assert_eq!(percent_change(Some(100), Some(0)), "-100.00");
        assert_eq!(
            percent_change(Some(0), Some(0)),
            "Unknown (nonpositive baseline)"
        );
        assert_eq!(percent_change(Some(3), Some(2)), "-33.33");
        assert!(sales_period(&r.current).is_ok());
        r.current.end = "2027-02-30".into();
        assert!(sales_period(&r.current).is_err());
        r.current.end = "2027-02-28".into();
        r.current.gross_minor = Some(-1);
        assert!(sales_period(&r.current).is_err());
        r.current.gross_minor = Some(i64::MAX);
        r.current.refund_minor = Some(i64::MAX);
        r.current.cost_minor = Some(i64::MAX);
        assert_eq!(contribution(&r.current), Some(-i128::from(i64::MAX)));
    }
    #[test]
    fn sales_receipt_failure_rolls_back_even_if_caller_commits() {
        let (path, mut s, _, raw) = sales_fixture();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let st = s.store.as_mut().unwrap();
        let r = preview(st.connection(), bot, chat, Kind::Sales, "Review", &raw).unwrap();
        st.connection().execute_batch("CREATE TRIGGER fixture_report_failure BEFORE INSERT ON local_reviewed_report_receipts BEGIN SELECT RAISE(ABORT,'fixture failure'); END;").unwrap();
        st.intelligence_write(|tx| {
            assert!(save(tx, bot, chat, &r).is_err());
            Ok(())
        })
        .unwrap();
        assert_eq!(st.structured_artifacts(bot).unwrap().len(), 1);
        let count: i64 = st
            .connection()
            .query_row(
                "SELECT count(*) FROM local_reviewed_report_receipts",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn campaign_performance_exact_ratios_unknowns_overlap_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-campaign-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = r#"[{"campaign":"Launch","channel":"A","start":"2027-01-01","end":"2027-01-31","currency":"USD","spend_minor":10000,"impressions":1000,"clicks":50,"conversions":5,"attributed_revenue_minor":25000},{"campaign":"Launch","channel":"A","start":"2027-02-01","end":"2027-02-28","currency":"USD","spend_minor":0,"impressions":0,"clicks":0,"conversions":null,"attributed_revenue_minor":null}]"#;
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Campaign, "Example", raw).unwrap();
        let text = r.content.encode();
        assert!(
            text.contains("Click-through rate (%): 5.00")
                && text.contains("Conversions per click (%): 10.00")
                && text.contains("Cost per click (minor units): 200.00")
                && text.contains("Cost per conversion (minor units): 2000.00")
                && text.contains("Supplied revenue/spend ratio: 2.50")
        );
        assert!(
            text.contains("Click-through rate (%): Unknown")
                && text.contains("complete row sum Unknown")
        );
        for bad in [
            raw.replace("2027-02-01", "2027-01-31"),
            raw.replace("2027-02-28", "2027-02-30"),
            raw.replace(r#""clicks":50"#, r#""clicks":1001"#),
            raw.replace(r#""spend_minor":10000"#, r#""spend_minor":-1"#),
            raw.replace("USD", "usd"),
            raw.replace("10000", "9223372036854775807")
                .replace(r#""spend_minor":0"#, r#""spend_minor":1"#),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Campaign, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        assert!(preview(c, bot, chat + 1, Kind::Campaign, "Example", raw).is_err());
        assert_eq!(ratio(Some(1), Some(3), 100), "33.33");
        assert_eq!(ratio(Some(2), Some(3), 100), "66.67");
        assert_eq!(ratio(Some(0), Some(1), 100), "0.00");
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Campaign);
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report
            .input
            .replace_text(&raw.replace("25000", "25001"));
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "campaign");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn itinerary_local_clock_overlap_unknown_cost_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-itinerary-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = r#"[{"date":"2027-03-01","destination":"A","activity":"First","clock_basis":"Clock A","start":"10:00","end":"11:30","cost_minor":100,"currency":"USD"},{"date":"2027-03-01","destination":"A","activity":"Second","clock_basis":"Clock A","start":"11:00","end":"12:00","cost_minor":null,"currency":"USD"},{"date":"2027-03-01","destination":"B","activity":"Other clock","clock_basis":"Clock B","start":"10:00","end":"12:00","cost_minor":0,"currency":"EUR"},{"date":"2027-03-01","destination":"A","activity":"Flexible","clock_basis":null,"start":null,"end":null,"cost_minor":null,"currency":null}]"#;
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Itinerary, "Example", raw).unwrap();
        let text = r.content.encode();
        assert!(text.contains("1 compared; 1 overlap(s); 5 unassessed"));
        assert!(
            text.contains("Overlaps supplied row(s) 2")
                && text.contains("Complete subtotal: Unknown")
                && text.contains("EUR: known supplied cost subtotal 0")
                && text.contains("1 activity cost(s) unknown")
        );
        for bad in [
            raw.replace("2027-03-01", "2027-02-30"),
            raw.replace("11:30", "24:00"),
            raw.replace("11:30", "09:00"),
            raw.replace(r#""start":"10:00""#, r#""start":null"#),
            raw.replace(r#""clock_basis":"Clock A""#, r#""clock_basis":null"#),
            raw.replace(r#""cost_minor":100"#, r#""cost_minor":-1"#),
            raw.replace(r#""currency":"USD""#, r#""currency":null"#),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Itinerary, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        let touching = raw.replace("11:00", "11:30");
        assert!(
            preview(c, bot, chat, Kind::Itinerary, "Example", &touching)
                .unwrap()
                .content
                .encode()
                .contains("1 compared; 0 overlap(s)")
        );
        let overflow = raw
            .replace(r#""cost_minor":100"#, r#""cost_minor":9223372036854775807"#)
            .replace(
                r#""cost_minor":null,"currency":"USD""#,
                r#""cost_minor":1,"currency":"USD""#,
            );
        assert!(preview(c, bot, chat, Kind::Itinerary, "Example", &overflow).is_err());
        assert!(preview(c, bot, chat + 1, Kind::Itinerary, "Example", raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Itinerary);
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report.input.replace_text(&touching);
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "itinerary");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn bill_comparison_exact_periods_unknowns_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-bill-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = r#"[{"account":"Utility","currency":"USD","prior":{"start":"2027-01-01","end":"2027-01-31","amount_minor":100},"current":{"start":"2027-02-01","end":"2027-02-28","amount_minor":150},"increase_threshold_minor":50},{"account":"Other","currency":"EUR","prior":{"start":"2027-01-01","end":"2027-01-31","amount_minor":null},"current":{"start":"2027-02-01","end":"2027-02-28","amount_minor":0},"increase_threshold_minor":1}]"#;
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Bill, "Example", raw).unwrap();
        let text = r.content.encode();
        assert!(
            text.contains("Difference (current minus prior): 50")
                && text.contains("Meets supplied increase threshold")
                && text.contains("Unknown comparison")
                && text.contains("1 unknown")
        );
        for bad in [
            raw.replace("2027-02-01", "2027-01-31"),
            raw.replace("2027-02-28", "2027-02-30"),
            raw.replace("150", "-1"),
            raw.replace("150", "1.2"),
            raw.replace("USD", "usd"),
            raw.replace("Other", "Utility").replace("EUR", "USD"),
            raw.replace(r#"minor":50"#, r#"minor":0"#),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Bill, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Bill);
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report
            .input
            .replace_text(&raw.replace("150", "151"));
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "bill");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn grocery_exact_units_missing_quantities_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-grocery-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = r#"[{"recipe":"A","name":"rice","unit":"g","quantity":250},{"recipe":"B","name":"rice","unit":"g","quantity":100},{"recipe":"C","name":"rice","unit":"kg","quantity":1},{"recipe":"D","name":"rice","unit":"g","quantity":null},{"recipe":"E","name":"salt","unit":"g","quantity":0},{"recipe":"F","name":"milk","unit":"ml","quantity":null}]"#;
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Grocery, "Example", raw).unwrap();
        let t = r.content.encode();
        assert!(t.contains(
            "rice · g: known subtotal 350; 1/3 quantities unknown; complete quantity Unknown"
        ));
        assert!(
            t.contains("rice · kg: known subtotal 1; 0/1 quantities unknown; complete quantity 1")
        );
        assert!(
            t.contains("Multiple unit labels")
                && t.contains("salt · g: known subtotal 0")
                && t.contains("milk · ml: known subtotal None supplied; 1/1 quantities unknown")
        );
        for bad in [
            raw.replace("250", "9223372036854775807"),
            raw.replace("250", "-1"),
            raw.replace("250", "1.5"),
            raw.replace("\"unit\":\"g\"", "\"unit\":\"\""),
            raw.replace("\"recipe\":\"A\"", "\"recipe\":\" A\""),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Grocery, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        assert!(preview(c, bot, chat + 1, Kind::Grocery, "Example", raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Grocery);
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report
            .input
            .replace_text(&raw.replace("250", "251"));
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.local_report.input.replace_text(raw);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "grocery");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        assert_eq!(s.local_report.receipts[0].links, 0);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn product_exact_sources_unknown_and_comparable_groups() {
        let path = std::env::temp_dir().join(format!(
            "tara-product-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let source = Content::Document(Document {
            title: "Synthetic observations".into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: "Example observed offer. Unselected notes.".into(),
            }],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let mut rows = vec![];
        for (name, cur, unit, price, qty) in [
            ("A", "USD", "each", Some(100), Some(2)),
            ("B", "USD", "each", Some(150), None),
            ("C", "USD", "each", None, Some(1)),
            ("D", "EUR", "each", Some(25), Some(1)),
            ("E", "USD", "pack", Some(10), None),
        ] {
            rows.push(serde_json::json!({"name":name,"group":"Example","currency":cur,"unit":unit,"price_minor":price,"specs":null,"quantity":qty,"source_id":doc.id,"block_id":1,"excerpt":"Example observed offer."}));
        }
        let raw = serde_json::to_string(&rows).unwrap();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Product, "Example", &raw).unwrap();
        let t = r.content.encode();
        assert!(
            t.contains("100–150 minor units")
                && t.contains(
                    "known selected subtotal 200 minor units; 1 selected line(s) unknown"
                )
                && t.contains("Complete subtotal: Unknown")
                && t.contains("EUR: known selected subtotal 25")
        );
        assert!(!t.contains("Unselected notes") && !t.contains("10–150"));
        for bad in [
            raw.replace("Example observed offer.", "Invented quote"),
            raw.replace("100", "9223372036854775807"),
            raw.replace("100", "-1"),
            raw.replace("\"quantity\":2", "\"quantity\":0"),
            raw.replace("\"USD\"", "\"usd\""),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Product, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        assert!(preview(c, bot + 1, chat, Kind::Product, "Example", &raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Product);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        let mut revised = source.clone();
        if let Content::Document(d) = &mut revised {
            d.title = "Updated observation".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &revised)
            .unwrap();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 2);
        assert_eq!(s.local_report.receipts[0].kind, "product");
        assert_eq!(s.local_report.receipts[0].current, 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn invoice_checked_totals_missing_tax_and_review() {
        let path = std::env::temp_dir().join(format!(
            "tara-invoice-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let raw = Kind::Invoice.example();
        let c = s.store.as_ref().unwrap().connection();
        let r = preview(c, bot, chat, Kind::Invoice, "Example", raw).unwrap();
        let text = r.content.encode();
        assert!(
            text.contains("Subtotal minor units: 3000")
                && text.contains("Total including tax: Unknown")
        );
        let known = raw.replace("null}", "0}");
        assert!(
            preview(c, bot, chat, Kind::Invoice, "Example", &known)
                .unwrap()
                .content
                .encode()
                .contains("Total including supplied tax minor units: 3000")
        );
        for bad in [
            raw.replace("1500", "9223372036854775807"),
            raw.replace("1500", "-1"),
            raw.replace("1500", "1.5"),
            raw.replace("\"quantity\":2", "\"quantity\":0"),
            raw.replace("USD", "usd"),
            raw.replace("2027-01-01", "2027-02-30"),
            raw.replace("\"due_date\":null", "\"due_date\":\"2026-12-31\""),
            raw.replace("\"tax_minor\":null", "\"tax_minor\":9223372036854775807"),
        ] {
            assert!(
                preview(c, bot, chat, Kind::Invoice, "Example", &bad).is_err(),
                "{bad}"
            );
        }
        assert!(preview(c, bot, chat + 1, Kind::Invoice, "Example", raw).is_err());
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Invoice);
        s.review_local_report();
        assert!(s.local_report.review.is_some());
        s.local_report.input.replace_text(&known);
        s.save_local_report();
        assert!(s.structured_artifacts.is_empty());
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        assert_eq!(s.local_report.receipts[0].kind, "invoice");
        assert!(s.local_report.receipts[0].original);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.local_report.receipts.len(), 1);
        assert!(s.local_report.receipts[0].original);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn meeting_exact_review_source_change_and_restart() {
        let path = std::env::temp_dir().join(format!(
            "tara-meeting-{}.sqlite",
            crate::native_session_auth::nonce().unwrap()
        ));
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        let bot = s.active_bot_id();
        let chat = s.current().id;
        let source = Content::Document(Document {
            title: "Synthetic notes".into(),
            blocks: vec![DocumentBlock {
                id: 7,
                kind: BlockKind::Paragraph,
                text: "Selected meeting observation. Unselected remainder.".into(),
            }],
        });
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &source)
            .unwrap();
        let doc = s
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()
            .remove(0);
        let raw=serde_json::json!({"source_id":doc.id,"excerpts":[{"block_id":7,"text":"Selected meeting observation."}],"actions":[{"text":"User action","role":null,"due":"2027-01-01"}]}).to_string();
        let c = s.store.as_ref().unwrap().connection();
        assert!(preview(c, bot + 1, chat, Kind::Meeting, "Notes", &raw).is_err());
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::Meeting,
                "Notes",
                &raw.replace("Selected meeting observation.", "Invented")
            )
            .is_err()
        );
        assert!(
            preview(
                c,
                bot,
                chat,
                Kind::Meeting,
                "Notes",
                &raw.replace("2027-01-01", "2027-02-30")
            )
            .is_err()
        );
        s.open_section(Section::Spaces);
        s.begin_local_report(Kind::Meeting);
        s.local_report.input.replace_text(&raw);
        s.review_local_report();
        let r = &s.local_report.review.as_ref().unwrap().0;
        assert!(!r.content.encode().contains("Unselected remainder"));
        s.local_report.title.replace_text("Changed");
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.review_local_report();
        let mut edited = source.clone();
        if let Content::Document(d) = &mut edited {
            d.title = "Edited notes".into();
        }
        s.store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&doc), &edited)
            .unwrap();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 1);
        s.review_local_report();
        s.save_local_report();
        assert_eq!(s.structured_artifacts.len(), 2);
        assert!(s.local_report.receipts[0].original && s.local_report.receipts[0].current == 1);
        assert!(s.store.as_ref().unwrap().runs().unwrap().is_empty());
        assert!(
            s.store
                .as_ref()
                .unwrap()
                .schedules()
                .unwrap()
                .valid
                .is_empty()
        );
        drop(s);
        let mut s = State::from_store(Store::open(&path).unwrap()).unwrap();
        s.open_section(Section::Spaces);
        assert_eq!(s.local_report.receipts.len(), 1);
        assert_eq!(s.local_report.receipts[0].current, 1);
        drop(s);
        std::fs::remove_file(path).unwrap();
    }
}
