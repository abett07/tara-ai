#[derive(Debug, PartialEq, Eq)]
pub enum Role {
    User,
    Assistant,
}

pub struct Message {
    pub role: Role,
    pub body: String,
    pub reacted: bool,
    pub reply_to: Option<usize>,
}

impl Message {
    pub fn new(role: Role, body: impl Into<String>) -> Self {
        Self {
            role,
            body: body.into(),
            reacted: false,
            reply_to: None,
        }
    }
}

pub const STARTERS: [(&str, &str); 3] = [
    (
        "Outline a short article",
        "Outline a short article about starting a balcony garden.",
    ),
    (
        "Draft a project update",
        "Draft a short project update for my team.",
    ),
    (
        "Explore an idea",
        "Give me three ways to explore a new creative idea.",
    ),
];

pub const ACTIVITY: [(&str, &str, &str); 5] = [
    (
        "Prepared a garden outline",
        "Organized a first draft around space, plants, and care.",
        "Today · 10:20 am",
    ),
    (
        "Drafted a team update",
        "Wrote a short status note for the next review.",
        "Today · 9:45 am",
    ),
    (
        "Collected next steps",
        "Listed three small ways to test a creative idea.",
        "Yesterday · 4:15 pm",
    ),
    (
        "Saved a sample conversation",
        "Added an example to the local workspace.",
        "Yesterday · 2:05 pm",
    ),
    (
        "Opened the workspace",
        "Loaded the example conversations and activity.",
        "Yesterday · 10:00 am",
    ),
];

#[derive(Default)]
pub struct MockChat;

impl MockChat {
    pub const LABEL: &'static str = "Local mock";
    pub fn reply(&self, history: &[Message]) -> Message {
        let prompt = history.last().map_or("", |message| message.body.as_str());
        let normalized = prompt.to_lowercase();
        let response = if normalized.contains("article") || normalized.contains("garden") {
            "Try a three-part outline:\n\n1. Start with your space. Notice how much direct sun the balcony gets.\n2. Choose two plants. Herbs and leafy greens are good candidates for small containers.\n3. Make care repeatable. Set a weekly reminder to check soil, water, and growth."
        } else if normalized.contains("update") {
            "Here’s a short draft you can adapt:\n\nThis week we finished the first draft and collected feedback. Next we’ll resolve the open questions and share the revised version for review. Please send any additional notes before the next review."
        } else if normalized.contains("idea") {
            "Start with three small experiments:\n\n1. Describe the idea in one sentence.\n2. Sketch the simplest version you could try today.\n3. Give the sketch to someone and ask what they expected to happen."
        } else {
            "I received your message. This local demo uses scripted responses. Try asking for an article outline, a project update, or ways to explore an idea."
        };
        Message::new(Role::Assistant, response)
    }
}

pub mod provider;

// Verified account registration, credential vault, and selected-provider runtime.
#[allow(dead_code)]
pub mod chatgpt;
