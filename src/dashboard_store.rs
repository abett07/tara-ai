//! Agent-scoped local dashboard cards; a changed table needs explicit refresh.
use crate::{
    dashboard_widget_meta as meta,
    table_store::{self, Table},
};
use rusqlite::{Connection, Transaction, params};
use serde::{Deserialize, Serialize};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Table,
    Metric,
    Bar,
    Tracker,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    S,
    M,
    L,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Aggregate {
    #[default]
    Sum,
    Mean,
    Minimum,
    Maximum,
    NumericCount,
}
impl Aggregate {
    pub const ALL: [Self; 5] = [
        Self::Sum,
        Self::Mean,
        Self::Minimum,
        Self::Maximum,
        Self::NumericCount,
    ];
    fn is_default(&self) -> bool {
        *self == Self::Sum
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Sum => "Sum",
            Self::Mean => "Mean",
            Self::Minimum => "Minimum",
            Self::Maximum => "Maximum",
            Self::NumericCount => "Numeric count",
        }
    }
    pub fn value(self, s: &crate::grid_range_summary::RangeSummary) -> Option<f64> {
        match self {
            Self::Sum => s.sum,
            Self::Mean => s.mean,
            Self::Minimum => s.min,
            Self::Maximum => s.max,
            Self::NumericCount => Some(s.numeric as f64),
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Filter {
    pub column: String,
    pub equals: String,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub title: String,
    pub kind: Kind,
    pub size: Size,
    pub column: usize,
    #[serde(default, skip_serializing_if = "Aggregate::is_default")]
    pub aggregate: Aggregate,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label_column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<Filter>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Widget {
    pub id: i64,
    pub bot: i64,
    pub revision: i64,
    pub source: i64,
    pub source_revision: i64,
    pub config: Config,
}
pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    crate::dashboard_history::migrate(tx)?;
    crate::dashboard_refresh::migrate(tx)?;
    tx.execute_batch("CREATE TABLE IF NOT EXISTS local_dashboard_widgets(
    id INTEGER PRIMARY KEY AUTOINCREMENT,bot_id INTEGER NOT NULL,
    revision INTEGER NOT NULL CHECK(revision>0),source_id INTEGER NOT NULL REFERENCES local_table_artifacts(id),
    source_revision INTEGER NOT NULL CHECK(source_revision>0),config TEXT NOT NULL CHECK(length(config)<=2048));")
}
fn validate(w: &Widget) -> rusqlite::Result<()> {
    if w.revision <= 0 || w.config.column >= 16 || w.config.title.trim() != w.config.title {
        return Err(invalid());
    }
    if (w.config.kind != Kind::Metric && w.config.aggregate != Aggregate::Sum)
        || (w.config.kind != Kind::Bar && w.config.label_column.is_some())
        || w.config.label_column.as_ref().is_some_and(|n| {
            n.trim().is_empty() || n.len() > 1024 || n.chars().any(char::is_control)
        })
    {
        return Err(invalid());
    }
    if w.config.filter.as_ref().is_some_and(|f| {
        f.column.trim().is_empty()
            || f.column.len() > 512
            || f.equals.len() > 512
            || f.column.chars().any(char::is_control)
            || f.equals.chars().any(char::is_control)
    }) {
        return Err(invalid());
    }
    meta::validate_widget(&metadata(w)).map_err(|_| invalid())
}
fn metadata(w: &Widget) -> meta::WidgetMetadata<'_> {
    meta::WidgetMetadata {
        id: w.id,
        title: &w.config.title,
        kind: match w.config.kind {
            Kind::Table => meta::WidgetKind::Table,
            Kind::Metric => meta::WidgetKind::Metric,
            Kind::Bar => meta::WidgetKind::Bar,
            Kind::Tracker => meta::WidgetKind::Tracker,
        },
        size: match w.config.size {
            Size::S => meta::WidgetSize::S,
            Size::M => meta::WidgetSize::M,
            Size::L => meta::WidgetSize::L,
        },
        source_id: Some(w.source),
        source_revision: Some(w.source_revision),
    }
}
pub fn list(c: &Connection, bot: i64) -> rusqlite::Result<Vec<Widget>> {
    let mut q=c.prepare("SELECT id,bot_id,revision,source_id,source_revision,config FROM local_dashboard_widgets WHERE bot_id=? ORDER BY id LIMIT 25")?;
    let mut rows = q
        .query_map([bot], |r| {
            let raw: String = r.get(5)?;
            if raw.len() > 2048 {
                return Err(invalid());
            }
            let w = Widget {
                id: r.get(0)?,
                bot: r.get(1)?,
                revision: r.get(2)?,
                source: r.get(3)?,
                source_revision: r.get(4)?,
                config: serde_json::from_str(&raw).map_err(|_| invalid())?,
            };
            validate(&w)?;
            Ok(w)
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    if rows.len() > 24 {
        return Err(invalid());
    }
    let ids = crate::dashboard_history::order(c, bot, &rows)?;
    rows.sort_by_key(|w| ids.iter().position(|id| *id == w.id).unwrap_or(usize::MAX));
    Ok(rows)
}
pub fn save(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: Option<&Widget>,
    source: &Table,
    config: &Config,
) -> rusqlite::Result<()> {
    if !crate::runs::owner_exists(tx, bot, chat)?
        || source.bot != bot
        || !table_store::list(tx, bot)?.contains(source)
        || !columns_match(config, source)
    {
        return Err(invalid());
    }
    let w = Widget {
        id: expected.map_or(1, |w| w.id),
        bot,
        revision: expected.map_or(1, |w| w.revision),
        source: source.id,
        source_revision: source.revision,
        config: config.clone(),
    };
    validate(&w)?;
    let raw = serde_json::to_string(config).map_err(|_| invalid())?;
    if raw.len() > 2048 {
        return Err(invalid());
    }
    let widgets = list(tx, bot)?;
    if let Some(old) = expected {
        if old.bot != bot || !widgets.contains(old) || old.source != source.id {
            return Err(invalid());
        }
        let next = old.revision.checked_add(1).ok_or_else(invalid)?;
        if tx.execute("UPDATE local_dashboard_widgets SET revision=?,source_revision=?,config=? WHERE id=? AND bot_id=? AND revision=?",params![next,source.revision,raw,old.id,bot,old.revision])?!=1{return Err(invalid());}
        tx.execute(
            "UPDATE local_dashboard_refresh SET active=0 WHERE widget_id=? AND bot_id=?",
            params![old.id, bot],
        )?;
        crate::dashboard_history::event(
            tx,
            bot,
            old.id,
            next,
            if old.source_revision != source.revision {
                "refreshed"
            } else {
                "edited"
            },
        )?;
    } else {
        if widgets.len() >= 24 {
            return Err(invalid());
        }
        tx.execute("INSERT INTO local_dashboard_widgets(bot_id,revision,source_id,source_revision,config) VALUES(?,1,?,?,?)",params![bot,source.id,source.revision,raw])?;
        let id = tx.last_insert_rowid();
        let ids = widgets.iter().map(|w| w.id).collect::<Vec<_>>();
        crate::dashboard_history::append(tx, bot, &ids, id)?;
        crate::dashboard_history::event(tx, bot, id, 1, "created")?;
    }
    Ok(())
}
pub fn duplicate(
    tx: &Transaction<'_>,
    bot: i64,
    chat: i64,
    expected: &Widget,
) -> rusqlite::Result<()> {
    let widgets = list(tx, bot)?;
    if expected.bot != bot || !widgets.contains(expected) {
        return Err(invalid());
    }
    let tables = table_store::list(tx, bot)?;
    let source = source(expected, &tables).ok_or_else(invalid)?;
    let mut config = expected.config.clone();
    let mut end = config.title.len().min(73);
    while !config.title.is_char_boundary(end) {
        end -= 1;
    }
    config.title = format!("{} copy", config.title[..end].trim_end());
    save(tx, bot, chat, None, source, &config)?;
    let id = list(tx, bot)?
        .iter()
        .find(|w| !widgets.iter().any(|old| old.id == w.id))
        .ok_or_else(invalid)?
        .id;
    crate::dashboard_history::event(tx, bot, id, 1, "duplicated")?;
    let current = widgets.iter().map(metadata).collect::<Vec<_>>();
    crate::dashboard_card_duplicate::propose_widget_duplicate(
        metadata(expected),
        &current,
        id,
        &config.title,
    )
    .map_err(|_| invalid())?;
    Ok(())
}
pub fn remove(tx: &Transaction<'_>, bot: i64, chat: i64, w: &Widget) -> rusqlite::Result<()> {
    if w.bot != bot || !crate::runs::owner_exists(tx, bot, chat)? || !list(tx, bot)?.contains(w) {
        return Err(invalid());
    }
    let ids = list(tx, bot)?.iter().map(|w| w.id).collect::<Vec<_>>();
    tx.execute(
        "DELETE FROM local_dashboard_refresh WHERE widget_id=? AND bot_id=?",
        params![w.id, bot],
    )?;
    if tx.execute(
        "DELETE FROM local_dashboard_widgets WHERE id=? AND bot_id=? AND revision=?",
        params![w.id, bot, w.revision],
    )? != 1
    {
        return Err(invalid());
    }
    crate::dashboard_history::remove(tx, bot, &ids, w.id)?;
    crate::dashboard_history::event(tx, bot, w.id, w.revision, "removed")?;
    Ok(())
}
pub(crate) fn columns_match(config: &Config, table: &Table) -> bool {
    config.column < table.data.columns.len()
        && config
            .label_column
            .as_ref()
            .is_none_or(|name| table.data.columns.iter().filter(|c| *c == name).count() == 1)
        && config.filter.as_ref().is_none_or(|f| {
            table
                .data
                .columns
                .iter()
                .filter(|c| **c == f.column)
                .count()
                == 1
        })
}
/// Original row indices are retained even when a filter omits earlier rows.
pub fn selected_rows<'a>(
    w: &Widget,
    t: &'a Table,
) -> Result<Vec<(usize, &'a Vec<String>)>, &'static str> {
    if source(w, std::slice::from_ref(t)).is_none() {
        return Err("Stale or unavailable source.");
    }
    let filter = w.config.filter.as_ref().map(|f| {
        (
            t.data.columns.iter().position(|c| c == &f.column).unwrap(),
            f,
        )
    });
    Ok(t.data
        .rows
        .iter()
        .enumerate()
        .filter(|(_, r)| filter.is_none_or(|(c, f)| r[c] == f.equals))
        .collect())
}
pub fn filtered_tracker(
    w: &Widget,
    t: &Table,
) -> Result<crate::tracker_completion::TrackerSummary, String> {
    let selected = selected_rows(w, t).map_err(str::to_owned)?;
    let mut filtered = t.clone();
    filtered.data.rows = selected.into_iter().map(|(_, r)| r.clone()).collect();
    tracker(&filtered, w.config.column)
}
pub fn numeric_summary(
    w: &Widget,
    t: &Table,
) -> Result<crate::grid_range_summary::RangeSummary, &'static str> {
    if source(w, std::slice::from_ref(t)).is_none() {
        return Err("Stale or unavailable source.");
    }
    let cells = selected_rows(w, t)?
        .into_iter()
        .map(|(_, r)| vec![r[w.config.column].clone()])
        .collect::<Vec<_>>();
    if cells.is_empty() {
        return Ok(Default::default());
    }
    crate::grid_range_summary::summarize_range(&cells)
}
#[derive(Debug, PartialEq)]
pub struct BarRow {
    pub label: String,
    pub value: Option<f64>,
}
#[derive(Debug, PartialEq)]
pub struct BarPreview {
    pub rows: Vec<BarRow>,
    pub omitted: usize,
    pub scale: f64,
}
pub fn bar_preview(w: &Widget, t: &Table, limit: usize) -> Result<BarPreview, &'static str> {
    if w.config.kind != Kind::Bar || !(1..=12).contains(&limit) {
        return Err("Invalid chart settings.");
    }
    let summary = numeric_summary(w, t)?;
    let scale = summary
        .min
        .unwrap_or(0.)
        .abs()
        .max(summary.max.unwrap_or(0.).abs());
    let scale = if scale == 0. { 1. } else { scale };
    let label = w
        .config
        .label_column
        .as_ref()
        .and_then(|name| t.data.columns.iter().position(|c| c == name));
    let selected = selected_rows(w, t)?;
    let count = selected.len();
    let rows = selected
        .into_iter()
        .take(limit)
        .map(|(i, r)| BarRow {
            label: label
                .map(|c| {
                    if r[c].trim().is_empty() {
                        format!("Row {} (blank label)", i + 1)
                    } else {
                        r[c].clone()
                    }
                })
                .unwrap_or_else(|| format!("Row {}", i + 1)),
            value: r[w.config.column].trim().parse::<f64>().ok(),
        })
        .collect();
    Ok(BarPreview {
        rows,
        omitted: count.saturating_sub(limit),
        scale,
    })
}
pub fn source<'a>(w: &Widget, tables: &'a [Table]) -> Option<&'a Table> {
    tables.iter().find(|t| {
        t.bot == w.bot
            && t.id == w.source
            && t.revision == w.source_revision
            && columns_match(&w.config, t)
    })
}
pub fn tracker(
    t: &Table,
    column: usize,
) -> Result<crate::tracker_completion::TrackerSummary, String> {
    use crate::tracker_completion::{TrackerEntry, TrackerState, summarize_tracker};
    let entries =
        t.data
            .rows
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let state =
                    match r
                        .get(column)
                        .map(|v| v.trim().to_ascii_lowercase())
                        .as_deref()
                    {
                        Some("todo") => TrackerState::Todo,
                        Some("in progress") => TrackerState::InProgress,
                        Some("done") => TrackerState::Done,
                        Some("blocked") => TrackerState::Blocked,
                        _ => return Err(
                            "Tracker requires Todo, In progress, Done or Blocked for every row."
                                .to_owned(),
                        ),
                    };
                Ok(TrackerEntry {
                    id: (i + 1) as i64,
                    state,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
    summarize_tracker(&entries).map_err(str::to_owned)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dashboard_filter_projects_all_card_kinds_and_refresh_stops_on_schema_change() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE archived_conversations(chat_id INTEGER PRIMARY KEY);CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        crate::dispatch_pause::migrate(&tx).unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let mut d=table_store::parse(r#"{"columns":["Group","Value","Status"],"rows":[["Other","100","Todo"],["A","-3","Done"],["A","5","Blocked"],["a","20","Done"],["","0","Todo"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Filtered", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let mut config = Config {
            title: "Filtered".into(),
            kind: Kind::Bar,
            size: Size::M,
            column: 1,
            aggregate: Aggregate::Sum,
            label_column: None,
            filter: Some(Filter {
                column: "Group".into(),
                equals: "A".into(),
            }),
        };
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(
            selected_rows(&w, &t)
                .unwrap()
                .iter()
                .map(|(i, _)| *i)
                .collect::<Vec<_>>(),
            vec![1, 2]
        );
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, Some(2.));
        let bar = bar_preview(&w, &t, 1).unwrap();
        assert_eq!(bar.scale, 5.);
        assert_eq!(bar.omitted, 1);
        assert_eq!(bar.rows[0].label, "Row 2");
        assert_eq!(bar.rows[0].value, Some(-3.));
        let mut other = t.clone();
        other.bot = 1;
        assert!(selected_rows(&w, &other).is_err());
        let mut stale = t.clone();
        stale.revision += 1;
        assert!(selected_rows(&w, &stale).is_err());
        config.kind = Kind::Tracker;
        config.column = 2;
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let summary = filtered_tracker(&w, &t).unwrap();
        assert_eq!((summary.total, summary.done, summary.blocked), (2, 1, 1));
        config.filter.as_mut().unwrap().equals = "missing".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(filtered_tracker(&w, &t).unwrap().done_percent, None);
        config.kind = Kind::Metric;
        config.column = 1;
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, None);
        config.filter.as_mut().unwrap().equals = "".into();
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        assert_eq!(numeric_summary(&w, &t).unwrap().sum, Some(0.));
        crate::dashboard_refresh::configure(&tx, 0, 10, &w, None, 60, 100).unwrap();
        d.columns[0] = "Renamed".into();
        table_store::save(&tx, 0, 10, Some(&t), "Filtered", &d).unwrap();
        assert!(crate::dashboard_refresh::tick(&tx, 0, 160).unwrap());
        assert!(!crate::dashboard_refresh::list(&tx, 0).unwrap()[0].active);
        assert_eq!(list(&tx, 0).unwrap()[0], w);
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap()[0].config.filter, config.filter);
    }
    #[test]
    fn metric_aggregation_and_signed_bars_are_exact_and_revision_pinned() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY);CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER);INSERT INTO bots VALUES(0),(1);INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let d=table_store::parse(r#"{"columns":["Label","Value"],"rows":[["Loss","-4"],["Gain","2"],["Flat","0"],["Missing",""],["Text","unknown"],["Large","10"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Metrics", &d).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let legacy: Config =
            serde_json::from_str(r#"{"title":"Legacy","kind":"Metric","size":"M","column":1}"#)
                .unwrap();
        assert_eq!(legacy.aggregate, Aggregate::Sum);
        assert!(legacy.label_column.is_none());
        let mut config = Config {
            aggregate: Aggregate::Mean,
            ..legacy
        };
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let summary = numeric_summary(&w, &t).unwrap();
        assert_eq!((summary.numeric, summary.missing, summary.text), (4, 1, 1));
        assert_eq!(
            Aggregate::ALL.map(|a| a.value(&summary)),
            [Some(8.), Some(2.), Some(-4.), Some(10.), Some(4.)]
        );
        assert_eq!(w.config.aggregate.value(&summary), Some(2.));
        assert_eq!(Aggregate::Mean.value(&Default::default()), None);
        assert_eq!(Aggregate::NumericCount.value(&Default::default()), Some(0.));
        config.kind = Kind::Bar;
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        config.aggregate = Aggregate::Sum;
        config.label_column = Some("Label".into());
        save(&tx, 0, 10, Some(&w), &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        let chart = bar_preview(&w, &t, 5).unwrap();
        assert_eq!(chart.scale, 10.);
        assert_eq!(chart.omitted, 1);
        assert_eq!(
            chart.rows.iter().map(|r| r.value).collect::<Vec<_>>(),
            vec![Some(-4.), Some(2.), Some(0.), None, None]
        );
        assert_eq!(chart.rows[0].label, "Loss");
        assert!(bar_preview(&w, &t, 13).is_err());
        let mut stale = t.clone();
        stale.revision += 1;
        assert!(bar_preview(&w, &stale, 5).is_err());
        let mut other = t.clone();
        other.bot = 1;
        assert!(numeric_summary(&w, &other).is_err());
        duplicate(&tx, 0, 10, &w).unwrap();
        let copy = list(&tx, 0).unwrap().pop().unwrap();
        assert_eq!(copy.config.label_column, Some("Label".into()));
        let mut bad = t.clone();
        bad.data.rows[5][1] = "NaN".into();
        assert!(bar_preview(&w, &bad, 3).is_err());
        config.label_column = Some("Missing column".into());
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        tx.commit().unwrap();
        assert_eq!(list(&c, 0).unwrap().len(), 2);
    }
    #[test]
    fn widget_source_revision_and_owner_are_explicit() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE bots(id INTEGER PRIMARY KEY); CREATE TABLE chats(id INTEGER PRIMARY KEY,bot_id INTEGER); INSERT INTO bots VALUES(0),(1); INSERT INTO chats VALUES(10,0),(11,1);").unwrap();
        let tx = c.transaction().unwrap();
        table_store::migrate(&tx).unwrap();
        migrate(&tx).unwrap();
        let data =
            table_store::parse(r#"{"columns":["Status"],"rows":[["Done"],["Todo"]]}"#).unwrap();
        table_store::save(&tx, 0, 10, None, "Tracker", &data).unwrap();
        let t = table_store::list(&tx, 0).unwrap().remove(0);
        let config = Config {
            title: "Project".into(),
            kind: Kind::Tracker,
            size: Size::M,
            column: 0,
            aggregate: Aggregate::Sum,
            label_column: None,
            filter: None,
        };
        assert!(save(&tx, 1, 11, None, &t, &config).is_err());
        save(&tx, 0, 10, None, &t, &config).unwrap();
        let w = list(&tx, 0).unwrap().remove(0);
        duplicate(&tx, 0, 10, &w).unwrap();
        let copy = list(&tx, 0).unwrap().pop().unwrap();
        assert_ne!(copy.id, w.id);
        assert_eq!(copy.source_revision, w.source_revision);
        let expected = list(&tx, 0).unwrap();
        crate::dashboard_history::move_card(&tx, 0, 10, &expected, &copy, true).unwrap();
        assert_eq!(list(&tx, 0).unwrap()[0].id, copy.id);
        let widgets = list(&tx, 0).unwrap();
        let layout = crate::dashboard_layout_store::get(&tx, 0, &widgets).unwrap();
        let old = layout.rects[0];
        let smaller = crate::dashboard_grid_layout::WidgetRect { width: 6, ..old };
        crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, old, smaller).unwrap();
        assert!(crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, old, smaller).is_err());
        let layout = crate::dashboard_layout_store::get(&tx, 0, &widgets).unwrap();
        let other = layout.rects[1];
        let collision = crate::dashboard_grid_layout::WidgetRect { row: 0, ..other };
        assert!(
            crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, other, collision).is_err()
        );
        let side = crate::dashboard_grid_layout::WidgetRect {
            row: 0,
            column: 6,
            width: 6,
            ..other
        };
        crate::dashboard_layout_store::edit(&tx, 0, 10, &layout, other, side).unwrap();
        assert_eq!(
            crate::dashboard_layout_store::get(&tx, 0, &widgets)
                .unwrap()
                .rects[1],
            side
        );
        duplicate(&tx, 0, 10, &w).unwrap();
        let all = list(&tx, 0).unwrap();
        assert_eq!(
            crate::dashboard_layout_store::get(&tx, 0, &all)
                .unwrap()
                .rects
                .len(),
            3
        );
        remove(&tx, 0, 10, all.last().unwrap()).unwrap();

        assert!(crate::dashboard_history::move_card(&tx, 0, 10, &expected, &copy, true).is_err());
        assert!(crate::dashboard_history::move_card(&tx, 1, 11, &expected, &copy, true).is_err());
        assert_eq!(
            crate::dashboard_history::events(&tx, 0).unwrap()[0].action,
            "removed"
        );
        remove(&tx, 0, 10, &copy).unwrap();

        assert_eq!(tracker(&t, 0).unwrap().done_percent, Some(50));
        assert!(source(&w, std::slice::from_ref(&t)).is_some());
        table_store::save(&tx, 0, 10, Some(&t), "Updated", &data).unwrap();
        let updated = table_store::list(&tx, 0).unwrap().remove(0);
        assert!(source(&w, std::slice::from_ref(&updated)).is_none());
        assert!(save(&tx, 0, 10, Some(&w), &t, &config).is_err());
        save(&tx, 0, 10, Some(&w), &updated, &config).unwrap();
        assert!(remove(&tx, 0, 10, &w).is_err());
        let current = list(&tx, 0).unwrap().remove(0);
        assert!(source(&current, &[updated]).is_some());
        assert!(list(&tx, 1).unwrap().is_empty());
        remove(&tx, 0, 10, &current).unwrap();
        assert!(list(&tx, 0).unwrap().is_empty());
        tx.commit().unwrap();
    }
}
