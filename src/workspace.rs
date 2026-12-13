#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Search,
    Feed,
    Goals,
    Spaces,
    Artifact,
    Notes,
    Ideas,
    Tasks,
    Collections,
    Library,
    Connectors,
}
impl Section {
    pub fn key(self) -> &'static str {
        match self {
            Self::Search => "search",
            Self::Feed => "feed",
            Self::Goals => "goals",
            Self::Spaces => "spaces",
            Self::Artifact => "artifact",
            Self::Notes => "notes",
            Self::Ideas => "ideas",
            Self::Tasks => "tasks",
            Self::Collections => "collections",
            Self::Library => "library",
            Self::Connectors => "connectors",
        }
    }
    pub fn from_key(s: &str) -> Option<Self> {
        match s {
            "search" => Some(Self::Search),
            "feed" => Some(Self::Feed),
            "goals" => Some(Self::Goals),
            "spaces" => Some(Self::Spaces),
            "artifact" => Some(Self::Artifact),
            "notes" => Some(Self::Notes),
            "ideas" => Some(Self::Ideas),
            "tasks" => Some(Self::Tasks),
            "collections" => Some(Self::Collections),
            "library" => Some(Self::Library),
            "connectors" => Some(Self::Connectors),
            _ => None,
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Search => "Search",
            Self::Feed => "Feed",
            Self::Goals => "Goals",
            Self::Spaces => "Spaces",
            Self::Artifact => "Garden planning notes",
            Self::Notes => "Notes",
            Self::Ideas => "Ideas",
            Self::Tasks => "Tasks",
            Self::Collections => "Collections",
            Self::Library => "Library",
            Self::Connectors => "Connectors",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Search => "Find conversations by name or message content.",
            Self::Feed => "A feed based on your interests.",
            Self::Goals => "Pick a category and tell me what you are after.",
            Self::Spaces => "Your saved artifacts and documents.",
            Self::Artifact => "A local document preview.",
            Self::Notes => "Keep your own notes in this local workspace.",
            Self::Ideas => "Capture ideas to revisit.",
            Self::Tasks => "Create tasks and track your progress.",
            Self::Collections => "Save messages and useful references for later.",
            Self::Library => "Local files and images.",
            Self::Connectors => "Browse available integration categories.",
        }
    }
}
pub struct Item {
    pub id: i64,
    pub bot: i64,
    pub section: Section,
    pub body: String,
    pub done: bool,
}

/// Per-agent workspace view. Items are filtered by owning agent before any
/// layout or count is derived, so one agent can never see another's notes.
pub struct Scope<'a> {
    pub bot: i64,
    pub items: Vec<&'a Item>,
}

impl<'a> Scope<'a> {
    pub fn new(bot: i64, items: &'a [Item]) -> Self {
        Self {
            bot,
            items: items.iter().filter(|item| item.bot == bot).collect(),
        }
    }

    pub fn section(&self, section: Section) -> impl Iterator<Item = &&'a Item> {
        self.items
            .iter()
            .filter(move |item| item.section == section)
    }

    pub fn count(&self, section: Section) -> usize {
        self.section(section).count()
    }

    pub fn open_tasks(&self) -> usize {
        self.section(Section::Tasks)
            .filter(|item| !item.done)
            .count()
    }

    pub fn total(&self) -> usize {
        self.items.len()
    }

    /// Bounded, deterministic summary used by the agent header card.
    pub fn summary(&self) -> String {
        format!(
            "{} item(s) · {} section(s) · {} open task(s)",
            self.total(),
            Section::ALL
                .iter()
                .filter(|section| self.count(**section) > 0)
                .count(),
            self.open_tasks()
        )
    }
}

impl Section {
    pub const ALL: [Section; 11] = [
        Section::Search,
        Section::Feed,
        Section::Goals,
        Section::Spaces,
        Section::Artifact,
        Section::Notes,
        Section::Ideas,
        Section::Tasks,
        Section::Collections,
        Section::Library,
        Section::Connectors,
    ];
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn summaries_and_sections_exclude_other_agents() {
        let items = vec![
            Item {
                id: 1,
                bot: 0,
                section: Section::Tasks,
                body: "Primary private".into(),
                done: false,
            },
            Item {
                id: 2,
                bot: 1,
                section: Section::Tasks,
                body: "Other private".into(),
                done: true,
            },
            Item {
                id: 3,
                bot: 1,
                section: Section::Notes,
                body: "Other notes".into(),
                done: false,
            },
        ];
        let primary = Scope::new(0, &items);
        assert_eq!(primary.total(), 1);
        assert_eq!(primary.open_tasks(), 1);
        assert_eq!(primary.count(Section::Notes), 0);
        let other = Scope::new(1, &items);
        assert_eq!(other.total(), 2);
        assert_eq!(other.open_tasks(), 0);
        assert_eq!(other.count(Section::Notes), 1);
        assert_eq!(
            Scope::new(99, &items).summary(),
            "0 item(s) · 0 section(s) · 0 open task(s)"
        );
    }
}
