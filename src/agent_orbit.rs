//! Three-column Agent Builder layout derived only from the local draft.
//!
//! The orbit is a presentation model: it never creates, grants or saves an
//! agent. Every row is derived from the same `Panel` fields the reviewed
//! preview uses, so the columns cannot disagree with the proposal. Live
//! desktop orbit windows remain gated by the browser-agent egress policy.
use crate::agent_builder::Panel;

pub const COLUMNS: usize = 3;
const MAX_TOOL_ROWS: usize = 6;
const MAX_OBJECTIVE: usize = 160;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub key: &'static str,
    pub title: &'static str,
    pub rows: Vec<String>,
    pub empty: &'static str,
}

/// Bounded excerpt that keeps a single line shape and never splits a
/// multi-byte character.
fn excerpt(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= MAX_OBJECTIVE {
        return trimmed.to_owned();
    }
    let mut out: String = trimmed.chars().take(MAX_OBJECTIVE).collect();
    out.push('…');
    out
}

pub fn columns(panel: &Panel) -> [Column; COLUMNS] {
    let name = excerpt(&panel.name.text);
    let objective = excerpt(&panel.objective.text);
    let identity = Column {
        key: "orbit-identity",
        title: "Identity",
        rows: [
            (!name.is_empty()).then(|| format!("Name · {name}")),
            (!objective.is_empty()).then(|| format!("Objective · {objective}")),
            (!panel.instructions.text.trim().is_empty()).then(|| "Instructions · present".into()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        empty: "Add a name and objective.",
    };
    let tools = panel
        .tools
        .text
        .split(',')
        .map(str::trim)
        .filter(|tool| !tool.is_empty())
        .take(MAX_TOOL_ROWS)
        .map(|tool| format!("Proposed · {}", excerpt(tool)))
        .collect::<Vec<_>>();
    let capabilities = Column {
        key: "orbit-capabilities",
        title: "Capabilities",
        rows: tools,
        empty: "No proposed capabilities. Proposals never grant access.",
    };
    let schedule = panel.schedule.text.trim();
    let review = if panel.review.is_some() {
        "Review prepared; confirm separately."
    } else {
        "Review not prepared."
    };
    let schedule_column = Column {
        key: "orbit-schedule",
        title: "Schedule & review",
        rows: [
            (!schedule.is_empty()).then(|| format!("Schedule · {}", excerpt(schedule))),
            Some(review.to_owned()),
        ]
        .into_iter()
        .flatten()
        .collect(),
        empty: "",
    };
    [identity, capabilities, schedule_column]
}

/// Deterministic progress label for the header: complete columns over three.
pub fn progress(panel: &Panel) -> String {
    let done = columns(panel)
        .iter()
        .filter(|column| !column.rows.is_empty())
        .count();
    format!("{done}/{COLUMNS} panels with information · not an execution or deployment status")
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::TextEdit;

    fn panel(name: &str, objective: &str, tools: &str, schedule: &str) -> Panel {
        let mut p = Panel::default();
        p.name = TextEdit::default();
        p.name.replace_text(name);
        p.objective.replace_text(objective);
        p.tools.replace_text(tools);
        p.schedule.replace_text(schedule);
        p
    }

    #[test]
    fn columns_are_derived_and_bounded() {
        let p = panel(
            "Researcher",
            "Summarise public sources",
            "draft_note, reason, open_website",
            "Weekdays",
        );
        let c = columns(&p);
        assert_eq!(c.len(), COLUMNS);
        assert_eq!(c[0].rows[0], "Name · Researcher");
        assert_eq!(c[1].rows.len(), 3);
        assert_eq!(c[2].rows.len(), 2);
        assert!(progress(&p).starts_with("3/3"));
        assert_eq!(
            c.iter().map(|c| c.key).collect::<Vec<_>>(),
            vec!["orbit-identity", "orbit-capabilities", "orbit-schedule"]
        );
    }

    #[test]
    fn empty_draft_reports_empty_columns_without_inventing_agent_state() {
        let c = columns(&Panel::default());
        assert!(c[0].rows.is_empty());
        assert!(c[1].rows.is_empty());
        assert_eq!(c[2].rows, vec!["Review not prepared."]);
        assert!(progress(&Panel::default()).starts_with("1/3"));
        assert!(!c[1].empty.is_empty());
    }

    #[test]
    fn tool_rows_are_capped_and_whitespace_is_ignored() {
        let p = panel("A", "B", " a , ,b,c,d,e,f,g,h ", "");
        let c = columns(&p);
        assert_eq!(c[1].rows.len(), MAX_TOOL_ROWS);
        assert_eq!(c[1].rows[0], "Proposed · a");
    }

    #[test]
    fn long_objective_is_truncated_on_a_character_boundary() {
        let p = panel("A", &"é".repeat(400), "", "");
        let row = &columns(&p)[0].rows[1];
        assert!(row.ends_with('…'));
        assert!(row.chars().count() <= MAX_OBJECTIVE + 1 + "Objective · ".len());
    }
}
