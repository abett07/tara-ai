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
    pub section: Section,
    pub body: String,
    pub done: bool,
}
