use crate::{
    app::State,
    widgets::{self, icon_action},
    workspace::Section,
};
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextInput};
fn h(t: &str, k: &Kit) -> El {
    text(t)
        .font(TextStyle::new(31.0, 600.0).lh(40.0))
        .color(k.c.text_base)
        .wrap()
}
fn p(t: &str, k: &Kit) -> El {
    text(t)
        .font(TextStyle::new(15.0, 400.0).lh(22.0))
        .color(k.c.text_muted)
        .wrap()
}
fn sub(t: &str, k: &Kit) -> El {
    text(t)
        .font(TextStyle::new(17.0, 550.0).lh(23.0))
        .color(k.c.text_base)
        .wrap()
}
fn accent(k: &Kit) -> rune::Color {
    rune::color::hex(if k.dark { "#168bff" } else { "#0875e9" }).unwrap()
}
fn page_frame(key: &str, content: El, k: &Kit) -> El {
    col()
        .key(key)
        .role("main")
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .fill(k.c.page)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .items_center()
                .px(24.0)
                .py(36.0)
                .child(content.w_full().max_w(820.0)),
        )
        .scroll_bar(k)
}
fn badge_icon(g: &'static rune::Icon, _k: &Kit, color: &str) -> El {
    el().size(38.0, 38.0)
        .radius(11.0)
        .fill(rune::color::hex(color).unwrap())
        .center()
        .child(icon(g, 20.0).color(rune::Color::WHITE))
}
const FEED: [(&str, &str, &str, &str); 5] = [
    (
        "A better way to plan a small garden",
        "A practical guide to finding light, choosing hardy plants, and keeping a small outdoor space thriving.",
        "Garden & home",
        "#477c64",
    ),
    (
        "A new generation of compact creative tools",
        "A short look at lightweight desktop applications for collecting ideas, making notes and organizing daily work.",
        "Technology",
        "#44649b",
    ),
    (
        "Make a weekend project feel manageable",
        "Start with a single useful outcome, a short list of materials, and a simple plan for the first afternoon.",
        "Productivity",
        "#9b6952",
    ),
    (
        "A thoughtful approach to daily reading",
        "Save a few useful articles, jot down a question, and revisit what matters rather than opening another dozen tabs.",
        "Learning",
        "#6d589f",
    ),
    (
        "Small rituals for better focus",
        "A few realistic ways to protect attention, organize a workspace, and pause between tasks.",
        "Wellness",
        "#387b88",
    ),
];
/// Honest media label: demo feed has no real article images, so the card
/// names the topic instead of faking a photo with skeleton bars.
pub(crate) fn feed_media_label(topic: &str) -> String {
    format!("Demo preview \u{b7} {topic}")
}

fn preview_image(i: usize, topic: &str, k: &Kit) -> El {
    let colors = ["#567f73", "#4b6698", "#ae8165", "#776c9d", "#46828b"];
    let bg = rune::color::hex(colors[i % 5]).unwrap();
    col()
        .key(format!("feed-media-{i}"))
        .role("img")
        .label(feed_media_label(topic))
        .w(210.0)
        .h(118.0)
        .radius(10.0)
        .fill(bg)
        .padding(14.0)
        .gap(6.0)
        .child(
            text(topic.to_uppercase())
                .font(TextStyle::new(11.0, 600.0))
                .color(rune::Color::WHITE.alpha(0.85)),
        )
        .child(
            el().w_full()
                .grow(1.0)
                .radius(8.0)
                .fill(rune::Color::WHITE.alpha(0.2))
                .center()
                .child(
                    icon(
                        if i.is_multiple_of(2) {
                            &widgets::BULB
                        } else {
                            &widgets::NOTE
                        },
                        36.0,
                    )
                    .color(rune::Color::WHITE),
                ),
        )
        .child(
            text("Demo preview")
                .font(k.ty.small)
                .color(rune::Color::WHITE.alpha(0.85)),
        )
}

/// Empty-feed copy: says what is missing and the one next step, never a
/// bare muted line and never a live-feed claim.
pub(crate) fn feed_empty_copy() -> &'static str {
    "No live feed items yet. Edit your feed prompt above, then Generate a preview. Sample articles appear only in demo mode."
}
/// Feed search/filter predicate (pure, unit-tested): topic chip, liked-only
/// toggle and free-text query over title/description/topic.
pub(crate) fn feed_item_matches(
    title: &str,
    description: &str,
    topic: &str,
    selected_topic: Option<&str>,
    query: &str,
    liked_only: bool,
    liked: bool,
) -> bool {
    if selected_topic.is_some_and(|selected| selected != topic) {
        return false;
    }
    if liked_only && !liked {
        return false;
    }
    let q = query.trim().to_lowercase();
    q.is_empty()
        || format!("{title} {description} {topic}")
            .to_lowercase()
            .contains(&q)
}

/// Honest feed source notice: demo vs live, never a live-source claim.
pub(crate) fn feed_source_notice(demo: bool) -> &'static str {
    if demo {
        "Demo preview articles. No live feed source is connected, so nothing here is fetched or personalized yet."
    } else {
        "No live feed source is connected. Connect a source in Connectors to enable real feed items."
    }
}

pub fn feed(state: &State, k: &Kit) -> El {
    let mut body = col().gap(21.0).child(h("Feed", k)).child(
        col()
            .w_full()
            .padding(18.0)
            .gap(9.0)
            .radius(22.0)
            .fill(k.c.layer_02)
            .child(
                text("YOUR FEED PROMPT")
                    .font(TextStyle::new(11.0, 500.0))
                    .color(k.c.text_muted),
            )
            .child(
                text(&state.feed_prompt.text)
                    .font(TextStyle::new(15.0, 400.0).lh(22.0))
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(
                row()
                    .w_full()
                    .justify_end()
                    .gap(8.0)
                    .child(
                        Button::new("Edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(State::edit_feed_prompt)
                            .build(k)
                            .key("feed-edit")
                            .radius(20.0)
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Generate")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::generate_feed_preview)
                            .build(k)
                            .key("feed-generate")
                            .radius(20.0)
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            ),
    );
    if state.is_demo() {
        let mut chips = row().gap(8.0).child(
            Button::new("All topics")
                .pressed(state.feed_topic.is_none())
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.feed_topic = None)
                .build(k)
                .key("feed-topic-all")
                .h(crate::theme::TOUCH_TARGET)
                .radius(20.0),
        );
        for topic in FEED.iter().map(|item| item.2) {
            let selected = state.feed_topic.as_deref() == Some(topic);
            chips = chips.child(
                Button::new(topic)
                    .pressed(selected)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        s.feed_topic = if selected {
                            None
                        } else {
                            Some(topic.to_owned())
                        }
                    })
                    .build(k)
                    .key(format!("feed-topic-{topic}"))
                    .h(crate::theme::TOUCH_TARGET)
                    .radius(20.0),
            );
        }
        body = body.child(chips);
    }
    body = body.child(
        col()
            .key("feed-source-notice")
            .w_full()
            .padding(14.0)
            .gap(6.0)
            .radius(16.0)
            .fill(k.c.layer_01)
            .child(
                text(feed_source_notice(state.is_demo()))
                    .role("status")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            ),
    );
    if state.is_demo() {
        body = body
            .child(
                TextInput::new(&state.feed_query)
                    .label("Search feed")
                    .placeholder("Search title, topic or description")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.feed_query)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("feed-search")
                    .h(crate::theme::TOUCH_TARGET),
            )
            .child(
                row().gap(8.0).child(
                    Button::new("Liked only")
                        .pressed(state.feed_liked_only)
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.feed_liked_only = !s.feed_liked_only)
                        .build(k)
                        .key("feed-liked-only")
                        .h(crate::theme::TOUCH_TARGET)
                        .radius(20.0),
                ),
            );
        if let Some(detail_i) = state.feed_detail.filter(|i| *i < FEED.len()) {
            let (title, description, topic, _color) = FEED[detail_i];
            body = body.child(
                col()
                    .key("feed-detail")
                    .w_full()
                    .padding(18.0)
                    .gap(8.0)
                    .radius(16.0)
                    .fill(k.c.layer_02)
                    .child(sub(title, k))
                    .child(text(topic).font(k.ty.small).color(accent(k)))
                    .child(p(description, k))
                    .child(preview_image(detail_i, topic, k))
                    .child(
                        text("Demo article detail. Full text and source link need a connected live feed source.")
                            .role("status")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(
                        row().gap(8.0)
                            .child(
                                Button::new("Discuss")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| s.discuss_topic(title))
                                    .build(k)
                                    .key("feed-detail-discuss")
                                    .h(crate::theme::TOUCH_TARGET),
                            )
                            .child(
                                Button::new("Close detail")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(|s: &mut State| s.feed_detail = None)
                                    .build(k)
                                    .key("feed-detail-close")
                                    .h(crate::theme::TOUCH_TARGET),
                            ),
                    ),
            );
        }
    }
    if !state.is_demo() {
        body = body.child(
            col()
                .key("feed-empty")
                .w_full()
                .padding(18.0)
                .gap(8.0)
                .radius(16.0)
                .fill(k.c.layer_01)
                .child(sub("Your feed is empty", k))
                .child(
                    text(feed_empty_copy())
                        .role("status")
                        .font(k.ty.body)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    }
    let mut feed_shown = 0usize;
    for offset in 0..if state.is_demo() { FEED.len() } else { 0 } {
        let i = (offset + state.feed_generation as usize) % FEED.len();
        let (title, description, topic, color) = FEED[i];
        if !feed_item_matches(
            title,
            description,
            topic,
            state.feed_topic.as_deref(),
            &state.feed_query.text,
            state.feed_liked_only,
            state.feed_liked.contains(&i),
        ) {
            continue;
        }
        feed_shown += 1;
        body = body.child(
            row()
                .w_full()
                .gap(13.0)
                .child(badge_icon(&widgets::NOTE, k, color))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(8.0)
                        .child(
                            row()
                                .w_full()
                                .center_y()
                                .gap(8.0)
                                .child(sub(title, k).grow(1.0))
                                .child(text("Today").font(k.ty.small).color(k.c.text_muted))
                                .child(
                                    icon_action(&widgets::MORE, "Save feed item to Collections")
                                        .on_press(move |s: &mut State| {
                                            s.save_workspace_item(
                                                Section::Collections,
                                                title.into(),
                                            )
                                        })
                                        .build(k)
                                        .size(
                                            crate::theme::TOUCH_TARGET,
                                            crate::theme::TOUCH_TARGET,
                                        )
                                        .radius(22.0)
                                        .key(format!("feed-save-{i}")),
                                ),
                        )
                        .child(p(description, k))
                        .child(text(topic).font(k.ty.small).color(accent(k)))
                        .child(preview_image(i, topic, k))
                        .child(
                            row()
                                .gap(12.0)
                                .center_y()
                                .child(
                                    icon_action(
                                        &widgets::HEART,
                                        if state.feed_liked.contains(&i) {
                                            "Unlike"
                                        } else {
                                            "Like"
                                        },
                                    )
                                    .on_press(move |s: &mut State| s.toggle_feed_like(i))
                                    .build(k)
                                    .key(format!("feed-like-{i}"))
                                    .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                                    .radius(22.0)
                                    .fill(
                                        if state.feed_liked.contains(&i) {
                                            k.c.layer_02
                                        } else {
                                            k.c.page
                                        },
                                    ),
                                )
                                .child(
                                    Button::new("Read more")
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(move |s: &mut State| s.feed_detail = Some(i))
                                        .build(k)
                                        .h(crate::theme::TOUCH_TARGET)
                                        .key(format!("feed-detail-open-{i}")),
                                )
                                .child(
                                    Button::new("Discuss")
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(move |s: &mut State| s.discuss_topic(title))
                                        .build(k)
                                        .h(crate::theme::TOUCH_TARGET)
                                        .key(format!("feed-discuss-{i}")),
                                ),
                        ),
                ),
        );
    }
    if state.is_demo() {
        body = body.child(
            text(format!(
                "{feed_shown} of {} demo articles shown",
                FEED.len()
            ))
            .key("feed-result-count")
            .role("status")
            .font(k.ty.small)
            .color(k.c.text_muted),
        );
        if feed_shown == 0 {
            body = body.child(
                col()
                    .key("feed-no-results")
                    .w_full()
                    .padding(18.0)
                    .gap(8.0)
                    .radius(16.0)
                    .fill(k.c.layer_01)
                    .child(sub("No articles match", k))
                    .child(
                        text("Try a different search, topic, or turn off Liked only.")
                            .role("status")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(
                        Button::new("Clear filters")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| {
                                s.feed_query = Default::default();
                                s.feed_topic = None;
                                s.feed_liked_only = false;
                            })
                            .build(k)
                            .key("feed-clear-filters")
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            );
        }
    }
    page_frame("workspace-feed", body, k)
}
const IDEAS: [(&str, [(&str, &str); 3]); 5] = [
    (
        "For you",
        [
            (
                "I can turn your notes into a practical plan.",
                "Collect the next steps and turn them into something you can use today.",
            ),
            (
                "Let me build a small reading list for your interests.",
                "A focused collection, not a long list of links.",
            ),
            (
                "I can help you sketch your next project.",
                "Describe what you want to make and I'll organize the pieces.",
            ),
        ],
    ),
    (
        "Health & Fitness",
        [
            (
                "Name a habit you want to build.",
                "We can start with one small action and a simple routine.",
            ),
            (
                "Take a picture of your meal.",
                "Keep a local note about what you enjoyed.",
            ),
            (
                "Plan a gentle daily movement routine.",
                "Build a schedule that fits your time.",
            ),
        ],
    ),
    (
        "Productivity",
        [
            (
                "Turn your day into a morning brief.",
                "Gather important tasks and ideas in one place.",
            ),
            (
                "Organize a weekly plan.",
                "Make room for the work that actually matters.",
            ),
            (
                "Capture decisions and next steps.",
                "Keep a running list so you don't lose the thread.",
            ),
        ],
    ),
    (
        "Shopping",
        [
            (
                "Compare the things you are considering.",
                "Keep options and tradeoffs together.",
            ),
            (
                "Build a thoughtful gift list.",
                "Save ideas for the people you care about.",
            ),
            (
                "Keep a small project budget.",
                "Make a list of supplies before you shop.",
            ),
        ],
    ),
    (
        "Financial Management",
        [
            (
                "Plan a practical savings goal.",
                "Choose a target and break it into manageable steps.",
            ),
            (
                "Build a simple spending overview.",
                "Organize your categories and review what matters.",
            ),
            (
                "Make a list of recurring expenses.",
                "Keep track of subscriptions and revisit them when you need to.",
            ),
        ],
    ),
];
pub fn ideas(state: &State, k: &Kit) -> El {
    let mut body=col().gap(15.0).child(h("Ideas",k)).child(p("I'm always thinking about new and different ways to help you. I'll surface my favorite ideas here.",k));
    for (group_index, (group, items)) in IDEAS.into_iter().enumerate() {
        body = body.child(sub(group, k).pt(13.0));
        for (i, (title, detail)) in items.into_iter().enumerate() {
            body = body.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.0)
                    .child(badge_icon(
                        &widgets::BULB,
                        k,
                        ["#8e6e52", "#536b8e", "#64846c"][i],
                    ))
                    .child(
                        Button::new(title)
                            .variant(ButtonVariant::Ghost)
                            .label_with(move |_, ink| {
                                col()
                                    .w_full()
                                    .gap(4.0)
                                    .child(
                                        text(title)
                                            .font(TextStyle::new(15.0, 550.0))
                                            .color(ink)
                                            .wrap(),
                                    )
                                    .child(
                                        text(detail)
                                            .font(TextStyle::new(13.0, 400.0))
                                            .color(ink)
                                            .wrap(),
                                    )
                            })
                            .on_press(move |s: &mut State| s.discuss_topic(title))
                            .build(k)
                            .key(format!("idea-discuss-{group_index}-{i}"))
                            .grow(1.0)
                            .min_w(0.0)
                            .min_h(56.0)
                            .justify_start(),
                    )
                    .child(
                        icon_action(&widgets::MORE, "Save idea")
                            .on_press(move |s: &mut State| {
                                s.save_workspace_item(Section::Ideas, title.into())
                            })
                            .build(k)
                            .key(format!("idea-save-{group_index}-{i}"))
                            .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                            .radius(22.0),
                    ),
            );
        }
    }
    if state
        .workspace_items
        .iter()
        .any(|i| i.bot == state.active_bot_id() && i.section == Section::Ideas)
    {
        body = body.child(sub("Saved ideas", k));
        for item in state
            .workspace_items
            .iter()
            .filter(|i| i.bot == state.active_bot_id() && i.section == Section::Ideas)
        {
            let id = item.id;
            body = body.child(
                row()
                    .gap(8.0)
                    .w_full()
                    .child(p(&item.body, k).grow(1.0))
                    .child(
                        icon_action(k.glyph.close, "Remove idea")
                            .on_press(move |s: &mut State| s.remove_workspace_item(id))
                            .build(k)
                            .key(format!("idea-remove-{id}"))
                            .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                            .radius(22.0),
                    ),
            );
        }
    }
    page_frame("workspace-ideas", body, k)
}
/// One-line hint under each goal category so the create list scans calmly
/// instead of seven bare dense rows.
pub(crate) fn goal_category_hint(i: usize) -> &'static str {
    match i {
        0 => "Movement, sleep, food and check-ups",
        1 => "Family, friends and time together",
        2 => "Saving, spending and debt",
        3 => "Work, skills and next role",
        4 => "Hobbies and things you enjoy",
        5 => "Focus, routines and getting things done",
        _ => "Anything that does not fit above",
    }
}

pub fn goals(state: &State, k: &Kit) -> El {
    let mut body=col().gap(16.0).child(h("Goals",k)).child(p("Create goals, choose what to share with your agents, and build ordered, individually approved plans.",k)).child(sub("Create a goal",k).pt(18.0)).child(p("Pick one area to start. You can add more goals later; nothing is shared until you approve it.",k));
    if let Some(review) = crate::reviewed_file_export::generated_review(state, k) {
        body = body.child(review);
    }
    if let Some(n) = &state.fitness_goal.notice {
        body = body.child(p(n, k));
    }
    for (i, category) in [
        "Health",
        "Relationships",
        "Finance",
        "Career",
        "Interests",
        "Productivity",
        "Something else",
    ]
    .into_iter()
    .enumerate()
    {
        let chevron = k.glyph.caret_right;
        let glyph = match i {
            0 => &widgets::HEART,
            1 => &widgets::CHAT,
            2 => &widgets::NOTE,
            3 => &widgets::FOLDER,
            4 => &widgets::BULB,
            5 => &widgets::LIST,
            _ => &widgets::CHECK,
        };
        body = body.child(
            Button::new(category)
                .variant(ButtonVariant::Ghost)
                .label_with(move |style, ink| {
                    row()
                        .w_full()
                        .center_y()
                        .gap(14.0)
                        .child(icon(glyph, 21.0).color(ink))
                        .child(
                            col()
                                .grow(1.0)
                                .min_w(0.0)
                                .gap(2.0)
                                .child(text(category).font(style).color(ink))
                                .child(
                                    text(goal_category_hint(i))
                                        .font(TextStyle::new(13.0, 400.0))
                                        .color(ink)
                                        .wrap(),
                                ),
                        )
                        .child(icon(chevron, 16.0).color(ink))
                })
                .on_press(move |s: &mut State| s.begin_goal(category))
                .build(k)
                .key(format!("goal-category-{i}"))
                .w_full()
                .h(60.0)
                .justify_start(),
        );
    }
    let goal_count = state
        .workspace_items
        .iter()
        .filter(|i| i.bot == state.active_bot_id() && i.section == Section::Goals)
        .count();
    if goal_count == 0 {
        body = body.child(
            col()
                .key("goals-empty")
                .w_full()
                .padding(18.0)
                .gap(8.0)
                .radius(16.0)
                .fill(k.c.layer_01)
                .child(sub("No goals yet", k))
                .child(
                    text("Choose a category above to create your first goal. It stays private until you share an exact revision with an agent.")
                        .role("status")
                        .font(k.ty.body)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    } else {
        body = body.child(sub(&format!("Your goals ({goal_count})"), k).pt(16.0));
        for item in state
            .workspace_items
            .iter()
            .filter(|i| i.bot == state.active_bot_id() && i.section == Section::Goals)
        {
            let id = item.id;
            body = body.child(
                row()
                    .w_full()
                    .gap(9.0)
                    .center_y()
                    .padding(12.0)
                    .radius(12.0)
                    .fill(k.c.layer_01)
                    .child(
                        Button::new(if item.done { "Done" } else { "In progress" })
                            .on_press(move |s: &mut State| s.toggle_workspace_item(id))
                            .build(k)
                            .key(format!("goal-toggle-{id}"))
                            .h(44.0),
                    )
                    .child(p(&item.body, k).grow(1.0))
                    .child(
                        icon_action(k.glyph.close, "Remove goal")
                            .on_press(move |s: &mut State| s.remove_workspace_item(id))
                            .build(k)
                            .key(format!("goal-remove-{id}"))
                            .size(44.0, 44.0),
                    ),
            );
        }
    }
    if let Some(error) = &state.personal_error {
        body = body.child(p(error, k));
    }
    if !state.is_demo() {
        if !state.scoped_suggestions.is_empty() {
            body=body.child(sub("Suggested next steps · shared goals",k)).child(p("Local deterministic suggestions only. Private and completed goals are excluded. No model call or automatic action.",k));
            for suggestion in &state.scoped_suggestions {
                let snap = suggestion.clone();
                body = body.child(p(
                    &format!(
                        "Goal #{} r{} · {} — no plan yet for this revision",
                        suggestion.goal.id, suggestion.goal.revision, suggestion.goal.body
                    ),
                    k,
                ));
                if state
                    .scoped_suggestion_review
                    .as_ref()
                    .is_some_and(|(r, _)| r == suggestion)
                {
                    body=body.child(p(&format!("Exact proposed plan: {}. Separate checklist approval still required.",suggestion.steps()),k))
                        .child(Button::new("Prepare reviewed local plan").variant(ButtonVariant::Submit).on_press(State::accept_scoped_suggestion).build(k).key("scoped-suggestion-confirm"))
                        .child(Button::new("Discard review").on_press(|s:&mut State|s.scoped_suggestion_review=None).build(k));
                } else {
                    body = body.child(
                        Button::new("Review suggested next step")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.review_scoped_suggestion(&snap))
                            .build(k)
                            .key(format!("scoped-suggestion-{}", suggestion.goal.id)),
                    );
                }
            }
        }
        use crate::{context_access::Kind, personal::Change};
        body=body.child(sub("Personal goals and preferences",k))
            .child(p("Private by default. Share an exact revision with the selected agent; editing or completing revokes sharing.",k))
            .child(Button::new("Add preference").on_press(State::begin_preference).build(k).key("preference-add"));
        if !state.milestone_triggers.is_empty() {
            body=body.child(sub("Local milestone trigger history",k)).child(p("Stop retained policies here. Expired, changed or revoked source scope blocks new proposals and execution.",k));
        }
        for trigger in state
            .milestone_triggers
            .iter()
            .filter(|t| t.bot == state.active_bot_id())
        {
            let snap = trigger.clone();
            body = body.child(p(
                &format!(
                    "Milestone trigger #{} · goal #{} · item #{} r{} · {} · expires UTC epoch {}{}",
                    trigger.id,
                    trigger.goal,
                    trigger.item,
                    trigger.item_revision,
                    if trigger.status == "armed" && crate::runs::unix_now() >= trigger.expires {
                        "expired (not eligible)"
                    } else {
                        &trigger.status
                    },
                    trigger.expires,
                    trigger
                        .run
                        .map(|r| format!(" · proposal #{r}"))
                        .unwrap_or_default()
                ),
                k,
            ));
            if trigger.status != "stopped" {
                body = body.child(
                    Button::new("Review permanent milestone trigger stop")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_milestone_stop(&snap))
                        .build(k)
                        .key(format!("milestone-trigger-stop-{}", trigger.id)),
                );
            }
            if trigger.chat == state.current().id && !state.current().archived {
                if let Some(r) = state
                    .milestone_stop
                    .review
                    .as_ref()
                    .filter(|r| r.evidence.trigger == *trigger)
                {
                    let nonce = r.nonce.clone();
                    body=body.child(p("Exact five-minute permanent stop review. Pending owned proposal cancels or revokes; running, unknown and completed work retained. No recall or new dispatch.",k)).child(text(serde_json::to_string_pretty(&r.evidence).unwrap_or_default()).font(k.ty.small).wrap_anywhere()).child(Button::new("Confirm permanent milestone stop").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_milestone_stop(&nonce)).build(k).key(format!("milestone-stop-confirm-{}",trigger.id))).child(Button::new("Discard stop review").on_press(State::clear_milestone_stop).build(k));
                }
                if trigger.status == "stopped" {
                    let snap = trigger.clone();
                    body = body.child(
                        Button::new("Inspect milestone stop receipt")
                            .on_press(move |s: &mut State| s.inspect_milestone_stop(&snap))
                            .build(k)
                            .key(format!("milestone-stop-history-{}", trigger.id)),
                    );
                    if let Some((b, c, id, r, origin)) = &state.milestone_stop_history {
                        if *b == trigger.bot && *c == trigger.chat && *id == trigger.id {
                            if let Some(r) = r {
                                body = body
                                    .child(p(
                                        &format!(
                                            "Reviewed stop UTC {} · SHA-256 {}",
                                            r.stopped_at, r.digest
                                        ),
                                        k,
                                    ))
                                    .child(
                                        text(
                                            serde_json::to_string_pretty(&r.evidence)
                                                .unwrap_or_default(),
                                        )
                                        .font(k.ty.small)
                                        .wrap_anywhere(),
                                    );
                            } else {
                                body = body.child(p(
                                    match origin.as_deref() {
                                        Some("automatic") => {
                                            "Automatic safety stop; no reviewed receipt."
                                        }
                                        None => "Legacy stop; provenance unknown.",
                                        _ => "Reviewed stop receipt missing; evidence unavailable.",
                                    },
                                    k,
                                ));
                            }
                        }
                    }
                }
            }
        }
        for record in &state.personal {
            let active = state.active_bot_id();
            let shared = record.shared.contains(&active);
            let id = record.id;
            let mut card = col()
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .radius(12.0)
                .fill(k.c.layer_01)
                .child(sub(
                    &format!(
                        "{} · {}",
                        if record.kind == Kind::Goal {
                            "Goal"
                        } else {
                            "Preference"
                        },
                        record.category
                    ),
                    k,
                ))
                .child(p(&record.body, k))
                .child(p(
                    &format!(
                        "Revision {} · {}",
                        record.revision,
                        if record.shared.is_empty() {
                            "Private".into()
                        } else {
                            format!(
                                "Shared with {}",
                                record
                                    .shared
                                    .iter()
                                    .filter_map(|id| state
                                        .bots
                                        .iter()
                                        .find(|b| b.id == *id)
                                        .map(|b| b.profile.name.as_str()))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            )
                        }
                    ),
                    k,
                ));
            let chat = state.current().id;
            let selected = record.clone();
            card = card
                .child(p(&format!("Status: {}", record.status()), k))
                .child(
                    Button::new("Inspect private revision history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.inspect_personal_history(active, chat, &selected)
                        })
                        .build(k)
                        .key(format!("personal-history-{id}")),
                );
            if let Some((b, c, current, rows)) =
                state
                    .personal_history
                    .as_ref()
                    .filter(|(b, c, current, _)| {
                        *b == active && *c == chat && current == record && !state.current().archived
                    })
            {
                for v in rows.iter().rev() {
                    card=card.child(p(&format!("Revision {} · {} · {} · {} · SHA-256 {} · legacy baseline {} · restored from {:?}",v.record.revision,v.record.status(),v.record.category,v.record.body,v.digest,v.baseline,v.restored_from),k));
                    if !record.archived && !v.record.archived && v.record.revision < record.revision
                    {
                        let cur = current.clone();
                        let ver = v.clone();
                        let owner = *b;
                        let ch = *c;
                        card = card.child(
                            Button::new(format!("Review restore revision {}", v.record.revision))
                                .on_press(move |s: &mut State| {
                                    s.review_personal_restore(owner, ch, &cur, &ver)
                                })
                                .build(k)
                                .key(format!("personal-restore-{id}-{}", v.record.revision)),
                        );
                    }
                }
                if let Some((r, _)) = state
                    .personal_restore_review
                    .as_ref()
                    .filter(|(r, _)| r.current == *record && r.owner == active && r.chat == chat)
                {
                    let nonce = r.nonce.clone();
                    card = card
                        .child(crate::personal::restore_review_card(r, k))
                        .child(
                            Button::new("Confirm private restoration as new revision")
                                .variant(ButtonVariant::Submit)
                                .on_press(move |s: &mut State| s.confirm_personal_restore(&nonce))
                                .build(k)
                                .key(format!("personal-restore-confirm-{id}")),
                        );
                }
                card = card.child(
                    Button::new("Close personal history")
                        .on_press(State::close_personal_history)
                        .build(k),
                );
            }
            if record.archived {
                let remove = record.clone();
                body = body.child(
                    card.child(
                        Button::new("Remove archived record and retained history")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| {
                                s.change_personal(&remove, Change::Remove)
                            })
                            .build(k),
                    ),
                );
                continue;
            }
            let archive = record.clone();
            card = card.child(
                Button::new("Archive record (no restoration after archive)")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.change_personal(&archive, Change::Archive))
                    .build(k)
                    .key(format!("personal-archive-{id}"))
                    .h(44.0),
            );
            let edit = record.clone();
            let remove = record.clone();
            card = card.child(
                row()
                    .gap(5.0)
                    .child(
                        Button::new("Edit")
                            .on_press(move |s: &mut State| s.edit_personal(&edit))
                            .build(k)
                            .key(format!("personal-edit-{id}"))
                            .h(44.0),
                    )
                    .child(
                        Button::new("Remove")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| {
                                s.change_personal(&remove, Change::Remove)
                            })
                            .build(k)
                            .key(format!("personal-remove-{id}"))
                            .h(44.0),
                    ),
            );
            for bot in &state.bots {
                let recipient = bot.id;
                let allowed = record.shared.contains(&recipient);
                let snap = record.clone();
                card = card.child(
                    Button::new(format!(
                        "Review {} {}",
                        if allowed { "revoke from" } else { "share with" },
                        bot.profile.name
                    ))
                    .disabled(record.done && !allowed)
                    .on_press(move |s: &mut State| {
                        s.review_personal_grant(&snap, recipient, !allowed)
                    })
                    .build(k)
                    .key(format!("personal-grant-{}-{}", id, recipient))
                    .h(44.0),
                );
            }
            if let Some((r, _)) = state.personal_grant_review.as_ref().filter(|(r, _)| {
                r.record == *record && r.owner == active && r.chat == state.current().id
            }) {
                card=card.child(p(&format!("{} agent #{} read access to exact personal record #{} r{}: {} · {}. Agent-wide future eligible context; no tool authorization. Existing plan/context fences apply. Earlier disclosed data is not recalled.",if r.allow{"Grant"}else{"Revoke"},r.recipient,record.id,record.revision,record.category,record.body),k))
                    .child(Button::new("Confirm reviewed grant change").variant(ButtonVariant::Submit).on_press(State::confirm_personal_grant).build(k).key("personal-grant-confirm").h(44.0))
                    .child(Button::new("Discard grant review").on_press(|s:&mut State|s.personal_grant_review=None).build(k));
            }
            if record.kind == Kind::Goal {
                card = card.child(crate::native_fitness_goal::card(state, k, record));
                use crate::goal_tracking::{ItemKind, due_label};
                let now = crate::runs::unix_now() as i64;
                if let Ok(v) = crate::goal_tracking::progress(now, &state.tracking, id) {
                    card = card.child(p(
                        &format!(
                            "Milestones: {} of {} complete · {} overdue",
                            v.complete,
                            v.total,
                            v.overdue_ids.len()
                        ),
                        k,
                    ));
                }
                for item in state.tracking.iter().filter(|i| i.goal == id) {
                    if shared && !record.done && !item.done && item.kind == ItemKind::Milestone {
                        if let Some(r) = state.milestone_trigger_review.as_ref().filter(|r| {
                            r.item == *item
                                && r.trigger.bot == active
                                && r.trigger.chat == state.current().id
                        }) {
                            card=card.child(p(&format!("One-shot trigger for milestone #{} r{}: {}. When marked complete, prepare one checklist: {}. Expires in seven days (UTC epoch {}). No milestone text sent; separate approval required.",item.id,item.revision,item.body,crate::local_event_trigger::CHECKLIST,r.trigger.expires),k))
                            .child(Button::new("Arm exact reviewed trigger").variant(ButtonVariant::Submit).on_press(State::confirm_milestone_trigger).build(k).key("milestone-trigger-confirm"))
                            .child(Button::new("Discard trigger review").on_press(|s:&mut State|s.milestone_trigger_review=None).build(k));
                        } else {
                            let snap = item.clone();
                            card = card.child(
                                Button::new(format!(
                                    "Review completion trigger for milestone #{}",
                                    item.id
                                ))
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.review_milestone_trigger(&snap))
                                .build(k)
                                .key(format!("milestone-trigger-review-{}", item.id)),
                            );
                        }
                    }
                    if active == 0 && !state.current().archived {
                        let snap = item.clone();
                        card = card.child(
                            Button::new("Inspect private tracking history")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.inspect_tracking_history(&snap))
                                .build(k)
                                .key(format!("tracking-history-{}", item.id)),
                        );
                        if let Some((chat, current, rows)) =
                            state
                                .tracking_history
                                .as_ref()
                                .filter(|(chat, current, _)| {
                                    *chat == state.current().id && current == item
                                })
                        {
                            let _ = chat;
                            for v in rows {
                                card = card.child(p(
                                    &format!(
                                        "r{} · {} · {} · UTC due {:?} · completed {} · SHA-256 {}",
                                        v.item.revision,
                                        v.origin,
                                        v.item.body,
                                        v.item.due,
                                        v.item.done,
                                        v.digest
                                    ),
                                    k,
                                ));
                                if v.item.revision < current.revision
                                    && v.item.done == current.done
                                    && (v.item.body != current.body || v.item.due != current.due)
                                {
                                    let rev = v.item.revision;
                                    card = card.child(
                                        Button::new(format!("Review restore r{rev}"))
                                            .on_press(move |s: &mut State| {
                                                s.review_tracking_revision(Some(rev))
                                            })
                                            .build(k)
                                            .key(format!("tracking-restore-{}-{rev}", item.id)),
                                    );
                                }
                            }
                            card = card
                                .child(
                                    TextInput::new(&state.tracking_revision_body)
                                        .label("Revised private item")
                                        .on_edit(|s: &mut State| {
                                            s.tracking_revision = None;
                                            &mut s.tracking_revision_body
                                        })
                                        .height(crate::theme::TOUCH_TARGET)
                                        .build(k),
                                )
                                .child(
                                    TextInput::new(&state.tracking_revision_due)
                                        .label("Due UTC epoch seconds or blank")
                                        .on_edit(|s: &mut State| {
                                            s.tracking_revision = None;
                                            &mut s.tracking_revision_due
                                        })
                                        .height(crate::theme::TOUCH_TARGET)
                                        .build(k),
                                )
                                .child(
                                    Button::new("Review exact tracking edit")
                                        .on_press(|s: &mut State| s.review_tracking_revision(None))
                                        .build(k),
                                );
                            if let Some((r, until)) = state
                                .tracking_revision
                                .as_ref()
                                .filter(|(r, _)| r.current == *item)
                            {
                                let nonce = r.nonce.clone();
                                card=card.child(p(&format!("New revision: {} · UTC due {:?} · completion unchanged. No trigger revival.",r.body,r.due),k)).child(Button::new("Confirm reviewed tracking revision").disabled(std::time::Instant::now()>=*until).on_press(move|s:&mut State|s.confirm_tracking_revision(&nonce)).build(k));
                            }
                            card = card.child(
                                Button::new("Close tracking history")
                                    .on_press(State::clear_tracking_history)
                                    .build(k),
                            );
                        }
                    }
                    let toggle = item.clone();
                    let remove = item.clone();
                    card = card
                        .child(p(
                            &format!(
                                "{:?} · {} · {}",
                                item.kind,
                                item.body,
                                if item.done {
                                    "Completed".into()
                                } else {
                                    due_label(now, item.due)
                                }
                            ),
                            k,
                        ))
                        .child(
                            Button::new(if item.done {
                                "Reopen item"
                            } else {
                                "Mark item complete"
                            })
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.change_tracking(&toggle, false))
                            .build(k)
                            .key(format!("tracking-toggle-{}", item.id)),
                        )
                        .child(
                            Button::new("Remove tracking item")
                                .variant(ButtonVariant::Ghost)
                                .on_press(move |s: &mut State| s.change_tracking(&remove, true))
                                .build(k)
                                .key(format!("tracking-remove-{}", item.id)),
                        );
                }
                if !record.done {
                    let g = record.clone();
                    let g2 = record.clone();
                    card = card
                        .child(
                            Button::new("Add milestone")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.begin_tracking(&g, ItemKind::Milestone)
                                })
                                .build(k)
                                .key(format!("tracking-add-m-{id}")),
                        )
                        .child(
                            Button::new("Add commitment")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.begin_tracking(&g2, ItemKind::Commitment)
                                })
                                .build(k)
                                .key(format!("tracking-add-c-{id}")),
                        );
                }
                if let Some((g, kind)) = &state.tracking_edit
                    && g == record
                {
                    card = card
                        .child(p(
                            &format!("New private {kind:?} · not shared with agents"),
                            k,
                        ))
                        .child(
                            TextInput::new(&state.tracking_body)
                                .label("Description")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.tracking_body)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("tracking-body"),
                        )
                        .child(
                            TextInput::new(&state.tracking_hours)
                                .label("Due in hours (optional)")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.tracking_hours)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("tracking-hours"),
                        )
                        .child(
                            Button::new("Save tracking item")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::save_tracking)
                                .build(k),
                        )
                        .child(
                            Button::new("Discard")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.tracking_edit = None)
                                .build(k),
                        );
                }
                let toggle = record.clone();
                card = card.child(
                    Button::new(if record.done {
                        "Completed · reopen"
                    } else {
                        "Mark completed"
                    })
                    .on_press(move |s: &mut State| s.change_personal(&toggle, Change::Toggle))
                    .build(k)
                    .key(format!("personal-toggle-{id}")),
                );
                if shared && !record.done {
                    let goal = record.clone();
                    let ai_goal = record.clone();
                    card = card.child(
                        Button::new("Suggest plan with AI")
                            .variant(ButtonVariant::Outline)
                            .disabled(!state.live_allowed())
                            .on_press(move |s: &mut State| s.request_adaptive_plan(&ai_goal, None))
                            .build(k)
                            .key(format!("goal-ai-plan-{id}")),
                    );
                    card = card.child(
                        Button::new("Create ordered plan")
                            .on_press(move |s: &mut State| s.begin_plan(&goal))
                            .build(k)
                            .key(format!("goal-plan-{id}")),
                    );
                }
            }
            body = body.child(card);
        }
        {
            use crate::{
                commitment_record::{CommitmentAction as A, CommitmentState as C},
                goal_tracking::ItemKind as I,
                project_record::ProjectState as P,
            };
            let bot = state.active_bot_id();
            let now = crate::runs::unix_now() as i64;
            body=body.child(sub("Agent projects and responsibilities",k))
                .child(p(&format!("Local records for selected agent #{}. Separate from private personal goals. No automatic sharing or dispatch.",bot),k))
                .child(Button::new("New project").variant(ButtonVariant::Outline).disabled(!state.live_allowed()).on_press(|s:&mut State|s.begin_project(None)).build(k).key("new-project"));
            body = body.child(crate::project_status_sharing::panel(state, k));
            if let Some(note) = &state.project_notice {
                body = body.child(p(note, k));
            }
            if let Some((owner, old)) = &state.project_edit
                && *owner == bot
            {
                body = body
                    .child(sub(
                        if old.is_some() {
                            "Edit project"
                        } else {
                            "Create project"
                        },
                        k,
                    ))
                    .child(
                        TextInput::new(&state.project_title)
                            .label("Title")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.project_title)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("project-title"),
                    )
                    .child(
                        TextInput::new(&state.project_objective)
                            .label("Objective")
                            .width(None)
                            .height(100.)
                            .on_edit(|s: &mut State| &mut s.project_objective)
                            .build(k)
                            .key("project-objective"),
                    )
                    .child(
                        TextInput::new(&state.project_hours)
                            .label("Due in hours · blank preserves · clear removes")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.project_hours)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("project-due"),
                    );
                if old.is_some() {
                    for status in [P::Active, P::Paused, P::Completed] {
                        body = body.child(
                            Button::new(format!("{status:?}"))
                                .variant(ButtonVariant::Outline)
                                .pressed(state.project_state == status)
                                .on_press(move |s: &mut State| s.project_state = status)
                                .build(k)
                                .key(format!("project-state-{status:?}")),
                        );
                    }
                }
                body = body
                    .child(
                        Button::new("Save project")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_project)
                            .build(k)
                            .key("project-save"),
                    )
                    .child(
                        Button::new("Discard project edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.project_edit = None)
                            .build(k),
                    );
            }
            for project in state
                .projects
                .iter()
                .filter(|p| p.record.key.owner_agent == bot)
            {
                let r = &project.record;
                let id = r.key.id;
                let snap = r.clone();
                let mut card = col()
                    .w_full()
                    .gap(8.)
                    .padding(12.)
                    .radius(10.)
                    .fill(k.c.layer_01)
                    .child(sub(&format!("{} · {:?}", r.title, r.state), k))
                    .child(text(&r.objective).font(k.ty.small).wrap_anywhere())
                    .child(p(
                        &format!(
                            "Project #{id} · revision {} · {}",
                            r.key.revision,
                            crate::goal_tracking::due_label(now, r.due)
                        ),
                        k,
                    ))
                    .child(
                        Button::new("Edit project")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_project(Some(&snap)))
                            .build(k)
                            .key(format!("project-edit-{id}")),
                    );
                card = card.child(crate::project_status_sharing::project_button(state, k, r));
                let chat = state.current().id;
                let snap = r.clone();
                card = card.child(
                    Button::new("Inspect project revision history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.inspect_project_history(bot, chat, &snap))
                        .build(k)
                        .key(format!("project-history-{id}")),
                );
                if let Some((b, c, current, rows)) = &state.project_history {
                    if *b == bot && *c == chat && current == r && !state.current().archived {
                        for v in rows.iter().rev() {
                            card=card.child(p(&format!("r{} · {} · {} · {:?} · due {:?} · SHA-256 {} · current-only legacy {} · restored from {:?}",v.record.key.revision,v.record.title,v.record.objective,v.record.state,v.record.due,v.digest,v.baseline,v.source_revision),k));
                            if v.record.key.revision < r.key.revision {
                                let cur = r.clone();
                                let hist = v.clone();
                                card = card.child(
                                    Button::new(format!(
                                        "Review restoration of r{}",
                                        v.record.key.revision
                                    ))
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.review_project_restore(bot, chat, &cur, &hist)
                                    })
                                    .build(k)
                                    .key(format!("project-restore-{id}-{}", v.record.key.revision)),
                                );
                            }
                        }
                        if let Some((b, c, v, _)) = &state.project_restore {
                            if *b == bot && *c == chat && v.current.record == *r {
                                let nonce = v.nonce.clone();
                                card=card.child(p(&format!("Confirm exact current r{} {} → historical r{} {} as a NEW revision. No milestone, commitment or grant restoration. Linked-project state changes may be denied. Five-minute review.",v.current.record.key.revision,v.current.digest,v.historical.record.key.revision,v.historical.digest),k)).child(Button::new("Confirm reviewed project restoration").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_project_restore(&nonce)).build(k).key(format!("project-restore-confirm-{id}")));
                            }
                        }
                        card = card.child(
                            Button::new("Close project history")
                                .on_press(State::close_project_history)
                                .build(k),
                        );
                    }
                }

                let unresolved =
                    crate::project_links::unresolved(&state.projects, &state.project_links, id);
                let dependencies = state
                    .project_links
                    .iter()
                    .filter(|e| e.dependent == id)
                    .collect::<Vec<_>>();
                if !dependencies.is_empty() {
                    card = card.child(p(
                        &format!(
                            "{} project prerequisites · {} unresolved. Advisory only.",
                            dependencies.len(),
                            unresolved.len()
                        ),
                        k,
                    ));
                }
                for e in dependencies {
                    if let Some(q) = state
                        .projects
                        .iter()
                        .find(|q| q.record.key.id == e.prerequisite)
                    {
                        let a = r.clone();
                        let b = q.record.clone();
                        card = card
                            .child(p(
                                &format!("Requires #{} {} · {:?}", b.key.id, b.title, b.state),
                                k,
                            ))
                            .child(
                                Button::new("Remove dependency")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| {
                                        s.change_project_link(&a, &b, false)
                                    })
                                    .build(k)
                                    .key(format!("project-unlink-{id}-{}", q.record.key.id)),
                            );
                    }
                }
                let snap = r.clone();
                card = card.child(
                    Button::new("Review project prerequisite")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_project_link(&snap))
                        .build(k)
                        .key(format!("project-link-{id}")),
                );
                if state.project_link_review.as_ref() == Some(r) {
                    card=card.child(p("Choose another project ID owned by this agent. Cycles rejected. Completion never starts work automatically.",k))
                        .child(TextInput::new(&state.project_link_id).label("Prerequisite project ID").width(None).on_edit(|s:&mut State|&mut s.project_link_id).height(crate::theme::TOUCH_TARGET).build(k).key("project-link-id"))
                        .child(Button::new("Save reviewed dependency").variant(ButtonVariant::Outline).on_press(State::save_project_link).build(k))
                        .child(Button::new("Discard dependency review").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.project_link_review=None).build(k));
                }
                if let Ok(v) = crate::project_store::progress(project, now) {
                    card = card.child(p(
                        &format!(
                            "{} of {} milestones complete · {} overdue",
                            v.complete,
                            v.total,
                            v.overdue_ids.len()
                        ),
                        k,
                    ));
                }
                if let Ok(v) = crate::project_store::attention(project, now) {
                    card = card.child(p(
                        &format!(
                            "{} open commitments overdue or due within seven days",
                            v.len()
                        ),
                        k,
                    ));
                }
                for m in &project.milestones {
                    let snapshot = m.clone();
                    card = card
                        .child(p(
                            &format!(
                                "Milestone · {} · {}",
                                m.title,
                                if m.completed_at.is_some() {
                                    "Complete".into()
                                } else {
                                    crate::goal_tracking::due_label(now, m.due)
                                }
                            ),
                            k,
                        ))
                        .child(
                            Button::new(if m.completed_at.is_some() {
                                "Reopen milestone"
                            } else {
                                "Complete milestone"
                            })
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.change_project_milestone(&snapshot))
                            .build(k)
                            .key(format!("project-milestone-{}", m.key.id)),
                        );
                }
                for m in &project.commitments {
                    let snapshot = m.clone();
                    let cancel = m.clone();
                    card = card
                        .child(p(
                            &format!(
                                "Responsibility · {} · {:?} · source chat #{} · {}",
                                m.statement,
                                m.state,
                                m.key.source_chat,
                                crate::goal_tracking::due_label(now, m.due)
                            ),
                            k,
                        ))
                        .child(
                            Button::new(if m.state == C::Open {
                                "Resolve responsibility"
                            } else {
                                "Reopen responsibility"
                            })
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.change_project_commitment(
                                    id,
                                    &snapshot,
                                    if snapshot.state == C::Open {
                                        A::Resolve
                                    } else {
                                        A::Reopen
                                    },
                                )
                            })
                            .build(k)
                            .key(format!("project-commitment-{}", m.key.id)),
                        );
                    if m.state == C::Open {
                        card = card.child(crate::commitment_followup::card(state, k, r, m));
                        card = card.child(
                            Button::new("Cancel responsibility")
                                .variant(ButtonVariant::Ghost)
                                .on_press(move |s: &mut State| {
                                    s.change_project_commitment(id, &cancel, A::Cancel)
                                })
                                .build(k)
                                .key(format!("project-cancel-{}", m.key.id)),
                        );
                    }
                }
                if r.state == P::Active {
                    let a = r.clone();
                    let b = r.clone();
                    card = card
                        .child(
                            Button::new("Add milestone")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.begin_project_item(&a, I::Milestone)
                                })
                                .build(k)
                                .key(format!("project-add-m-{id}")),
                        )
                        .child(
                            Button::new("Record responsibility")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.begin_project_item(&b, I::Commitment)
                                })
                                .build(k)
                                .key(format!("project-add-c-{id}")),
                        );
                }
                if let Some((p, kind)) = &state.project_item
                    && p == r
                {
                    card = card
                        .child(sub(&format!("New {kind:?}"), k))
                        .child(
                            TextInput::new(&state.project_item_title)
                                .label("Description")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.project_item_title)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("project-item-title"),
                        )
                        .child(
                            TextInput::new(&state.project_item_hours)
                                .label("Due in hours (optional)")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.project_item_hours)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("project-item-hours"),
                        )
                        .child(
                            Button::new("Save item")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::save_project_item)
                                .build(k)
                                .key("project-item-save"),
                        )
                        .child(
                            Button::new("Discard item")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.project_item = None)
                                .build(k),
                        );
                }
                body = body.child(card.key(format!("agent-project-{id}")));
            }
            if !state.project_events.is_empty() {
                body = body.child(sub("Recent project history", k)).child(p(
                    "Latest 20 of up to 100 loaded events. Recorded UTC epoch times.",
                    k,
                ));
                if let Ok(rows) = crate::project_store::rows(&state.project_events) {
                    for line in rows.iter().take(20) {
                        body = body.child(p(line, k));
                    }
                }
            }
        }
        body = body.child(sub("Commitments needing attention", k)).child(p(
            "Private local review · overdue and next seven days. No automatic notifications.",
            k,
        ));
        let now = crate::runs::unix_now() as i64;
        if let Ok(ranked) = crate::goal_tracking::attention(now, &state.tracking) {
            if ranked.is_empty() {
                body = body.child(p("No dated open commitments in this window.", k));
            }
            for r in ranked {
                if let Some(item) = state.tracking.iter().find(|i| i.id == r.id) {
                    body = body.child(p(
                        &format!(
                            "{:?} · {} · {}",
                            r.urgency,
                            item.body,
                            crate::goal_tracking::due_label(now, item.due)
                        ),
                        k,
                    ));
                }
            }
        }
        if let Ok(brief) = crate::goal_tracking::briefing(now, &state.tracking) {
            body=body.child(sub("Local briefing preview",k)).child(p("First 12 dated upcoming items and overdue commitments. Listed seconds are stored deadline timestamps, not completion times. No completed run records or external sources supplied; no background notification.",k)).child(text(brief).font(k.ty.small).wrap_anywhere());
        }
        for item in state
            .tracking
            .iter()
            .filter(|i| !state.personal.iter().any(|g| g.id == i.goal))
        {
            let snapshot = item.clone();
            body = body
                .child(p(
                    &format!("Detached tracking item (goal removed) · {}", item.body),
                    k,
                ))
                .child(
                    Button::new("Remove detached item")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| s.change_tracking(&snapshot, true))
                        .build(k)
                        .key(format!("detached-{}", item.id)),
                );
        }
        body=body.child(sub("Specialist handoff",k)).child(p("Choose an existing specialist conversation and enter the exact task to transfer. No private goal or memory is copied automatically; both source and recipient require review.",k))
            .child(TextInput::new(&state.specialist_task).label("Task for another agent").width(None).on_edit(|s:&mut State|&mut s.specialist_task).height(crate::theme::TOUCH_TARGET).build(k).key("specialist-task"));
        body=body.child(Button::new("Request AI specialist recommendation").variant(ButtonVariant::Outline).disabled(state.specialist_task.text.trim().is_empty()||!state.live_allowed()).on_press(State::request_specialist_ai).build(k).key("specialist-ai"))
            .child(p("AI recommendation sends the explicit task and up to 20 existing conversation IDs and agent display names after approval. No other agents' private instructions are included.",k));
        body=body.child(Button::new("Suggest a team dependency plan").variant(ButtonVariant::Outline).disabled(state.specialist_task.text.trim().is_empty()||!state.live_allowed()).on_press(State::request_team_plan).build(k).key("team-ai-plan"))
            .child(p("Review the proposed assignments and dependencies before saving. Saving creates no approvals or executions.",k));
        let mut choices = state
            .conversations
            .iter()
            .filter(|c| c.bot_id != state.active_bot_id() && !c.archived)
            .map(|c| {
                let score =
                    state
                        .bots
                        .iter()
                        .find(|b| b.id == c.bot_id)
                        .map_or_else(Vec::new, |b| {
                            crate::team_registry::rank_terms(
                                &state.specialist_task.text,
                                &b.profile.name,
                                &b.instructions,
                            )
                        });
                (score, c)
            })
            .collect::<Vec<_>>();
        choices.sort_by_key(|(terms, c)| (std::cmp::Reverse(terms.len()), c.id));
        for (terms, chat) in choices.into_iter().take(20) {
            let score = terms.len();
            let bot = chat.bot_id;
            let id = chat.id;
            let name = state
                .bots
                .iter()
                .find(|b| b.id == bot)
                .map(|b| b.profile.name.as_str())
                .unwrap_or("Agent");
            body = body.child(
                Button::new(format!(
                    "Prepare for {name} · chat #{id} · {score} matching terms"
                ))
                .variant(ButtonVariant::Outline)
                .disabled(state.specialist_task.text.trim().is_empty() || !state.live_allowed())
                .on_press(move |s: &mut State| s.prepare_specialist_handoff(bot, id))
                .build(k)
                .key(format!("specialist-handoff-{id}")),
            );
            if !terms.is_empty() {
                body = body.child(p(
                    &format!(
                        "Matched terms: {}",
                        terms
                            .iter()
                            .take(12)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                    k,
                ));
            }
        }
        body=body.child(sub("Dependency batches",k))
            .child(p("Create a bounded team task list as JSON. Each object needs id, bot, chat, dependencies (task ID array), and task (explicit text). Independent ready tasks can be queued together; recipient completion is required before a dependent task becomes ready.",k))
            .child(TextInput::new(&state.team_spec).label("Team task JSON").width(None).height(100.).on_edit(|s:&mut State|&mut s.team_spec).build(k).key("team-spec"))
            .child(Button::new("Save dependency batch").variant(ButtonVariant::Outline).disabled(crate::team_batches::parse(&state.team_spec.text).is_err()||!state.live_allowed()).on_press(State::create_team_batch).build(k).key("team-create"));
        for b in state
            .team_batches
            .iter()
            .filter(|b| b.bot == state.active_bot_id())
        {
            body = body.child(sub(
                &format!(
                    "Team #{} · {}/{} complete",
                    b.id,
                    b.ready.completed_count,
                    b.tasks.len()
                ),
                k,
            ));
            for (t, n) in b.tasks.iter().zip(&b.nodes) {
                body = body.child(p(
                    &format!(
                        "Task {} · agent #{}/chat #{} · {:?} · dependencies {:?} · {}",
                        t.id, t.bot, t.chat, n.state, t.dependencies, t.task
                    ),
                    k,
                ));
            }
            let worker = b.clone();
            let enable = b.worker_until.is_none();
            body=body.child(p("Supervised mode replaces foreground auto mode: exact batch, 24-hour expiry; proposal creation only. Pause/revision changes or terminal errors stop progression.",k))
                .child(Button::new(if enable{"Enable supervised progression (24h)"}else{"Disable supervised progression"}).variant(ButtonVariant::Outline).disabled(b.stopped||b.chat!=state.current().id||!state.live_allowed()).on_press(move|s:&mut State|s.set_team_worker(&worker,enable)).build(k).key(format!("team-worker-{}",b.id)));
            for a in &b.retryable {
                let snap = b.clone();
                let attempt = a.clone();
                body = body.child(
                    Button::new(format!(
                        "Propose fresh retry for failed task {} (run #{})",
                        a.task, a.child
                    ))
                    .variant(ButtonVariant::Outline)
                    .disabled(b.chat != state.current().id || !state.live_allowed())
                    .on_press(move |s: &mut State| s.retry_team_failed(&snap, &attempt))
                    .build(k)
                    .key(format!("team-retry-{}-{}", b.id, a.task)),
                );
            }
            if b.ready.completed_count == b.tasks.len() {
                let id = b.id;
                body = body.child(
                    Button::new("Propose synthesis of this batch's shared excerpts")
                        .variant(ButtonVariant::Outline)
                        .disabled(b.chat != state.current().id || !state.live_allowed())
                        .on_press(move |s: &mut State| {
                            s.request_team_assist(crate::team_ai::Input::SynthesizeBatch {
                                batch: id,
                            })
                        })
                        .build(k)
                        .key(format!("team-synthesis-{id}")),
                );
            }
            let auto_snapshot = b.clone();
            let enabled = !b.auto_queue;
            body=body.child(Button::new(if b.auto_queue{"Pause automatic proposal progression"}else{"Enable automatic proposal progression"}).variant(ButtonVariant::Outline)
                .disabled(b.stopped||b.chat!=state.current().id||!state.live_allowed())
                .on_press(move|s:&mut State|s.set_team_auto(&auto_snapshot,enabled)).build(k).key(format!("team-auto-{}",b.id)))
                .child(p(if b.auto_queue{"Automatic mode: ready handoffs are queued for review while the app is running. Errors and uncertain outcomes pause the batch."}else{"Manual mode: queue each set of ready tasks yourself."},k));
            let snapshot = b.clone();
            body = body.child(
                Button::new(format!(
                    "Queue {} ready handoffs for review",
                    b.ready.ready_ids.len()
                ))
                .variant(ButtonVariant::Outline)
                .disabled(
                    b.stopped
                        || b.ready.ready_ids.is_empty()
                        || b.chat != state.current().id
                        || !state.live_allowed(),
                )
                .on_press(move |s: &mut State| s.queue_team_batch(&snapshot))
                .build(k)
                .key(format!("team-queue-{}", b.id)),
            );
        }
        body = body.child(crate::team_batches::card(state, k));
        body=body.child(sub("Reusable procedures",k)).child(p("Local, owner-reviewed workflow and skill references. Reuse copies text to chat; it does not execute or grant tools.",k));
        body = body.child(crate::native_installed_skills::card(state, k));
        for proc in state
            .procedures
            .iter()
            .filter(|p| p.bot == state.active_bot_id())
            .take(30)
        {
            let derived = state.memory_skill_sources.get(&proc.id);
            if let Some(src) = derived {
                body = body.child(p(
                    &format!(
                        "Memory-derived skill {} v{} · source memory #{} r{} · {}",
                        proc.name,
                        proc.revision,
                        src.memory,
                        src.revision,
                        if src.current {
                            "current"
                        } else {
                            "invalidated; no future use"
                        }
                    ),
                    k,
                ));
                if !src.current {
                    continue;
                }
            }
            let snapshot = proc.clone();
            body = body.child(
                Button::new(format!(
                    "{} {} · {} v{}",
                    if derived.is_some() {
                        "Propose task using"
                    } else {
                        "Reuse"
                    },
                    proc.kind,
                    proc.name,
                    proc.revision
                ))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.reuse_procedure(&snapshot))
                .build(k)
                .key(format!("procedure-{}", proc.id)),
            );
            if derived.is_some() && state.memory_skill_reuse.as_ref() == Some(proc) {
                body=body.child(p("The skill and task are sent only after a separate Reason approval. No memory or personal context is added.",k))
                    .child(TextInput::new(&state.memory_skill_task).label("Task for reviewed skill").width(None).height(80.).on_edit(|s:&mut State|&mut s.memory_skill_task).build(k).key("memory-skill-task"))
                    .child(Button::new("Propose skill task for review").variant(ButtonVariant::Outline).on_press(State::propose_memory_skill_reuse).build(k).key("memory-skill-task-propose"))
                    .child(Button::new("Discard task").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.memory_skill_reuse=None).build(k));
            }
            if let Some(label) = state.skill_evaluations.get(&proc.id) {
                body = body.child(p(label, k));
            }
            if proc.kind == "skill" {
                use crate::skill_selection::Action;
                let current = state.skill_selections.get(&proc.name);
                let preferred = current.is_some_and(|s| s.active && s.procedure == proc.id);
                body = body.child(p(
                    if preferred {
                        "Preferred revision · explicit reuse only"
                    } else if derived.is_some() {
                        "Candidate · controlled live benchmark required before reuse"
                    } else {
                        "Saved skill reference · not preferred"
                    },
                    k,
                ));
                if preferred || state.promoted_skills.contains(&proc.id) {
                    let snapshot = proc.clone();
                    let expected = current.cloned();
                    body = body.child(
                        Button::new(if preferred {
                            "Deactivate preferred revision"
                        } else {
                            "Restore previously promoted revision"
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.change_preferred_skill(
                                &snapshot,
                                expected.as_ref(),
                                if preferred {
                                    Action::Deactivate
                                } else {
                                    Action::Restore
                                },
                            )
                        })
                        .build(k)
                        .key(format!("preferred-skill-{}", proc.id)),
                    );
                }
                if derived.is_none() && !preferred && state.skill_evidence.contains_key(&proc.id) {
                    let snapshot = proc.clone();
                    body = body.child(
                        Button::new("Review promotion eligibility")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_skill_promotion(&snapshot))
                            .build(k)
                            .key(format!("promote-skill-{}", proc.id)),
                    );
                }
                if let Some((p0, _, e)) = &state.promotion_edit
                    && p0 == proc
                {
                    body=body.child(p(&format!("Evidence #{} · owner-scored comparison, not independently verified. Adjust suggested thresholds before selecting this revision.",e.id),k))
                        .child(TextInput::new(&state.promotion_policy).label("Promotion thresholds (JSON)").width(None).height(70.).on_edit(|s:&mut State|&mut s.promotion_policy).build(k).key("skill-promotion-policy"));
                    let result = serde_json::from_str::<crate::skill_selection::Policy>(
                        &state.promotion_policy.text,
                    )
                    .ok()
                    .and_then(|p| crate::skill_selection::eligibility(e, &p).ok());
                    if let Some(v) = &result {
                        body = body.child(p(
                            &format!(
                                "{} complete pairs · {}",
                                v.complete_pairs,
                                if v.is_eligible() {
                                    "Meets selected thresholds".into()
                                } else {
                                    format!("{:?}", v.reasons)
                                }
                            ),
                            k,
                        ));
                    }
                    body = body
                        .child(
                            Button::new("Select preferred revision")
                                .variant(ButtonVariant::Submit)
                                .disabled(!result.is_some_and(|v| v.is_eligible()))
                                .on_press(State::save_skill_promotion)
                                .build(k)
                                .key("skill-promotion-save"),
                        )
                        .child(
                            Button::new("Discard promotion review")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.promotion_edit = None)
                                .build(k),
                        );
                }
            }
            if proc.kind == "skill" && derived.is_none() {
                let snapshot = proc.clone();
                body = body.child(
                    Button::new("Record paired skill evaluation")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_skill_evaluation(&snapshot))
                        .build(k)
                        .key(format!("evaluate-skill-{}", proc.id)),
                );
            }
            if proc.kind == "skill" {
                let snap = proc.clone();
                body = body.child(
                    Button::new("Create controlled benchmark")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_controlled_benchmark(&snap))
                        .build(k)
                        .key(format!("benchmark-new-{}", proc.id)),
                );
                if state.benchmark_edit.as_ref() == Some(proc) {
                    body=body.child(p("Enter 1–6 reviewed case objects with label, input, source. Rubric is your explicit scoring standard. Both arms use the saved skill/context contract; memory-derived pairs exclude Soul, memory and personal context. Review actual provider/model separately.",k))
                        .child(TextInput::new(&state.benchmark_cases).label("Case JSON array").width(None).height(100.).on_edit(|s:&mut State|&mut s.benchmark_cases).build(k).key("benchmark-cases"))
                        .child(TextInput::new(&state.benchmark_rubric).label("Scoring rubric").width(None).height(80.).on_edit(|s:&mut State|&mut s.benchmark_rubric).build(k).key("benchmark-rubric"))
                        .child(Button::new("Save cases and propose paired runs").variant(ButtonVariant::Outline).on_press(State::save_controlled_benchmark).build(k))
                        .child(Button::new("Discard benchmark draft").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.benchmark_edit=None).build(k));
                }
            }
            if state.evaluation_edit.as_ref() == Some(proc) {
                body=body.child(p("Enter actual owner-scored baseline and skill-assisted results, 0–100, with unique case IDs. Null means missing. This is descriptive evidence, not an automated benchmark or promotion.",k))
                    .child(TextInput::new(&state.evaluation_cases).label("Paired score JSON array").width(None).height(90.).on_edit(|s:&mut State|&mut s.evaluation_cases).build(k).key("skill-eval-cases"));
                let result = crate::team_registry::evaluate(&state.evaluation_cases.text);
                if let Ok(v) = &result {
                    body = body.child(p(
                        &format!(
                            "{} wins · {} ties · {} losses · {} missing · mean difference {:?}",
                            v.wins, v.ties, v.losses, v.missing_pairs, v.mean_paired_difference
                        ),
                        k,
                    ));
                }
                body = body
                    .child(
                        Button::new("Save evaluation evidence")
                            .variant(ButtonVariant::Submit)
                            .disabled(result.is_err())
                            .on_press(State::save_skill_evaluation)
                            .build(k)
                            .key("skill-eval-save"),
                    )
                    .child(
                        Button::new("Discard evaluation")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.evaluation_edit = None)
                            .build(k),
                    );
            }
        }
        body=body.child(sub("Controlled learning evidence",k)).child(p("Paired approved runs and explicit owner scoring. Activation requires observed live execution matching reviewed provider configuration for every arm. Provider-reported model identity and token usage are not measured.",k));
        if let Some(note) = &state.benchmark_notice {
            body = body.child(p(note, k));
        }
        for b in state
            .controlled_benchmarks
            .iter()
            .filter(|b| b.bot == state.active_bot_id())
            .take(10)
        {
            let snap = b.clone();
            body = body
                .child(p(
                    &format!(
                        "Benchmark #{} · skill #{} v{} · rubric: {}",
                        b.id,
                        b.skill,
                        b.revision,
                        b.rubric.as_deref().unwrap_or("Legacy hash-only rubric")
                    ),
                    k,
                ))
                .child(
                    Button::new("Summarize recorded comparisons")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.summarize_controlled_benchmark(&snap))
                        .build(k)
                        .key(format!("bench-summary-{}", b.id)),
                );
            let activation = b.clone();
            body = body.child(
                Button::new("Review activation from scored pairs")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_benchmark_activation(&activation))
                    .build(k)
                    .key(format!("bench-activation-{}", b.id)),
            );
            for (label, a, z) in &b.pairs {
                body = body.child(p(label, k));
                for (arm, id) in [("Baseline", a), ("Skill-assisted", z)] {
                    let run = state.runs.iter().find(|r| r.id == *id && r.bot == b.bot);
                    body = body.child(p(
                        &format!(
                            "{arm} #{id} · {}",
                            run.map_or("Not loaded".into(), |r| format!("{:?}", r.status))
                        ),
                        k,
                    ));
                    if let Some(o) = b.runtime.iter().find(|o| o.run == *id) {
                        body=body.child(p(&format!("Observed client execution: {} · {} ms · reviewed provider config {}",if o.live&&o.streamed{"live stream"}else{"offline or immediate"},o.elapsed_ms,if o.matches_reviewed_provider{"matched"}else{"mismatched"}),k));
                    } else {
                        body = body.child(p("Execution configuration evidence not recorded.", k));
                    }
                    if let Some(r) = run.filter(|r| r.status == crate::runs::Status::Completed) {
                        if b.scored.contains(id) {
                            body = body.child(p("Owner score recorded", k));
                        } else if b.rubric.is_some() {
                            let br = b.clone();
                            let rr = r.clone();
                            body = body.child(
                                Button::new("Review completed output and score")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.review_benchmark_score(&br, &rr)
                                    })
                                    .build(k)
                                    .key(format!("bench-score-{}", r.id)),
                            );
                        }
                    }
                }
            }
        }
        if let Some(a) = state
            .benchmark_activation
            .as_ref()
            .filter(|a| a.procedure.bot == state.active_bot_id())
        {
            body=body.child(sub("Review controlled activation",k))
                .child(p(&format!("Benchmark #{} · {} v{} · minimum 3 complete scored pairs, no losses, mean improvement at least 5 points. Source and score provenance remain linked to this selection.",a.benchmark,a.procedure.name,a.procedure.revision),k))
                .child(text(&a.scores).color(k.c.text_base).wrap())
                .child(Button::new("Approve this skill activation").on_press(State::confirm_benchmark_activation).build(k).key("benchmark-activation-confirm"))
                .child(Button::new("Cancel activation review").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.benchmark_activation=None).build(k));
        }
        if let Some((b, r)) = &state.benchmark_score_edit {
            body = body
                .child(sub(
                    &format!("Score run #{} · benchmark #{}", r.id, b.id),
                    k,
                ))
                .child(p(b.rubric.as_deref().unwrap_or(""), k))
                .child(
                    text(r.result.as_deref().unwrap_or(""))
                        .font(k.ty.small)
                        .wrap_anywhere(),
                )
                .child(
                    TextInput::new(&state.benchmark_score)
                        .label("Score 0–10000 basis points")
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.benchmark_score)
                        .height(crate::theme::TOUCH_TARGET)
                        .build(k)
                        .key("benchmark-score"),
                )
                .child(
                    TextInput::new(&state.benchmark_evidence)
                        .label("Independent review evidence / rationale")
                        .width(None)
                        .height(80.)
                        .on_edit(|s: &mut State| &mut s.benchmark_evidence)
                        .build(k)
                        .key("benchmark-evidence"),
                )
                .child(
                    Button::new("Record my reviewed score")
                        .variant(ButtonVariant::Outline)
                        .on_press(State::save_benchmark_score)
                        .build(k),
                )
                .child(
                    Button::new("Discard score review")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.benchmark_score_edit = None)
                        .build(k),
                );
        }
        let tasks = state
            .coordinator_handoffs
            .iter()
            .filter(|h| {
                state
                    .runs
                    .iter()
                    .any(|r| r.id == h.parent && r.bot == state.active_bot_id())
            })
            .map(|h| crate::responsibility_summary::TaskResponsibility {
                task_id: h.child,
                agent_id: h.recipient,
                state: match h.status {
                    crate::runs::Status::Completed => {
                        crate::responsibility_summary::ResponsibilityState::Done
                    }
                    crate::runs::Status::AwaitingApproval | crate::runs::Status::Approved => {
                        crate::responsibility_summary::ResponsibilityState::Pending
                    }
                    crate::runs::Status::Running => {
                        crate::responsibility_summary::ResponsibilityState::Active
                    }
                    _ => crate::responsibility_summary::ResponsibilityState::Blocked,
                },
            })
            .take(200)
            .collect::<Vec<_>>();
        if let Ok(groups) = crate::responsibility_summary::summarize_responsibilities(&tasks) {
            body = body.child(sub("Specialist responsibilities (latest 200)", k));
            for g in groups {
                body = body.child(p(
                    &format!(
                        "Agent #{} · {} assigned · {} open · {} done · {} blocked",
                        g.agent_id, g.assigned, g.open, g.done, g.blocked
                    ),
                    k,
                ));
            }
        }
        // Do not display a previously cached excerpt after source/link changes.
        let verified = state
            .store
            .as_ref()
            .map(|store| store.shared_results(state.active_bot_id()));
        if let Some(Ok(shares)) = verified {
            if !shares.is_empty() {
                body = body
                    .child(
                        Button::new("Aggregate shared results in Spaces")
                            .variant(ButtonVariant::Outline)
                            .on_press(State::aggregate_shared_results)
                            .build(k)
                            .key("aggregate-shared-results"),
                    )
                    .child(
                        Button::new("Prepare AI synthesis of shared results")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| {
                                s.request_team_assist(crate::team_ai::Input::Synthesize)
                            })
                            .build(k)
                            .key("synthesize-shared-results"),
                    );
            }
            for shared in shares.iter().take(20) {
                body = body
                    .child(sub(
                        &format!(
                            "Shared result · handoff #{} · recipient run #{}",
                            shared.parent, shared.child
                        ),
                        k,
                    ))
                    .child(p("Verified local exact excerpt; not external evidence.", k))
                    .child(
                        text(&shared.body)
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .wrap_anywhere(),
                    );
            }
        } else if state.store.is_some() {
            body = body.child(p(
                "Shared result evidence unavailable or invalid; no excerpt or synthesis inferred.",
                k,
            ));
        }
        body = body.child(sub("Durable plans", k));
        for plan in state
            .plans
            .iter()
            .filter(|p| p.bot == state.active_bot_id())
        {
            let id = plan.id;
            let mut card = col()
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .radius(12.0)
                .fill(k.c.layer_01)
                .child(sub(&format!("Plan #{} · {}", id, plan.status), k))
                .child(p(&plan.goal_text, k));
            for (i, step) in plan.steps.iter().enumerate() {
                let status = step
                    .run
                    .and_then(|id| state.runs.iter().find(|r| r.id == id))
                    .map(|r| r.status.label())
                    .unwrap_or("Not yet proposed");
                card = card.child(p(
                    &format!(
                        "{}. {} — {} · {}",
                        i + 1,
                        step.operation.label(),
                        step.payload,
                        status
                    ),
                    k,
                ));
            }
            let completed = plan
                .steps
                .iter()
                .filter(|step| {
                    step.run
                        .and_then(|id| state.runs.iter().find(|r| r.id == id))
                        .is_some_and(|r| r.status == crate::runs::Status::Completed)
                })
                .count();
            card = card.child(p(
                &format!("{completed}/{} steps completed", plan.steps.len()),
                k,
            ));
            if plan.status == "blocked" && plan.chat == state.current().id {
                let snapshot = plan.clone();
                card=card.child(Button::new("Suggest revised plan").variant(ButtonVariant::Outline).disabled(!state.live_allowed()).on_press(move|s:&mut State|s.revise_blocked_plan(&snapshot)).build(k).key(format!("plan-revise-{id}")))
                    .child(p("Only known terminal outcomes can be revised; unknown outcomes and delegated work require reconciliation.",k));
            }
            let tracker = plan.clone();
            card = card.child(
                Button::new("Prepare plan tracker in Spaces")
                    .variant(ButtonVariant::Outline)
                    .disabled(!state.live_allowed())
                    .on_press(move |s: &mut State| s.prepare_plan_tracker(&tracker))
                    .build(k)
                    .key(format!("plan-tracker-{id}")),
            );
            if plan.status == "completed" {
                let snapshot = plan.clone();
                card = card.child(
                    Button::new("Save reusable workflow")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.save_workflow_template(&snapshot))
                        .build(k)
                        .key(format!("workflow-save-{id}")),
                );
            }
            if plan.status == "active" {
                let snapshot = plan.clone();
                card = card.child(
                    Button::new("Review permanent stop of remaining steps")
                        .on_press(move |s: &mut State| s.cancel_plan(&snapshot))
                        .build(k)
                        .key(format!("plan-cancel-{id}")),
                );
            }
            if plan.chat == state.current().id && !state.current().archived {
                if let Some(r) = state.plan_stop.review.as_ref().filter(|r| r.plan == *plan) {
                    let nonce = r.nonce.clone();
                    card=card.child(p("Exact plan stop review: no progression, dispatch or recall of prior effects. Awaiting runs cancelled; approved runs revoked. Running, unknown, completed and independent work retained.",k))
                        .child(text(serde_json::to_string_pretty(&r.evidence).unwrap_or_default()).font(k.ty.small).wrap_anywhere())
                        .child(Button::new("Confirm permanent plan stop").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_plan_stop(&nonce)).build(k).key(format!("plan-stop-confirm-{id}")))
                        .child(Button::new("Discard stop review").on_press(State::clear_plan_stop).build(k));
                }
                if plan.status == "cancelled" {
                    let snap = plan.clone();
                    card = card.child(
                        Button::new("Inspect permanent stop receipt")
                            .on_press(move |s: &mut State| s.inspect_plan_stop(&snap))
                            .build(k)
                            .key(format!("plan-stop-history-{id}")),
                    );
                    if let Some((b, c, i, r)) = &state.plan_stop_history {
                        if *b == plan.bot && *c == plan.chat && *i == id {
                            if let Some(r) = r {
                                card = card
                                    .child(p(
                                        &format!(
                                            "Stopped UTC {} · SHA-256 {}",
                                            r.stopped_at, r.snapshot_digest
                                        ),
                                        k,
                                    ))
                                    .child(
                                        text(
                                            serde_json::to_string_pretty(&r.evidence)
                                                .unwrap_or_default(),
                                        )
                                        .font(k.ty.small)
                                        .wrap_anywhere(),
                                    );
                            } else {
                                card=card.child(p("No reviewed stop receipt; historical cancellation evidence unknown.",k));
                            }
                        }
                    }
                }
            }
            body = body.child(card);
        }
    }
    // Maintain the original local task workflow separately from goal suggestions.
    body = body.child(
        Button::new("Open local tasks")
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.open_section(Section::Tasks))
            .build(k)
            .key("open-local-tasks")
            .h(crate::theme::TOUCH_TARGET)
            .justify_start()
            .pt(12.0),
    );
    page_frame("workspace-goals", body, k)
}
fn document_preview(_k: &Kit, blue: bool) -> El {
    let ink = rune::color::hex("#dde4ea").unwrap();
    let accent = rune::color::hex(if blue { "#488aa7" } else { "#51936b" }).unwrap();
    let mut c = col()
        .w_full()
        .h(154.0)
        .padding(12.0)
        .gap(8.0)
        .radius(12.0)
        .fill(rune::Color::WHITE);
    c = c
        .child(el().w(92.0).h(8.0).radius(3.0).fill(accent))
        .child(el().w_full().h(6.0).radius(3.0).fill(ink));
    c = c.child(row().w_full().gap(5.0).children((0..3).map(|_| {
        col()
            .grow(1.0)
            .h(42.0)
            .padding(5.0)
            .gap(4.0)
            .radius(3.0)
            .fill(rune::color::hex("#f1f4f6").unwrap())
            .child(el().w(34.0).h(5.0).fill(accent))
            .child(el().w_full().h(4.0).fill(ink))
    })));
    for w in [0.95, 0.75, 0.86] {
        c = c.child(el().w_frac(w).h(4.0).radius(2.0).fill(ink));
    }
    c
}
/// Honest empty state for Spaces media categories (Images/Videos/Podcasts/
/// System files): status card with the real next step, never a bare line.
/// Audio/video import+playback and system-file browsing have no backend yet.
pub(crate) fn spaces_media_empty_copy(filter: usize) -> (&'static str, &'static str) {
    match filter {
        2 => (
            "No images here yet",
            "Images you import in Library Media appear there. Open Library to import a PNG, JPEG or WebP preview.",
        ),
        3 => (
            "No videos yet",
            "Video import and playback are not available yet. Nothing is stored or streamed for this category today.",
        ),
        4 => (
            "No podcasts yet",
            "Podcast import and playback are not available yet. Nothing is stored or streamed for this category today.",
        ),
        _ => (
            "System files are not browsable here",
            "This app only shows files you import into Library or save in Spaces. It does not browse your system folders.",
        ),
    }
}
fn spaces_media_empty(filter: usize, k: &Kit) -> El {
    let (title, copy) = spaces_media_empty_copy(filter);
    col()
        .key(format!("spaces-media-empty-{filter}"))
        .w_full()
        .padding(18.0)
        .gap(8.0)
        .radius(16.0)
        .fill(k.c.layer_01)
        .child(sub(title, k))
        .child(
            text(copy)
                .role("status")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            Button::new("Open Library")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    s.library_media = true;
                    s.open_section(Section::Library);
                })
                .build(k)
                .key("spaces-open-library")
                .h(crate::theme::TOUCH_TARGET),
        )
}
pub fn spaces(state: &State, k: &Kit, handheld: bool) -> El {
    let nav = |label: &'static str, i: usize| {
        Button::new(label)
            .variant(ButtonVariant::Ghost)
            .pressed(state.space_filter == i)
            .on_press(move |s: &mut State| {
                s.file_export = Default::default();
                s.grocery.clear();
                s.recipe_plan.clear();
                s.interactive_report.clear();
                s.itinerary.clear();
                s.learning_plan.clear();
                s.living_report.clear();
                s.arrangement.clear();
                s.inventory_dashboard.clear();
                s.travel_research.clear();
                s.space_filter = i;
            })
            .build(k)
            .key(format!("space-filter-{i}"))
            .h(crate::theme::TOUCH_TARGET)
            .w_full()
            .h(crate::theme::TOUCH_TARGET)
            .justify_start()
    };
    let sidebar = col()
        .w(if handheld { 118.0 } else { 210.0 })
        .h_full()
        .padding(14.0)
        .gap(8.0)
        .child(
            TextInput::new(&state.search)
                .placeholder("Search")
                .label("Search library")
                .width(None)
                .on_edit(|s: &mut State| &mut s.search)
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key("spaces-search")
                .h(crate::theme::TOUCH_TARGET),
        )
        .child(p("Files", k).pt(10.0))
        .child(nav("Spaces", 0))
        .child(nav("Documents", 1))
        .child(p("Media", k).pt(20.0))
        .child(nav("Images", 2))
        .child(nav("Videos", 3))
        .child(nav("Podcasts", 4))
        .child(col().grow(1.0))
        .child(nav("System files", 5));
    let name = [
        "Spaces",
        "Documents",
        "Images",
        "Videos",
        "Podcasts",
        "System files",
    ][state.space_filter.min(5)];
    let mut body = col()
        .w_full()
        .gap(20.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(h(name, k).grow(1.0))
                .child(
                    Button::new(if handheld { "+" } else { "+ Create a space" })
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut State| s.begin_space())
                        .build(k)
                        .key("create-space")
                        .radius(20.0)
                        .min_w(crate::theme::TOUCH_TARGET)
                        .h(crate::theme::TOUCH_TARGET),
                ),
        )
        .child(sub("Recent", k));
    body = body.child(
        row()
            .w_full()
            .justify_end()
            .gap(8.0)
            .child(
                Button::new(if state.space_select { "Done" } else { "Select" })
                    .variant(ButtonVariant::Ghost)
                    .on_press(State::toggle_space_select)
                    .build(k)
                    .key("space-select")
                    .radius(20.0)
                    .min_w(crate::theme::TOUCH_TARGET)
                    .h(crate::theme::TOUCH_TARGET),
            )
            .child(
                text(if state.space_select {
                    format!("{} selected", state.selected_spaces.len())
                } else {
                    String::new()
                })
                .font(k.ty.small)
                .color(k.c.text_muted),
            ),
    );
    if let Some(review) = crate::reviewed_file_export::generated_review(state, k) {
        body = body.child(review);
    }
    if state.space_filter < 2 && state.live_allowed() {
        body = body.child(
            Button::new("Create local table")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| s.begin_table(None))
                .build(k)
                .key("table-create"),
        );
        if let Some(notice) = &state.table_notice {
            body = body.child(p(notice, k));
        }
        if state.space_filter == 1 {
            use crate::structured_store::Content;
            body=body.child(sub("Structured documents and presentations",k)).child(p("Typed blocks and slides, saved revisions, DOCX, Unicode PDF using installed fonts, editable ODP and slides-only PPTX. Speaker notes are included in ODP, not PDF/PPTX.",k));
            use crate::grounded_report::{self, Mode};
            body=body.child(sub("Create a reviewed evidence brief",k)).child(p("Select one to four distinct completed approved public-text retrievals from this chat. Only exact selected excerpts are copied. User notes are unverified; no new retrieval or inference.",k));
            for run in state
                .runs
                .iter()
                .filter(|r| {
                    r.bot == state.active_bot_id()
                        && r.chat == state.current().id
                        && grounded_report::body(r).is_some()
                })
                .take(12)
            {
                let snap = run.clone();
                body = body.child(
                    Button::new(format!("Select source run #{}", run.id))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.select_report_source(&snap))
                        .build(k)
                        .key(format!("grounded-report-source-{}", run.id)),
                );
                if state
                    .grounded_report
                    .source
                    .as_ref()
                    .is_some_and(|v| v.id != run.id && v.payload != run.payload)
                    && state.grounded_report.additional.len() < 3
                    && !state
                        .grounded_report
                        .additional
                        .iter()
                        .any(|v| v.source.id == run.id || v.source.payload == run.payload)
                {
                    let snap = run.clone();
                    body = body.child(
                        Button::new(format!("Add comparison source #{}", run.id))
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.add_report_source(&snap))
                            .build(k)
                            .key(format!("grounded-report-add-{}", run.id)),
                    );
                }
            }
            if let Some(source) = state
                .grounded_report
                .source
                .as_ref()
                .filter(|r| r.bot == state.active_bot_id() && r.chat == state.current().id)
            {
                body = body
                    .child(p(&format!("Source #{} · {}", source.id, source.payload), k))
                    .child(p(
                        &format!(
                            "Source preview (first 4000 characters): {}",
                            grounded_report::body(source)
                                .unwrap_or("")
                                .chars()
                                .take(4000)
                                .collect::<String>()
                        ),
                        k,
                    ));
                for v in &state.grounded_report.additional {
                    let id = v.source.id;
                    body = body
                        .child(p(
                            &format!(
                                "Comparison source #{} · {} · preview: {}",
                                id,
                                v.source.payload,
                                grounded_report::body(&v.source)
                                    .unwrap_or("")
                                    .chars()
                                    .take(4000)
                                    .collect::<String>()
                            ),
                            k,
                        ))
                        .child(
                            TextInput::new(&v.excerpt)
                                .label("Exact comparison excerpt (up to 2000 bytes)")
                                .width(None)
                                .height(100.)
                                .on_edit(move |s: &mut State| s.grounded_report.comparison_edit(id))
                                .build(k)
                                .key(format!("grounded-report-extra-{id}")),
                        )
                        .child(
                            Button::new("Remove comparison source")
                                .on_press(move |s: &mut State| {
                                    s.grounded_report.additional.retain(|v| v.source.id != id);
                                    s.grounded_report.clear_review();
                                })
                                .build(k)
                                .key(format!("grounded-report-remove-{id}")),
                        );
                }
                for mode in [Mode::Research, Mode::Market, Mode::Competitor] {
                    body = body.child(
                        Button::new(mode.label())
                            .variant(ButtonVariant::Outline)
                            .pressed(state.grounded_report.mode == mode)
                            .on_press(move |s: &mut State| {
                                s.grounded_report.mode = mode;
                                s.grounded_report.clear_review();
                            })
                            .build(k),
                    );
                }
                body = body
                    .child(
                        TextInput::new(&state.grounded_report.excerpt)
                            .label("Exact excerpt (up to 2000 bytes)")
                            .width(None)
                            .height(100.)
                            .on_edit(|s: &mut State| &mut s.grounded_report.excerpt)
                            .build(k)
                            .key("grounded-report-excerpt"),
                    )
                    .child(
                        TextInput::new(&state.grounded_report.note)
                            .label("Optional user interpretation — unverified")
                            .width(None)
                            .height(90.)
                            .on_edit(|s: &mut State| &mut s.grounded_report.note)
                            .build(k)
                            .key("grounded-report-note"),
                    )
                    .child(
                        Button::new("Review evidence brief")
                            .on_press(State::review_grounded_report)
                            .build(k)
                            .key("grounded-report-review"),
                    );
                if let (Some((r, _)), Some(nonce)) =
                    (&state.grounded_report.review, &state.grounded_report.nonce)
                {
                    let nonce = nonce.clone();
                    body=body.child(p(&format!("Reviewed {} · source #{} · completed {} UTC. Exact excerpt: {}. User-authored interpretation (unverified): {}",r.mode.label(),r.source.id,r.completed,r.excerpt,r.note),k));
                    for v in &r.additional {
                        body=body.child(p(&format!("Reviewed comparison source #{} · {} · completed {} UTC. Exact excerpt: {}",v.source.id,v.source.payload,v.completed,v.excerpt),k));
                    }
                    body = body
                        .child(
                            Button::new("Save exact reviewed document")
                                .variant(ButtonVariant::Submit)
                                .on_press(move |s: &mut State| s.confirm_grounded_report(&nonce))
                                .build(k)
                                .key("grounded-report-save"),
                        )
                        .child(
                            Button::new("Discard report review")
                                .on_press(|s: &mut State| s.grounded_report.clear_review())
                                .build(k),
                        );
                }
            }
            body = body.child(
                Button::new("New pitch deck from supplied brief")
                    .variant(ButtonVariant::Outline)
                    .disabled(state.structured_edit.is_some() || state.document_edit.is_some())
                    .on_press(State::begin_pitch_brief)
                    .build(k)
                    .key("pitch-brief-new"),
            );
            if state.pitch_scope == Some((state.active_bot_id(), state.current().id)) {
                body=body.child(p("Supply title and eight text sections. No claims are generated automatically.",k))
                .child(TextInput::new(&state.pitch_input).label("Pitch brief JSON").width(None).height(160.).on_edit(|s:&mut State|&mut s.pitch_input).build(k).key("pitch-brief-input"))
                .child(Button::new("Create editable pitch draft").on_press(State::create_pitch_draft).build(k).key("pitch-brief-create"))
                .child(Button::new("Discard brief").on_press(State::clear_pitch_brief).build(k));
            }
            for deck in [false, true] {
                body = body.child(
                    Button::new(if deck {
                        "New structured presentation"
                    } else {
                        "New structured document"
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.begin_structured(deck, None))
                    .build(k)
                    .key(format!("structured-new-{deck}")),
                );
            }
            if let Some((bot, _)) = &state.structured_edit
                && *bot == state.active_bot_id()
            {
                body = body.child(
                    TextInput::new(&state.structured_input)
                        .label(
                            "Structured artifact JSON · edit title, blocks/slides, notes and IDs",
                        )
                        .width(None)
                        .height(280.)
                        .on_edit(|s: &mut State| &mut s.structured_input)
                        .build(k)
                        .key("structured-input"),
                );
                let content = Content::parse(&state.structured_input.text);
                match &content {
                    Ok(Content::Document(d)) => {
                        use crate::document_block_model::BlockKind as K;
                        use crate::structured_store::StructureEdit as E;
                        let snapshot = std::sync::Arc::new(Content::Document(d.clone()));
                        for kind in [K::Heading, K::Paragraph, K::Bullet] {
                            let snap = snapshot.clone();
                            body = body.child(
                                Button::new(format!("Add {kind:?}"))
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.edit_structured_sequence(&snap, E::AddBlock(kind))
                                    })
                                    .build(k)
                                    .key(format!("block-add-{kind:?}")),
                            );
                        }
                        for (index, b) in d.blocks.iter().enumerate() {
                            let snap = b.clone();
                            body = body
                                .child(p(&format!("{:?} #{} · {}", b.kind, b.id, b.text), k))
                                .child(
                                    Button::new("Edit block text")
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| s.begin_block_edit(&snap))
                                        .build(k)
                                        .key(format!("structured-block-{}", b.id)),
                                );
                            let id = b.id;
                            for (earlier, label) in
                                [(true, "Move block earlier"), (false, "Move block later")]
                            {
                                let snap = snapshot.clone();
                                body = body.child(
                                    Button::new(label)
                                        .variant(ButtonVariant::Outline)
                                        .disabled(if earlier {
                                            index == 0
                                        } else {
                                            index + 1 == d.blocks.len()
                                        })
                                        .on_press(move |s: &mut State| {
                                            s.edit_structured_sequence(
                                                &snap,
                                                E::MoveBlock(id, earlier),
                                            )
                                        })
                                        .build(k)
                                        .key(format!("block-move-{id}-{earlier}")),
                                );
                            }
                            for kind in [K::Heading, K::Paragraph, K::Bullet] {
                                if kind != b.kind {
                                    let snap = snapshot.clone();
                                    body = body.child(
                                        Button::new(format!("Change to {kind:?}"))
                                            .variant(ButtonVariant::Ghost)
                                            .on_press(move |s: &mut State| {
                                                s.edit_structured_sequence(
                                                    &snap,
                                                    E::ChangeBlockKind(id, kind),
                                                )
                                            })
                                            .build(k)
                                            .key(format!("block-kind-{id}-{kind:?}")),
                                    );
                                }
                            }
                            let snap = snapshot.clone();
                            body = body.child(
                                Button::new("Remove block from draft")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| {
                                        s.edit_structured_sequence(&snap, E::RemoveBlock(id))
                                    })
                                    .build(k)
                                    .key(format!("block-delete-{id}")),
                            );
                        }
                    }
                    Ok(Content::Presentation(d)) => {
                        use crate::structured_store::StructureEdit as E;
                        let snapshot = std::sync::Arc::new(Content::Presentation(d.clone()));
                        let snap = snapshot.clone();
                        body = body.child(
                            Button::new("Add slide")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.edit_structured_sequence(&snap, E::AddSlide)
                                })
                                .build(k)
                                .key("slide-add"),
                        );
                        for (i, slide) in d.slides.iter().enumerate() {
                            body =
                                body.child(sub(&format!("Slide {} · {}", i + 1, slide.title), k));
                            let edit = d.clone();
                            body = body.child(
                                Button::new("Edit slide content")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| s.begin_slide_edit(i, &edit))
                                    .build(k)
                                    .key(format!("slide-edit-{}", slide.id)),
                            );
                            let snap = snapshot.clone();
                            let id = slide.id;
                            body = body.child(
                                Button::new("Remove slide from draft")
                                    .variant(ButtonVariant::Ghost)
                                    .disabled(d.slides.len() == 1)
                                    .on_press(move |s: &mut State| {
                                        s.edit_structured_sequence(&snap, E::RemoveSlide(id))
                                    })
                                    .build(k)
                                    .key(format!("slide-delete-{id}")),
                            );
                            for b in &slide.bullets {
                                body = body.child(p(b, k));
                            }
                            if i > 0 {
                                let snap = d.clone();
                                body = body.child(
                                    Button::new("Move slide earlier")
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| {
                                            s.move_structured_slide(i, &snap, i - 1)
                                        })
                                        .build(k)
                                        .key(format!("slide-up-{}", slide.id)),
                                );
                            }
                            if i + 1 < d.slides.len() {
                                let snap = d.clone();
                                body = body.child(
                                    Button::new("Move slide later")
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| {
                                            s.move_structured_slide(i, &snap, i + 1)
                                        })
                                        .build(k)
                                        .key(format!("slide-down-{}", slide.id)),
                                );
                            }
                        }
                    }
                    Err(e) => body = body.child(p(e, k)),
                }
                if state.slide_edit.is_some() {
                    body = body
                        .child(
                            TextInput::new(&state.slide_title)
                                .label("Slide title")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.slide_title)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("slide-title"),
                        )
                        .child(
                            TextInput::new(&state.slide_bullets)
                                .label("One bullet per line")
                                .width(None)
                                .height(120.)
                                .on_edit(|s: &mut State| &mut s.slide_bullets)
                                .build(k)
                                .key("slide-bullets"),
                        )
                        .child(
                            TextInput::new(&state.slide_notes)
                                .label("Speaker notes")
                                .width(None)
                                .height(100.)
                                .on_edit(|s: &mut State| &mut s.slide_notes)
                                .build(k)
                                .key("slide-notes"),
                        )
                        .child(
                            Button::new("Apply slide edit")
                                .variant(ButtonVariant::Outline)
                                .on_press(State::apply_slide_edit)
                                .build(k)
                                .key("slide-apply"),
                        )
                        .child(
                            Button::new("Discard slide edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.slide_edit = None)
                                .build(k),
                        );
                }
                if state.block_edit.is_some() {
                    body = body
                        .child(
                            TextInput::new(&state.block_text)
                                .label("Block text")
                                .width(None)
                                .height(100.)
                                .on_edit(|s: &mut State| &mut s.block_text)
                                .build(k)
                                .key("block-edit-text"),
                        )
                        .child(
                            Button::new("Apply block edit")
                                .variant(ButtonVariant::Outline)
                                .on_press(State::apply_block_edit)
                                .build(k),
                        )
                        .child(
                            Button::new("Discard block edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.block_edit = None)
                                .build(k),
                        );
                }
                body = body
                    .child(
                        Button::new("Save structured artifact")
                            .variant(ButtonVariant::Submit)
                            .disabled(
                                content.is_err()
                                    || state.block_edit.is_some()
                                    || state.slide_edit.is_some(),
                            )
                            .on_press(State::save_structured)
                            .build(k)
                            .key("structured-save"),
                    )
                    .child(
                        Button::new("Discard structured draft")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| {
                                s.structured_edit = None;
                                s.block_edit = None;
                                s.slide_edit = None;
                            })
                            .build(k),
                    );
            }
            for r in state
                .structured_artifacts
                .iter()
                .filter(|r| r.bot == state.active_bot_id())
            {
                let snap = r.clone();
                let deck = matches!(&r.content, Content::Presentation(_));
                body = body
                    .child(sub(r.content.title(), k))
                    .child(p(
                        &format!("Structured artifact #{} · revision {}", r.id, r.revision),
                        k,
                    ))
                    .child(
                        Button::new("Edit structured artifact")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_structured(deck, Some(&snap)))
                            .build(k)
                            .key(format!("structured-open-{}", r.id)),
                    );
                body = body.child(crate::structured_store::history_card(state, r, k));
                let source = r.clone();
                body = body.child(
                    Button::new("Select for reviewed local copy")
                        .disabled(state.structured_edit.is_some() || state.current().archived)
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.select_structured_copy(&source))
                        .build(k)
                        .key(format!("structured-copy-{}", r.id)),
                );
                if state.structured_copy.source.as_ref() == Some(&(state.current().id, r.clone())) {
                    body = body
                        .child(
                            TextInput::new(&state.structured_copy.title)
                                .label("New copy title")
                                .width(None)
                                .on_edit(|s: &mut State| {
                                    s.structured_copy.review = None;
                                    &mut s.structured_copy.title
                                })
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("structured-copy-title"),
                        )
                        .child(
                            Button::new("Review exact local copy")
                                .on_press(State::review_structured_copy)
                                .build(k)
                                .key("structured-copy-review"),
                        )
                        .child(
                            Button::new("Discard copy")
                                .on_press(|s: &mut State| s.structured_copy.clear())
                                .build(k),
                        );
                    if let Some((v, _)) = state
                        .structured_copy
                        .review
                        .as_ref()
                        .filter(|(v, _)| v.source == *r && v.chat == state.current().id)
                    {
                        let nonce = v.nonce.clone();
                        body=body.child(p(&format!("Copy #{} r{} · SHA-256 {} → {} · new revision 1, original unchanged. Source review receipts and external claims are not inherited.",r.id,r.revision,crate::library::digest(r.content.encode().as_bytes()),v.content.title()),k))
                            .child(Button::new("Save reviewed separate copy").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_structured_copy(&nonce)).build(k).key("structured-copy-confirm"));
                    }
                }
                if let Some(v) = state
                    .structured_copy
                    .receipts
                    .iter()
                    .find(|v| v.artifact == r.id)
                {
                    body = body.child(p(
                        &format!(
                            "Local copy of #{} r{} · {} · {}",
                            v.source,
                            v.revision,
                            if v.original {
                                "Original reviewed copy"
                            } else {
                                "Edited since copy"
                            },
                            if v.source_current {
                                "Source unchanged"
                            } else {
                                "Historical source revision"
                            }
                        ),
                        k,
                    ));
                }
                if let Some(v) = state
                    .job_shortlist
                    .receipts
                    .iter()
                    .find(|v| v.artifact == r.id && v.bot == r.bot)
                {
                    let snap = r.clone();
                    let original = r.revision == 1
                        && crate::library::digest(r.content.encode().as_bytes()) == v.digest;
                    body = body
                        .child(p(
                            &format!(
                                "Local shortlist · candidate #{} · {}",
                                v.candidate,
                                if original {
                                    "Original reviewed comparison"
                                } else {
                                    "Edited since review"
                                }
                            ),
                            k,
                        ))
                        .child(
                            Button::new("Review local shortlist removal")
                                .disabled(state.structured_edit.is_some())
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.review_shortlist_removal(&snap))
                                .build(k)
                                .key(format!("shortlist-removal-{}", r.id)),
                        );
                    if let Some((v, _)) = state
                        .job_shortlist
                        .removal_review
                        .as_ref()
                        .filter(|(v, _)| v.artifact == *r)
                    {
                        body=body.child(p(&format!("Remove exact local shortlist #{} r{} · SHA-256 {} and creation receipt. Saved jobs, candidate profile, runs, exports and backups unchanged. No physical erasure.",r.id,r.revision,v.current_digest),k))
                            .child(Button::new("Confirm reviewed shortlist removal").variant(ButtonVariant::Submit).on_press(State::confirm_shortlist_removal).build(k).key("shortlist-removal-confirm"))
                            .child(Button::new("Keep shortlist").on_press(|s:&mut State|s.job_shortlist.removal_review=None).build(k));
                    }
                }
                if let Some(v) = state
                    .drive_sheet_fixture
                    .receipts
                    .iter()
                    .find(|v| v.kind == "drive_document" && v.id == r.id)
                {
                    body = body.child(p(
                        &format!(
                            "Synthetic fixture {} r{} · {} · source digest {}",
                            v.fixture,
                            v.revision,
                            if v.original {
                                "original projection"
                            } else {
                                "edited or unavailable"
                            },
                            v.digest
                        ),
                        k,
                    ));
                }
                if let Some(v) = state
                    .local_report
                    .receipts
                    .iter()
                    .find(|v| v.artifact == r.id)
                {
                    body=body.child(p(&format!("Local {} report · {} · original snapshot {} · {} / {} source revisions current · {} / {} exact historical source snapshots retained. No external verification.",v.kind,if v.original{"Original reviewed report"}else{"Edited since review"},if v.retained_original{"matches receipt"}else{"unavailable (not verified)"},v.current,v.links,v.retained_links,v.links),k));
                }
                if let Some(v) = state
                    .budget_report_receipts
                    .iter()
                    .find(|v| v.artifact == r.id)
                {
                    body = body.child(p(
                        &format!(
                            "Local budget report · source table #{} r{} · {} · original snapshot {} · {}",
                            v.source,
                            v.revision,
                            if v.original {
                                "Original reviewed report"
                            } else {
                                "Edited report"
                            },
                            if v.retained_original {"matches receipt"} else {"unavailable (not verified)"},
                            if v.current {"Source revision current"} else if v.retained_source {"Exact historical source retained"} else {"Source history unavailable (not verified)"}
                        ),
                        k,
                    ));
                }
                if let Some(receipt) = state
                    .grounded_report
                    .receipts
                    .iter()
                    .find(|v| v.artifact == r.id)
                {
                    body = body.child(p(
                        &format!(
                            "Created from reviewed source run(s) {} · {} · original snapshot {} · source approvals/results {}. No external claim verification.",
                            receipt
                                .sources
                                .iter()
                                .map(|id| format!("#{id}"))
                                .collect::<Vec<_>>()
                                .join(", "),
                            if receipt.original {"original reviewed document"} else {"edited since review; current content not source-verified"},
                            if receipt.retained_original {"matches receipt"} else {"unavailable (not verified)"},
                            if receipt.sources_intact {"match recorded evidence"} else {"unavailable or changed"}
                        ),
                        k,
                    ));
                }
                for &format in if deck {
                    &["pdf", "basic-pdf", "odp", "pptx"][..]
                } else {
                    &["pdf", "basic-pdf", "txt", "docx"][..]
                } {
                    let snap = r.clone();
                    body = body.child(
                        Button::new(if format == "basic-pdf" {
                            "Export basic Latin-1 PDF".to_owned()
                        } else if format == "pptx" {
                            "Export PPTX (slides only)".to_owned()
                        } else {
                            format!("Export {}", format.to_uppercase())
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.pick_generated_export(
                                crate::reviewed_file_export::GeneratedSource::Structured(
                                    snap.clone(),
                                ),
                                format,
                                tx,
                            );
                        })
                        .build(k)
                        .key(format!("structured-export-{}-{format}", r.id)),
                    );
                }
            }
            body=body.child(sub("Local text artifacts",k)).child(p("Editable documents, report drafts and presentation outlines. Export plain UTF-8 text; no PDF, DOCX or PPTX rendering yet.",k));
            for kind in crate::document_store::Kind::ALL {
                body = body.child(
                    Button::new(format!("New {}", kind.label()))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_document(kind, None))
                        .build(k)
                        .key(format!("document-new-{kind:?}")),
                );
            }
            if let Some((bot, _, kind)) = &state.document_edit
                && *bot == state.active_bot_id()
            {
                body = body
                    .child(sub(kind.label(), k))
                    .child(
                        TextInput::new(&state.document_title)
                            .label("Title")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.document_title)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("document-title"),
                    )
                    .child(
                        TextInput::new(&state.document_body)
                            .label("Editable plain text")
                            .width(None)
                            .height(300.)
                            .on_edit(|s: &mut State| &mut s.document_body)
                            .build(k)
                            .key("document-body"),
                    )
                    .child(p(&format!("{} bytes", state.document_body.text.len()), k))
                    .child(
                        Button::new("Save document")
                            .variant(ButtonVariant::Submit)
                            .disabled(
                                crate::document_store::validate(
                                    state.document_title.text.trim(),
                                    &state.document_body.text,
                                )
                                .is_err(),
                            )
                            .on_press(State::save_document)
                            .build(k)
                            .key("document-save"),
                    )
                    .child(
                        Button::new("Discard document draft")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.document_edit = None)
                            .build(k),
                    );
            }
            for d in state.documents.iter().filter(|d| {
                d.bot == state.active_bot_id()
                    && d.title
                        .to_lowercase()
                        .contains(&state.search.text.trim().to_lowercase())
            }) {
                let edit = d.clone();
                let export = d.clone();
                let remove = d.clone();
                let mut card = col()
                    .w_full()
                    .gap(7.)
                    .padding(12.)
                    .radius(10.)
                    .fill(k.c.layer_01)
                    .child(sub(&d.title, k))
                    .child(p(
                        &format!(
                            "{} · revision {} · {} bytes",
                            d.kind.label(),
                            d.revision,
                            d.body.len()
                        ),
                        k,
                    ))
                    .child(
                        Button::new("Edit document")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_document(edit.kind, Some(&edit)))
                            .build(k)
                            .key(format!("document-edit-{}", d.id)),
                    )
                    .child(
                        Button::new("Export text")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                                let snap = export.clone();
                                tx.save_file(
                                    rune::file_dialog::FileDialogOptions {
                                        title: "Export a new text file".into(),
                                        file_name: Some(
                                            crate::artifact_export_name::suggest_export_name(
                                                &snap.title,
                                                "txt",
                                            )
                                            .unwrap_or_else(|_| "document.txt".into()),
                                        ),
                                        ..Default::default()
                                    },
                                    move |s: &mut State, result, _| match result {
                                        Ok(Some(path)) => s.export_document(&snap, &path),
                                        Ok(None) => {}
                                        Err(_) => {
                                            s.table_notice = Some("Save dialog unavailable.".into())
                                        }
                                    },
                                );
                            })
                            .build(k)
                            .key(format!("document-export-{}", d.id)),
                    )
                    .child(
                        Button::new("Review removal")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| s.document_remove = Some(remove.clone()))
                            .build(k)
                            .key(format!("document-remove-{}", d.id)),
                    );
                let chat = state.current().id;
                let id = d.id;
                let snap = d.clone();
                card = card.child(
                    Button::new("Inspect plain-document history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.inspect_document_history(chat, &snap))
                        .build(k)
                        .key(format!("document-history-{id}")),
                );
                if let Some((c, current, rows)) = &state.document_history {
                    if *c == chat && current == d && !state.current().archived {
                        card=card.child(p("Only retained exact revisions are shown; earlier legacy history is unknown.",k));
                        for v in rows {
                            card = card.child(p(
                                &format!(
                                    "r{} · {} · {} · SHA-256 {}",
                                    v.document.revision,
                                    v.document.kind.label(),
                                    v.document.title,
                                    v.digest
                                ),
                                k,
                            ));
                            if v.document.revision < d.revision {
                                let snap = d.clone();
                                let rev = v.document.revision;
                                let digest = v.digest.clone();
                                card = card.child(
                                    Button::new(format!("Review restore r{rev}"))
                                        .on_press(move |s: &mut State| {
                                            s.review_document_restore(chat, &snap, rev, &digest)
                                        })
                                        .build(k)
                                        .key(format!("document-restore-review-{id}-{rev}")),
                                );
                            }
                        }
                        if let Some(r) = state
                            .document_restore_review
                            .as_ref()
                            .filter(|r| r.chat() == chat && r.current() == d)
                        {
                            let nonce = r.nonce().to_owned();
                            let v = r.version();
                            card=card.child(p(&format!("Restore r{} as new r{}; five-minute review, local text only. No export or permission change. Current {} SHA-256 {} → selected {} SHA-256 {}",v.document.revision,d.revision+1,d.title,rows.iter().find(|v|v.document==*d).map(|v|v.digest.as_str()).unwrap_or("unavailable"),v.document.title,v.digest),k)).child(text(&d.body).font(k.ty.small).wrap_anywhere()).child(text(&v.document.body).font(k.ty.small).wrap_anywhere()).child(Button::new("Confirm new document revision").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_document_restore(&nonce)).build(k).key(format!("document-restore-confirm-{id}")));
                        }
                        card = card.child(
                            Button::new("Close document history")
                                .on_press(State::clear_document_history)
                                .build(k),
                        );
                    }
                }
                if state.document_remove.as_ref() == Some(d) {
                    card = card
                        .child(p(
                            "Remove this exact saved document? Exported copies are unaffected.",
                            k,
                        ))
                        .child(
                            Button::new("Confirm removal")
                                .variant(ButtonVariant::Outline)
                                .on_press(State::remove_document)
                                .build(k),
                        )
                        .child(
                            Button::new("Cancel removal")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.document_remove = None)
                                .build(k),
                        );
                }
                body = body.child(card.key(format!("document-card-{}", d.id)));
            }
        }
        if state.space_filter == 0 {
            body = body.child(crate::native_grocery_cart::card(state, k));
            body = body.child(crate::native_recipe_plan::card(state, k));
            body = body.child(crate::native_itinerary::card(state, k));
            body = body.child(crate::native_learning_plan::card(state, k));
            body = body.child(crate::native_inventory_dashboard::card(state, k));
            body = body.child(crate::native_travel_research::card(state, k));
            body = body.child(crate::native_living_report::card(state, k));
            body=body.child(sub("Domain tracker templates",k)).child(p("Create an editable local draft from your supplied data. Empty templates contain headers only; no actual activity or money is invented.",k));
            for kind in crate::domain_tables::Template::ALL {
                body = body.child(
                    Button::new(kind.title())
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_domain_template(kind))
                        .build(k)
                        .key(format!("domain-template-{kind:?}")),
                );
            }
            if let Some(kind) = state.domain_template {
                body = body
                    .child(sub(kind.title(), k))
                    .child(p(kind.hint(), k))
                    .child(
                        TextInput::new(&state.domain_input)
                            .label("Explicit template inputs (JSON)")
                            .width(None)
                            .height(120.)
                            .on_edit(|s: &mut State| &mut s.domain_input)
                            .build(k)
                            .key("domain-input"),
                    );
                let parsed = crate::domain_tables::build(kind, &state.domain_input.text);
                match &parsed {
                    Ok(t) => {
                        body = body.child(p(
                            &format!("Preview: {} rows · {}", t.rows.len(), t.columns.join(" / ")),
                            k,
                        ))
                    }
                    Err(e) => body = body.child(p(e, k)),
                }
                body = body
                    .child(
                        Button::new("Create editable table draft")
                            .variant(ButtonVariant::Submit)
                            .disabled(parsed.is_err())
                            .on_press(State::create_domain_draft)
                            .build(k)
                            .key("domain-create"),
                    )
                    .child(
                        Button::new("Discard template")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.domain_template = None)
                            .build(k),
                    );
            }
            body = body.child(sub("Reviewed local reports", k));
            for &kind in crate::reviewed_local_report::Kind::ALL {
                body = body.child(
                    Button::new(kind.label())
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_local_report(kind))
                        .build(k)
                        .key(format!("local-report-{}", kind.key())),
                );
            }
            if let Some(kind) = state.local_report.kind {
                body = body
                    .child(p(kind.guidance(), k))
                    .child(
                        TextInput::new(&state.local_report.title)
                            .label("Report title")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.local_report.title)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("local-report-title"),
                    )
                    .child(
                        TextInput::new(&state.local_report.input)
                            .label("Explicit local report input (JSON)")
                            .width(None)
                            .height(140.)
                            .on_edit(|s: &mut State| &mut s.local_report.input)
                            .build(k)
                            .key("local-report-input"),
                    );
                for r in state
                    .structured_artifacts
                    .iter()
                    .filter(|r| matches!(r.content, crate::structured_store::Content::Document(_)))
                {
                    body = body.child(p(
                        &format!(
                            "Owned document #{} r{} · {}",
                            r.id,
                            r.revision,
                            r.content.title()
                        ),
                        k,
                    ));
                }
                body = body.child(
                    Button::new("Review exact report")
                        .on_press(State::review_local_report)
                        .build(k)
                        .key("local-report-review"),
                );
                if let (Some((r, until)), Some(nonce)) =
                    (&state.local_report.review, &state.local_report.nonce)
                {
                    let nonce = nonce.clone();
                    body = body.child(p(&r.content.encode(), k)).child(
                        Button::new("Save reviewed local report")
                            .variant(ButtonVariant::Submit)
                            .disabled(std::time::Instant::now() >= *until)
                            .on_press(move |s: &mut State| s.confirm_local_report(&nonce))
                            .build(k)
                            .key("local-report-save"),
                    );
                }
                body = body.child(
                    Button::new("Discard report")
                        .on_press(|s: &mut State| s.local_report.clear_draft())
                        .build(k),
                );
            }
            body = body.child(crate::reviewed_local_report::gift_occasion_reminder::card(
                state, k,
            ));
            body=body.child(sub("Local prospect and outreach preparation",k))
                .child(p("Use supplied organization-level research and exact excerpts from saved documents. No contact discovery, external CRM, sending or scheduling.",k))
                .child(Button::new("Create reviewed prospect plan").variant(ButtonVariant::Outline).on_press(State::begin_prospect_plan).build(k).key("prospect-plan-begin"));
            if state.prospect_plan.open {
                body=body.child(p("Rows (1–20): organization, status (research, qualified, draft_reviewed, follow_up_planned), source_id, source_excerpt, optional draft_id and exact outreach_excerpt together, next_step, optional follow_up (YYYY-MM-DD). Draft-reviewed needs a separate draft; follow-up planned requires a date. All statuses local only.",k))
                    .child(TextInput::new(&state.prospect_plan.title).label("Plan title").width(None).on_edit(|s:&mut State|&mut s.prospect_plan.title).height(crate::theme::TOUCH_TARGET).build(k).key("prospect-plan-title"))
                    .child(TextInput::new(&state.prospect_plan.input).label("Explicit prospect rows (JSON)").width(None).height(140.).on_edit(|s:&mut State|&mut s.prospect_plan.input).build(k).key("prospect-plan-input"));
                for r in state
                    .structured_artifacts
                    .iter()
                    .filter(|r| matches!(r.content, crate::structured_store::Content::Document(_)))
                {
                    body = body.child(p(
                        &format!(
                            "Owned document #{} r{} · {}",
                            r.id,
                            r.revision,
                            r.content.title()
                        ),
                        k,
                    ));
                }
                body = body.child(
                    Button::new("Review exact prospect plan")
                        .on_press(State::review_prospect_plan)
                        .build(k)
                        .key("prospect-plan-review"),
                );
                if let (Some((r, _)), Some(nonce)) =
                    (&state.prospect_plan.review, &state.prospect_plan.nonce)
                {
                    let nonce = nonce.clone();
                    body=body.child(p(&format!("{} · {} rows · {} document revisions. Exact local plan, no outreach authority.",r.title,r.table.rows.len(),r.links.len()),k));
                    for row in &r.table.rows {
                        body = body.child(p(&row.join(" · "), k));
                    }
                    body = body.child(
                        Button::new("Save reviewed prospect plan")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_prospect_plan(&nonce))
                            .build(k)
                            .key("prospect-plan-save"),
                    );
                }
                body = body.child(
                    Button::new("Discard prospect review")
                        .on_press(|s: &mut State| s.prospect_plan.clear_draft())
                        .build(k),
                );
            }
            body=body.child(sub("Reviewed content plan",k))
                .child(p("Plan dates, channels, responsible roles and optional exact saved document links. No publication, calendar scheduling or task assignment.",k))
                .child(Button::new("Create reviewed content plan").variant(ButtonVariant::Outline).on_press(State::begin_content_plan).build(k).key("content-plan-begin"));
            if state.content_plan.open {
                body=body.child(p("Rows: title, channel, date (YYYY-MM-DD), role, status (draft or reviewed), optional draft_id (saved document ID). Reviewed rows require a document. Status is planning metadata only.",k))
                    .child(TextInput::new(&state.content_plan.title).label("Plan title").width(None).on_edit(|s:&mut State|&mut s.content_plan.title).height(crate::theme::TOUCH_TARGET).build(k).key("content-plan-title"))
                    .child(TextInput::new(&state.content_plan.input).label("Explicit content plan rows (JSON)").width(None).height(130.).on_edit(|s:&mut State|&mut s.content_plan.input).build(k).key("content-plan-input"));
                for r in state.structured_artifacts.iter().filter(|r| {
                    r.bot == state.active_bot_id()
                        && matches!(r.content, crate::structured_store::Content::Document(_))
                }) {
                    body = body.child(p(
                        &format!(
                            "Available document #{} r{} · {}",
                            r.id,
                            r.revision,
                            r.content.title()
                        ),
                        k,
                    ));
                }
                body = body.child(
                    Button::new("Review exact content plan")
                        .on_press(State::review_content_plan)
                        .build(k)
                        .key("content-plan-review"),
                );
                if let (Some((r, _)), Some(nonce)) =
                    (&state.content_plan.review, &state.content_plan.nonce)
                {
                    let nonce = nonce.clone();
                    body=body.child(p(&format!("Reviewed {} · {} rows · {} exact document links. All rows shown below; no publication authority.",r.title,r.table.rows.len(),r.links.len()),k));
                    for (i, row) in r.table.rows.iter().enumerate() {
                        body = body.child(p(&format!("{} · {}", i + 1, row.join(" · ")), k));
                    }
                    body = body.child(
                        Button::new("Save reviewed local content plan")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_content_plan(&nonce))
                            .build(k)
                            .key("content-plan-save"),
                    );
                }
                body = body.child(
                    Button::new("Discard content plan")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.content_plan.clear_draft())
                        .build(k),
                );
            }
            use crate::dashboard_store::{Aggregate, Kind, Size};
            if let Some(n) = &state.interactive_report.notice {
                body = body.child(p(n, k));
            }
            body=body.child(sub("Local dashboard cards",k)).child(p("Cards use a saved table revision. Edit and save to refresh, or explicitly review a local refresh schedule. No external service.",k));
            if let Some((old, source)) = state
                .dashboard_edit
                .as_ref()
                .filter(|(_, t)| t.bot == state.active_bot_id())
            {
                body = body
                    .child(sub(
                        &format!("Configure card · {} v{}", source.title, source.revision),
                        k,
                    ))
                    .child(
                        TextInput::new(&state.dashboard_title)
                            .label("Card title")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.dashboard_title)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("dashboard-title"),
                    );
                for kind in [Kind::Table, Kind::Metric, Kind::Bar, Kind::Tracker] {
                    body = body.child(
                        Button::new(format!("{kind:?}"))
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_kind == kind)
                            .on_press(move |s: &mut State| s.dashboard_kind = kind)
                            .build(k)
                            .key(format!("dashboard-kind-{kind:?}")),
                    );
                }
                for size in [Size::S, Size::M, Size::L] {
                    body = body.child(
                        Button::new(format!("{size:?}"))
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_size == size)
                            .on_press(move |s: &mut State| s.dashboard_size = size)
                            .build(k)
                            .key(format!("dashboard-size-{size:?}")),
                    );
                }
                for (i, name) in source.data.columns.iter().enumerate() {
                    body = body.child(
                        Button::new(format!("Column: {name}"))
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_column == i)
                            .on_press(move |s: &mut State| s.dashboard_column = i)
                            .build(k)
                            .key(format!("dashboard-column-{i}")),
                    );
                }
                if state.dashboard_kind == Kind::Metric {
                    body = body.child(p("Metric calculation", k));
                    for aggregate in Aggregate::ALL {
                        body = body.child(
                            Button::new(aggregate.label())
                                .variant(ButtonVariant::Outline)
                                .pressed(state.dashboard_aggregate == aggregate)
                                .on_press(move |s: &mut State| s.dashboard_aggregate = aggregate)
                                .build(k)
                                .key(format!("dashboard-aggregate-{aggregate:?}")),
                        );
                    }
                }
                if state.dashboard_kind == Kind::Bar {
                    body = body.child(p("Chart label column (optional)", k)).child(
                        Button::new("Row number")
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_label_column.is_none())
                            .on_press(|s: &mut State| s.dashboard_label_column = None)
                            .build(k)
                            .key("dashboard-label-none"),
                    );
                    for (i, name) in source.data.columns.iter().enumerate() {
                        if source.data.columns.iter().filter(|c| *c == name).count() != 1 {
                            continue;
                        }
                        let label = name.clone();
                        body = body.child(
                            Button::new(name)
                                .variant(ButtonVariant::Outline)
                                .pressed(state.dashboard_label_column.as_ref() == Some(name))
                                .on_press(move |s: &mut State| {
                                    s.dashboard_label_column = Some(label.clone())
                                })
                                .build(k)
                                .key(format!("dashboard-label-{i}")),
                        );
                    }
                }
                body = body
                    .child(p(
                        "Row filter · exact, case-sensitive cell equality (blank matches blank)",
                        k,
                    ))
                    .child(
                        Button::new("All rows")
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_filter_column.is_none())
                            .on_press(|s: &mut State| s.dashboard_filter_column = None)
                            .build(k)
                            .key("dashboard-filter-none"),
                    );
                for (i, name) in source.data.columns.iter().enumerate() {
                    if source.data.columns.iter().filter(|c| *c == name).count() != 1 {
                        continue;
                    }
                    let column = name.clone();
                    body = body.child(
                        Button::new(name)
                            .variant(ButtonVariant::Outline)
                            .pressed(state.dashboard_filter_column.as_ref() == Some(name))
                            .on_press(move |s: &mut State| {
                                s.dashboard_filter_column = Some(column.clone())
                            })
                            .build(k)
                            .key(format!("dashboard-filter-column-{i}")),
                    );
                }
                if state.dashboard_filter_column.is_some() {
                    body = body.child(
                        TextInput::new(&state.dashboard_filter_value)
                            .label("Exact filter value")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.dashboard_filter_value)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("dashboard-filter-value"),
                    );
                    let matches = state
                        .dashboard_filter_column
                        .as_ref()
                        .and_then(|name| source.data.columns.iter().position(|c| c == name))
                        .map(|i| {
                            source
                                .data
                                .rows
                                .iter()
                                .filter(|r| r[i] == state.dashboard_filter_value.text)
                                .count()
                        });
                    body = body.child(p(
                        &format!(
                            "Preview: {} / {} rows",
                            matches
                                .map(|n| n.to_string())
                                .unwrap_or("Unavailable".into()),
                            source.data.rows.len()
                        ),
                        k,
                    ));
                }
                body = body
                    .child(
                        Button::new(if old.is_some() {
                            "Save card and refresh source"
                        } else {
                            "Create dashboard card"
                        })
                        .variant(ButtonVariant::Submit)
                        .on_press(State::save_dashboard_widget)
                        .build(k)
                        .key("dashboard-save"),
                    )
                    .child(
                        Button::new("Discard card edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.dashboard_edit = None)
                            .build(k),
                    );
            }
            if let Some(layout) = state
                .dashboard_layout
                .as_ref()
                .filter(|l| l.bot == state.active_bot_id())
            {
                body=body.child(sub("Two-dimensional layout",k)).child(p("12 columns × 60 rows. Select a card rectangle to move/resize. Compact live values use saved rectangles; full card details and controls remain below.",k));
                body = body.child(crate::native_dashboard_arrangement::card(state, k));
                let pixels = crate::dashboard_pixel_rect::responsive_rects(
                    60,
                    crate::dashboard_pixel_rect::PixelGrid {
                        width: if handheld { 264.0 } else { 480.0 },
                        row_height: 64.0,
                        gap: 4.0,
                    },
                    &layout.rects,
                );
                if let Ok(pixels) = pixels {
                    let mut canvas = el()
                        .size(pixels.width as f32, pixels.height.max(64.) as f32)
                        .fill(k.c.layer_02)
                        .radius(6.);
                    for px in &pixels.rects {
                        let Some(rect) = layout.rects.iter().find(|r| r.id == px.id) else {
                            continue;
                        };
                        let snap = *rect;
                        let Some(w) = state.dashboard_widgets.iter().find(|w| w.id == rect.id)
                        else {
                            continue;
                        };
                        let title = if rect.width >= 3 {
                            w.config
                                .title
                                .chars()
                                .take(rect.width * 4)
                                .collect::<String>()
                        } else {
                            format!("#{}", rect.id)
                        };
                        let summary = if let Some(r) =
                            state.interactive_report.rows.iter().find(|r| {
                                r.projection.widget == *w
                                    && r.projection.selection != Default::default()
                            }) {
                            format!("{} selected rows", r.projection.matched)
                        } else if !state
                            .interactive_report
                            .rows
                            .iter()
                            .any(|r| r.projection.widget == *w)
                        {
                            "Unavailable".into()
                        } else if let Some(t) = crate::dashboard_store::source(w, &state.tables) {
                            match w.config.kind {
                                Kind::Table => crate::dashboard_store::selected_rows(w, t)
                                    .map(|r| format!("{} rows", r.len()))
                                    .unwrap_or("Unavailable".into()),
                                Kind::Tracker => crate::dashboard_store::filtered_tracker(w, t)
                                    .map(|v| format!("{}/{} done", v.done, v.total))
                                    .unwrap_or("Invalid".into()),
                                Kind::Metric | Kind::Bar => {
                                    crate::dashboard_store::numeric_summary(w, t)
                                        .ok()
                                        .and_then(|v| w.config.aggregate.value(&v))
                                        .map(|n| format!("{} {n:.3}", w.config.aggregate.label()))
                                        .unwrap_or("No numeric value".into())
                                }
                            }
                        } else {
                            "Stale source".into()
                        };
                        let label = if rect.height >= 2 && rect.width >= 3 {
                            format!("{title}\n{summary}")
                        } else {
                            title
                        };
                        canvas = canvas.child(
                            Button::new(label)
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.begin_dashboard_rect(snap))
                                .build(k)
                                .key(format!("layout-rect-{}", rect.id))
                                .size(px.width as f32, px.height as f32)
                                .absolute(px.x as f32, px.y as f32),
                        );
                    }
                    body = body.child(canvas.key("dashboard-layout-canvas"));
                } else {
                    body = body.child(p("Responsive dashboard geometry unavailable.", k));
                }
                if let Some(layout) = &state.dashboard_layout {
                    let chat = state.current().id;
                    let snap = layout.clone();
                    body = body.child(
                        Button::new("Inspect layout revision history")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.inspect_layout_history(chat, &snap))
                            .build(k)
                            .key("dashboard-layout-history"),
                    );
                    if let Some((c, current, rows)) = &state.layout_history {
                        if *c == chat && current == layout && !state.current().archived {
                            if rows.is_empty() {
                                body = body
                                    .child(p("Derived default layout; no durable history yet.", k));
                            }
                            for v in rows {
                                body=body.child(p(&format!("r{} · {} rectangles · SHA-256 {} · legacy baseline {} · restored from {:?}",v.layout.revision,v.layout.rects.len(),v.digest,v.legacy_baseline,v.restored_from),k));
                                if v.layout.revision < layout.revision {
                                    let current = layout.clone();
                                    let rev = v.layout.revision;
                                    let digest = v.digest.clone();
                                    body = body.child(
                                        Button::new(format!("Review layout restoration r{rev}"))
                                            .on_press(move |s: &mut State| {
                                                s.review_layout_restore(
                                                    chat, &current, rev, &digest,
                                                )
                                            })
                                            .build(k)
                                            .key(format!("dashboard-layout-restore-{rev}")),
                                    );
                                }
                            }
                            if let Some((c, r, nonce)) = &state.layout_restore {
                                if *c == chat && r.current() == layout {
                                    let nonce = nonce.clone();
                                    body=body.child(p(&format!("Restore exact geometry r{} as new revision. Identical current widget identities required. Five-minute review; no widget, source or refresh change.",r.selected().layout.revision),k)).child(text(format!("Current: {:?}
Selected: {:?}
Identities: {:?}",layout.rects,r.selected().layout.rects,r.selected().identities)).font(k.ty.small).wrap_anywhere()).child(Button::new("Confirm new layout revision").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_layout_restore(&nonce)).build(k).key("dashboard-layout-restore-confirm"));
                                }
                            }
                            body = body.child(
                                Button::new("Close layout history")
                                    .on_press(State::clear_layout_history)
                                    .build(k),
                            );
                        }
                    }
                }

                if let Some((_, rect)) = &state.dashboard_rect_edit {
                    for (label, axis, delta) in [
                        ("Up", 0, -1),
                        ("Down", 0, 1),
                        ("Left", 1, -1),
                        ("Right", 1, 1),
                        ("Narrower", 2, -1),
                        ("Wider", 2, 1),
                        ("Shorter", 3, -1),
                        ("Taller", 3, 1),
                    ] {
                        body = body.child(
                            Button::new(label)
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.nudge_dashboard_rect(axis, delta))
                                .build(k)
                                .key(format!("dashboard-nudge-{label}")),
                        );
                    }

                    body=body.child(p(&format!("Edit card #{} · row,column,width,height (row and column start at 1)",rect.id),k))
                        .child(TextInput::new(&state.dashboard_rect_input).label("Rectangle").width(None).on_edit(|s:&mut State|&mut s.dashboard_rect_input).height(crate::theme::TOUCH_TARGET).build(k).key("dashboard-rectangle-input"))
                        .child(Button::new("Save reviewed rectangle").variant(ButtonVariant::Submit).on_press(State::save_dashboard_rect).build(k).key("dashboard-rectangle-save"))
                        .child(Button::new("Discard rectangle edit").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.dashboard_rect_edit=None).build(k));
                }
            }
            for (position, w) in state
                .dashboard_widgets
                .iter()
                .filter(|w| w.bot == state.active_bot_id())
                .enumerate()
            {
                let mut card = col()
                    .w_full()
                    .gap(7.)
                    .padding(12.)
                    .radius(10.)
                    .fill(k.c.layer_01)
                    .child(sub(&w.config.title, k))
                    .child(p(
                        &format!(
                            "{:?} · {:?} · table #{} revision {}",
                            w.config.kind, w.config.size, w.source, w.source_revision
                        ),
                        k,
                    ));
                if state.interactive_report.rows.iter().any(|r| {
                    r.projection.widget == *w && r.projection.selection == Default::default()
                }) {
                    if let Some(t) = crate::dashboard_store::source(w, &state.tables) {
                        let limit = match w.config.size {
                            Size::S => 3,
                            Size::M => 6,
                            Size::L => 12,
                        };
                        let c = w.config.column;
                        let selected =
                            crate::dashboard_store::selected_rows(w, t).unwrap_or_default();
                        if let Some(f) = &w.config.filter {
                            card = card.child(p(
                                &format!(
                                    "Filter: {} = {:?} · {} / {} rows",
                                    f.column,
                                    f.equals,
                                    selected.len(),
                                    t.data.rows.len()
                                ),
                                k,
                            ));
                        }
                        match w.config.kind {
                            Kind::Table => {
                                card = card.child(p(
                                    &format!("{} rows · {}", selected.len(), t.data.columns[c]),
                                    k,
                                ));
                                for (_, r) in selected.iter().take(limit) {
                                    card = card.child(
                                        text(&r[c])
                                            .font(k.ty.small)
                                            .color(k.c.text_base)
                                            .wrap_anywhere(),
                                    );
                                }
                            }
                            Kind::Metric | Kind::Bar => {
                                match crate::dashboard_store::numeric_summary(w, t) {
                                    Ok(v) => {
                                        let metric = w
                                            .config
                                            .aggregate
                                            .value(&v)
                                            .map(|n| n.to_string())
                                            .unwrap_or("Unavailable".into());
                                        card = card
                                            .child(sub(
                                                &format!(
                                                    "{}: {metric}",
                                                    w.config.aggregate.label()
                                                ),
                                                k,
                                            ))
                                            .child(p(
                                                &format!(
                                                    "{} · numeric {} · blank {} · text {}",
                                                    t.data.columns[c], v.numeric, v.missing, v.text
                                                ),
                                                k,
                                            ));
                                        if w.config.kind == Kind::Bar {
                                            match crate::dashboard_store::bar_preview(w, t, limit) {
                                                Ok(preview) => {
                                                    card=card.child(p("Signed bars · zero at center · common scale across selected rows",k));
                                                    for r in preview.rows {
                                                        if let Some(n) = r.value {
                                                            let extent = (n.abs() / preview.scale)
                                                                as f32
                                                                * 80.;
                                                            card = card
                                                                .child(p(
                                                                    &format!("{}: {n}", r.label),
                                                                    k,
                                                                ))
                                                                .child(
                                                                    row()
                                                                        .center_y()
                                                                        .gap(2.)
                                                                        .child(
                                                                            row()
                                                                                .w(80.)
                                                                                .justify_end()
                                                                                .child(
                                                                                    el().w(
                                                                                        if n < 0. {
                                                                                            extent
                                                                                        } else {
                                                                                            0.
                                                                                        },
                                                                                    )
                                                                                    .h(9.)
                                                                                    .fill(
                                                                                        k.c.danger
                                                                                            .fg,
                                                                                    ),
                                                                                ),
                                                                        )
                                                                        .child(
                                                                            el().w(1.).h(15.).fill(
                                                                                k.c.text_muted,
                                                                            ),
                                                                        )
                                                                        .child(
                                                                            el().w(if n > 0. {
                                                                                extent
                                                                            } else {
                                                                                0.
                                                                            })
                                                                            .h(9.)
                                                                            .fill(k.c.bg_accent),
                                                                        ),
                                                                );
                                                        } else {
                                                            card = card.child(p(
                                                                &format!(
                                                                    "{}: no numeric value",
                                                                    r.label
                                                                ),
                                                                k,
                                                            ));
                                                        }
                                                    }
                                                    if preview.omitted > 0 {
                                                        card = card.child(p(
                                                            &format!(
                                                                "{} more selected rows",
                                                                preview.omitted
                                                            ),
                                                            k,
                                                        ));
                                                    }
                                                }
                                                Err(e) => card = card.child(p(e, k)),
                                            }
                                        }
                                    }
                                    Err(e) => card = card.child(p(e, k)),
                                }
                            }
                            Kind::Tracker => match crate::dashboard_store::filtered_tracker(w, t) {
                                Ok(v) => {
                                    card = card.child(p(
                                        &format!(
                                            "{} done / {} · {} in progress · {} blocked · {} todo",
                                            v.done, v.total, v.in_progress, v.blocked, v.todo
                                        ),
                                        k,
                                    ));
                                    if let Some(n) = v.done_percent {
                                        card = card.child(p(&format!("{n}% complete"), k));
                                    }
                                }
                                Err(e) => card = card.child(p(&e, k)),
                            },
                        }
                    } else {
                        card=card.child(p("Source revision changed or is unavailable. No current values displayed until reviewed refresh.",k));
                    }
                }
                card = card.child(crate::native_dashboard_report::card(state, k, w));
                if let Some(t) = state
                    .tables
                    .iter()
                    .find(|t| t.bot == w.bot && t.id == w.source)
                {
                    let snapshot = w.clone();
                    let source = t.clone();
                    card = card.child(
                        Button::new("Edit / refresh card")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.begin_dashboard_widget(&source, Some(&snapshot))
                            })
                            .build(k)
                            .key(format!("dashboard-edit-{}", w.id)),
                    );
                }
                let bot = w.bot;
                let chat = state.current().id;
                let snap = w.clone();
                let id = w.id;
                card = card.child(
                    Button::new("Inspect dashboard configuration history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.inspect_dashboard_config_history(bot, chat, &snap)
                        })
                        .build(k)
                        .key(format!("dashboard-config-history-{id}")),
                );
                if let Some((b, c, current, rows)) = &state.dashboard_config_history {
                    if *b == bot && *c == chat && current == w && !state.current().archived {
                        for v in rows {
                            let selection = state.store.as_ref().and_then(|db| {
                                crate::dashboard_store::interactive_report::selection(
                                    db.connection(),
                                    &v.widget,
                                )
                                .ok()
                            });
                            card = card.child(p(
                                &format!("Historical report filters: {:?}", selection),
                                k,
                            ));
                            card=card.child(p(&format!("r{} · source #{} r{} · SHA-256 {} · legacy baseline {} · restored from {:?}",v.widget.revision,v.widget.source,v.widget.source_revision,v.digest,v.legacy_baseline,v.restored_from),k)).child(text(format!("{:?}",v.widget.config)).font(k.ty.small).wrap_anywhere());
                            if v.widget.revision < w.revision {
                                let current = w.clone();
                                let v = v.clone();
                                let rev = v.widget.revision;
                                card = card.child(
                                    Button::new(format!("Review restoration of r{rev}"))
                                        .on_press(move |s: &mut State| {
                                            s.review_dashboard_config_restore(
                                                bot, chat, &current, &v,
                                            )
                                        })
                                        .build(k)
                                        .key(format!("dashboard-config-restore-{id}-{rev}")),
                                );
                            }
                        }
                        if let Some((b, c, r, nonce)) = &state.dashboard_config_restore {
                            if *b == bot && *c == chat && r.current() == w {
                                let nonce = nonce.clone();
                                card = card.child(p(
                                    &format!(
                                        "Restore selected report filters: {:?}",
                                        r.selected_report()
                                    ),
                                    k,
                                ));
                                card=card.child(p(&format!("Restore exact r{} as a NEW revision. Source #{} r{} must remain exact and compatible; old refresh authorization disabled. Five-minute review, no dispatch.",r.selected().widget.revision,r.selected().widget.source,r.selected().widget.source_revision),k)).child(Button::new("Confirm configuration restoration").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_dashboard_config_restore(&nonce)).build(k).key(format!("dashboard-config-confirm-{id}")));
                            }
                        }
                        card = card.child(
                            Button::new("Close configuration history")
                                .on_press(State::clear_dashboard_config_history)
                                .build(k),
                        );
                    }
                }
                let up = w.clone();
                let down = w.clone();
                card = card
                    .child(
                        Button::new("Move card earlier")
                            .variant(ButtonVariant::Outline)
                            .disabled(position == 0)
                            .on_press(move |s: &mut State| s.move_dashboard_card(&up, true))
                            .build(k)
                            .key(format!("dashboard-up-{}", w.id)),
                    )
                    .child(
                        Button::new("Move card later")
                            .variant(ButtonVariant::Outline)
                            .disabled(position + 1 == state.dashboard_widgets.len())
                            .on_press(move |s: &mut State| s.move_dashboard_card(&down, false))
                            .build(k)
                            .key(format!("dashboard-down-{}", w.id)),
                    );
                let policy = state
                    .dashboard_refresh_policies
                    .iter()
                    .find(|p| p.widget == w.id);
                if let Some(p0) = policy {
                    card = card.child(p(
                        &format!(
                            "Local scheduled refresh · {} · {} seconds · next UTC epoch {}",
                            if p0.active { "Enabled" } else { "Disabled" },
                            p0.interval,
                            p0.next_due
                        ),
                        k,
                    ));
                    if p0.active {
                        let snap = p0.clone();
                        card = card.child(
                            Button::new("Review stopping scheduled refresh")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| s.stop_dashboard_refresh(&snap))
                                .build(k)
                                .key(format!("refresh-stop-{}", w.id)),
                        );
                    }
                }
                let snap = w.clone();
                card = card.child(
                    Button::new("Review local refresh schedule")
                        .variant(ButtonVariant::Outline)
                        .disabled(crate::dashboard_store::source(w, &state.tables).is_none())
                        .on_press(move |s: &mut State| s.review_dashboard_refresh(&snap))
                        .build(k)
                        .key(format!("refresh-review-{}", w.id)),
                );
                if let Some(r) = state
                    .dashboard_refresh_review
                    .as_ref()
                    .filter(|r| r.widget == *w)
                {
                    let token = r.token;
                    card=card.child(p(&format!("Review agent {} / nonarchived chat {} · widget {} r{} · source {} pinned r{}, current r{:?} · config {:?} · old policy {:?} · pause {:?} at review · expires within 5 minutes. Local table only; no external retrieval. Manual edits stop policy.",w.bot,r.chat,w.id,w.revision,w.source,w.source_revision,r.source.as_ref().map(|t|t.revision),w.config,r.old,r.pause),k));
                    if !r.stop {
                        card = card
                            .child(
                                TextInput::new(&state.dashboard_refresh_interval)
                                    .label("Interval seconds (60–86400)")
                                    .width(None)
                                    .on_edit(|s: &mut State| {
                                        if let Some(r) = s.dashboard_refresh_review.as_mut() {
                                            r.previewed = false;
                                        }
                                        &mut s.dashboard_refresh_interval
                                    })
                                    .height(crate::theme::TOUCH_TARGET)
                                    .build(k)
                                    .key("refresh-interval"),
                            )
                            .child(
                                Button::new("Preview exact refresh interval")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.preview_dashboard_refresh(token)
                                    })
                                    .build(k)
                                    .key("refresh-preview"),
                            );
                    }
                    if r.previewed {
                        card=card.child(p(&format!("{} · reviewed interval {} seconds · earliest enable due UTC epoch {} (scheduled from confirmation) · confirmation expires UTC epoch {}",if r.stop {"Stop this exact policy"} else {"Enable this exact policy"},r.interval,r.created.saturating_add(r.interval),r.created.saturating_add(300)),k))
                            .child(Button::new(if r.stop {"Confirm reviewed stop once"} else {"Confirm reviewed refresh once"}).variant(ButtonVariant::Submit).on_press(move |s:&mut State|s.save_dashboard_refresh(token)).build(k).key("refresh-confirm"));
                    }
                    card = card.child(
                        Button::new("Discard refresh review")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.dashboard_refresh_review = None)
                            .build(k),
                    );
                }
                let snap = w.clone();
                card = card.child(
                    Button::new("Inspect local refresh history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.inspect_dashboard_refresh_history(&snap))
                        .build(k)
                        .key(format!("refresh-history-{}", w.id)),
                );
                if let Some((_, h)) = state
                    .dashboard_refresh_history
                    .as_ref()
                    .filter(|(id, _)| *id == w.id)
                {
                    card=card.child(p(&format!("Actual tick receipts: {} total; {} retained (maximum 32). {} Missed intervals coalesce into one observed tick; no invented slots. Manual stop is policy state, not a tick receipt.",h.total,h.receipts.len(),if h.legacy_gap {"Legacy history gap: ticks before evidence migration are unknown."} else {"No legacy tick history gap recorded."}),k));
                    for r in &h.receipts {
                        card=card.child(p(&format!("#{} {} / {} · due {} observed {} · widget r{} → {:?} · source r{:?} → {:?}",r.sequence,r.outcome,r.reason,r.due,r.observed,r.old_widget_revision,r.new_widget_revision,r.old_source_revision,r.new_source_revision),k));
                    }
                }
                let duplicate = w.clone();
                card = card.child(
                    Button::new("Duplicate card")
                        .variant(ButtonVariant::Outline)
                        .disabled(crate::dashboard_store::source(w, &state.tables).is_none())
                        .on_press(move |s: &mut State| s.duplicate_dashboard_widget(&duplicate))
                        .build(k)
                        .key(format!("dashboard-duplicate-{}", w.id)),
                );
                let snapshot = w.clone();
                card = card.child(
                    Button::new("Remove dashboard card")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| s.remove_dashboard_widget(&snapshot))
                        .build(k)
                        .key(format!("dashboard-remove-{}", w.id)),
                );
                body = body.child(card.key(format!("dashboard-card-{}", w.id)));
            }
            if !state.dashboard_events.is_empty() {
                body = body.child(sub("Recent dashboard changes", k)).child(p(
                    "Local edit history, not automatic usage telemetry. Latest 20 events.",
                    k,
                ));
                for e in state.dashboard_events.iter().take(20) {
                    body = body.child(p(
                        &format!(
                            "#{} · card {} v{} · {} · UTC epoch {}",
                            e.id, e.widget, e.revision, e.action, e.at
                        ),
                        k,
                    ));
                }
            }
        }
        for table in state.tables.iter().filter(|t| {
            t.bot == state.active_bot_id()
                && t.title
                    .to_lowercase()
                    .contains(&state.search.text.trim().to_lowercase())
        }) {
            if let Some(v) = state
                .drive_sheet_fixture
                .receipts
                .iter()
                .find(|v| v.kind == "sheets_table" && v.id == table.id)
            {
                body = body.child(p(
                    &format!(
                        "Synthetic fixture {} r{} · {} · source digest {}",
                        v.fixture,
                        v.revision,
                        if v.original {
                            "original projection"
                        } else {
                            "edited or unavailable"
                        },
                        v.digest
                    ),
                    k,
                ));
            }
            body = body.child(crate::table_store::history_card(
                &state.table_history,
                table,
                state.current().id,
                state.table_history_allowed(),
                k,
                State::table_history_action,
            ));
            if crate::reviewed_budget::eligible(table) {
                let snap = table.clone();
                body = body.child(
                    Button::new(format!("Review local budget report · {}", table.title))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_budget_report(&snap))
                        .build(k)
                        .key(format!("budget-report-{}", table.id)),
                );
                if let Some((r, _, nonce)) = state
                    .budget_report_review
                    .as_ref()
                    .filter(|(r, _, _)| r.source == *table)
                {
                    let nonce = nonce.clone();
                    body = body
                        .child(p(&r.content.encode(), k))
                        .child(
                            Button::new("Save exact reviewed budget report")
                                .variant(ButtonVariant::Submit)
                                .on_press(move |s: &mut State| s.confirm_budget_report(&nonce))
                                .build(k)
                                .key("budget-report-save"),
                        )
                        .child(
                            Button::new("Discard budget review")
                                .on_press(|s: &mut State| s.budget_report_review = None)
                                .build(k),
                        );
                }
            }
            if let Some(v) = state
                .prospect_plan
                .receipts
                .iter()
                .find(|r| r.table == table.id)
            {
                body=body.child(p(&format!("Local prospect plan · {} · original snapshot {} · {} / {} document revisions current · {} / {} retained exact source snapshots. No contact or publication evidence.",if v.original{"Original reviewed plan"}else{"Edited since review"},if v.retained_original{"matches receipt"}else{"unavailable (not verified)"},v.current,v.links,v.retained_links,v.links),k));
            }
            let edit = table.clone();
            if let Some(r) = state
                .content_plan
                .receipts
                .iter()
                .find(|r| r.table == table.id)
            {
                body=body.child(p(&format!("Content planning table #{} · {} · original snapshot {} · {} / {} linked document revisions current · {} / {} retained exact source snapshots. Not a publication or assignment record.",table.id,if r.original{"Original reviewed plan"}else{"Edited since review"},if r.retained_original{"matches receipt"}else{"unavailable (not verified)"},r.current,r.links,r.retained_links,r.links),k));
            }
            for format in ["xlsx", "docx", "pdf"] {
                let snap = table.clone();
                body = body.child(
                    Button::new(if format == "xlsx" {
                        "Export XLSX"
                    } else {
                        if format == "pdf" {
                            "Export table report PDF"
                        } else {
                            "Export table report DOCX"
                        }
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                        s.pick_generated_export(
                            crate::reviewed_file_export::GeneratedSource::Table(snap.clone()),
                            format,
                            tx,
                        );
                    })
                    .build(k)
                    .key(format!("table-office-{}-{format}", table.id)),
                );
            }
            let export = table.clone();
            let widget_source = table.clone();
            body = body.child(
                col()
                    .w_full()
                    .gap(8.)
                    .padding(12.)
                    .radius(10.)
                    .fill(k.c.layer_01)
                    .child(
                        text(&table.title)
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(p(
                        &format!(
                            "{} columns · {} rows · revision {}",
                            table.data.columns.len(),
                            table.data.rows.len(),
                            table.revision
                        ),
                        k,
                    ))
                    .child(
                        Button::new("Open table")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_table(Some(&edit)))
                            .build(k)
                            .key(format!("table-open-{}", table.id)),
                    )
                    .child(
                        Button::new("Add dashboard card")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.begin_dashboard_widget(&widget_source, None)
                            })
                            .build(k)
                            .key(format!("dashboard-add-{}", table.id)),
                    )
                    .child(
                        Button::new("Export CSV")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.pick_generated_export(
                                    crate::reviewed_file_export::GeneratedSource::Table(
                                        export.clone(),
                                    ),
                                    "csv",
                                    tx,
                                );
                            })
                            .build(k)
                            .key(format!("table-export-{}", table.id)),
                    ),
            );
        }
    }
    if state.space_filter < 2 {
        let mut cards = if handheld {
            col().gap(14.0)
        } else {
            row().gap(14.0)
        };
        for (i, title) in ["Garden planning notes", "A weekend project brief"]
            .into_iter()
            .enumerate()
            .filter(|_| state.is_demo())
        {
            if !state.search.text.trim().is_empty()
                && !title
                    .to_lowercase()
                    .contains(&state.search.text.to_lowercase())
            {
                continue;
            }
            cards = cards.child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .max_w(300.0)
                    .gap(7.0)
                    .child(document_preview(k, i == 1))
                    .child(
                        Button::new(title)
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| s.open_artifact(title))
                            .build(k)
                            .key(format!("artifact-{i}"))
                            .h(crate::theme::TOUCH_TARGET)
                            .fill(if state.selected_spaces.iter().any(|s| s == title) {
                                k.c.layer_02
                            } else {
                                k.c.page
                            })
                            .w_full()
                            .justify_start(),
                    )
                    .child(p("Space · Local preview", k)),
            );
        }
        body = body.child(cards);
        for item in state
            .workspace_items
            .iter()
            .filter(|i| i.bot == state.active_bot_id() && i.section == Section::Spaces)
        {
            if !item
                .body
                .to_lowercase()
                .contains(&state.search.text.trim().to_lowercase())
            {
                continue;
            }
            let title = item.body.clone();
            let label = title.clone();
            let item_id = item.id;
            let selected = state.selected_spaces.contains(&title);
            body = body.child(
                Button::new(&label)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.open_artifact(&title))
                    .build(k)
                    .key(format!("custom-space-{item_id}"))
                    .fill(if selected { k.c.layer_02 } else { k.c.page })
                    .w_full()
                    .justify_start()
                    .h(44.0)
                    .radius(12.0),
            );
        }

        for item in state
            .workspace_items
            .iter()
            .filter(|i| i.bot == state.active_bot_id() && i.section == Section::Collections)
        {
            body = body.child(p(&item.body, k));
        }
    } else {
        body = body.child(spaces_media_empty(state.space_filter, k));
    }
    row()
        .key("workspace-spaces")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(sidebar)
        .child(el().w(1.0).h_full().fill(k.c.border_base))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .scroll(ScrollSpec::default())
                .child(body.padding(if handheld { 14.0 } else { 32.0 }))
                .scroll_bar(k),
        )
}
pub fn artifact(state: &State, k: &Kit, handheld: bool) -> El {
    if state
        .table_edit
        .as_ref()
        .is_some_and(|(bot, _)| *bot == state.active_bot_id())
    {
        let parsed = crate::table_store::parse(&state.table_data.text);
        let mut body=col().gap(14.)
            .child(h("Local table",k))
            .child(p("Edit the table as structured JSON. Cells are text, not executable formulas. Save to keep it in this agent's Spaces.",k))
            .child(TextInput::new(&state.table_title).label("Table title").width(None).on_edit(|s:&mut State|&mut s.table_title).height(crate::theme::TOUCH_TARGET).build(k).key("table-title"))
            .child(TextInput::new(&state.table_data).label("Columns and rows (JSON)").width(None).height(140.).on_edit(|s:&mut State|&mut s.table_data).build(k).key("table-json"))
            .child(Button::new("Save table").variant(ButtonVariant::Submit).disabled(parsed.is_err()||!state.live_allowed()||state.table_cell.is_some()||state.table_header.is_some()).on_press(State::save_table).build(k).key("table-save"))
            .child(Button::new("Back to Spaces · discard edit").variant(ButtonVariant::Outline).on_press(|s:&mut State|s.open_section(Section::Spaces)).build(k).key("table-discard"));
        if let Some(notice) = &state.table_notice {
            body = body.child(p(notice, k));
        }
        body = body.child(
            Button::new("Review cleaning into a new copy")
                .variant(ButtonVariant::Outline)
                .on_press(State::review_table_cleaning)
                .build(k)
                .key("table-clean-review"),
        );
        if let Some((r, _)) = &state.cleaning_review {
            body=body.child(p(&format!("Exact draft: {} changed headers/cells, {} empty rows removed. Original table and draft stay unchanged. Formula-bearing sources refused.",r.changed,r.removed),k))
                .child(p(&format!("Before: {}\nAfter: {}",r.raw,crate::table_store::encode(&r.output)),k))
                .child(Button::new("Save reviewed cleaned copy").variant(ButtonVariant::Submit).on_press(State::save_cleaned_copy).build(k).key("table-clean-save"))
                .child(Button::new("Discard cleaning review").on_press(|s:&mut State|s.cleaning_review=None).build(k));
        }
        match parsed {
            Ok(t) => {
                body=body.child(sub(&format!("Spreadsheet · {} rows × {} columns",t.rows.len(),t.columns.len()),k))
                    .child(p("Text cells only. Changes below edit the draft; Save persists the complete table. CSV import replaces this draft, not the saved revision.",k))
                    .child(TextInput::new(&state.table_csv).label("Paste CSV to import").width(None).height(90.).on_edit(|s:&mut State|&mut s.table_csv).build(k).key("table-csv"))
                    .child(Button::new("Replace draft from CSV").variant(ButtonVariant::Outline).disabled(state.table_csv.text.is_empty()).on_press(State::import_table_csv).build(k).key("table-import-csv"))
                    .child(Button::new("Add empty row").variant(ButtonVariant::Outline).disabled(t.rows.len()>=200).on_press(State::append_table_row).build(k).key("table-add-row"));
                body=body.child(sub("Calculate from cells",k)).child(p("Explicit arithmetic replaces the selected destination with a text value in the unsaved draft. No formula execution or recalculation.",k))
                    .child(TextInput::new(&state.calc_left).label("Left operand cell").width(None).on_edit(|s:&mut State|&mut s.calc_left).height(crate::theme::TOUCH_TARGET).build(k).key("calc-left"))
                    .child(TextInput::new(&state.calc_right).label("Right operand cell").width(None).on_edit(|s:&mut State|&mut s.calc_right).height(crate::theme::TOUCH_TARGET).build(k).key("calc-right"))
                    .child(TextInput::new(&state.calc_target).label("Replace destination cell").width(None).on_edit(|s:&mut State|&mut s.calc_target).height(crate::theme::TOUCH_TARGET).build(k).key("calc-target"));
                for (label, op) in [
                    ("Add", crate::numeric_operation::Operation::Add),
                    ("Subtract", crate::numeric_operation::Operation::Subtract),
                    ("Multiply", crate::numeric_operation::Operation::Multiply),
                    ("Divide", crate::numeric_operation::Operation::Divide),
                ] {
                    body = body.child(
                        Button::new(label)
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.calculate_table_value(op))
                            .build(k)
                            .key(format!("calc-{label}")),
                    );
                }
                if let Some(notice) = &state.calc_notice {
                    body = body.child(p(notice, k));
                }
                body=body.child(sub("Reviewed formula batch",k))
                    .child(p(r#"Enter JSON objects with cell and expression, e.g. [{"cell":"C1","expression":"(A1+B1)*2"}]. Local A1 references, finite arithmetic, no leading =, functions or external links. Preview resolves dependencies; applying updates the reviewed definitions and numeric values. Save to persist; re-preview after input changes."#,k))
                    .child(TextInput::new(&state.formula_input).label("Formula batch JSON").width(None).height(110.).on_edit(|s:&mut State|&mut s.formula_input).build(k).key("formula-input"))
                    .child(Button::new("Preview formula calculation").variant(ButtonVariant::Outline).on_press(State::preview_formula_batch).build(k).key("formula-preview"));
                if let Ok(contract) =
                    crate::table_formula::calculator_contract(&t, &state.formula_input.text)
                {
                    body=body.child(sub("Reusable calculator",k)).child(p("Inputs are editable; outputs reflect last applied values until reviewed recalculation. Use Preview formula calculation and Apply, then save.",k));
                    let snapshot = std::sync::Arc::new(t.clone());
                    let raw = std::sync::Arc::new(state.formula_input.text.clone());
                    for cell in contract.inputs {
                        let a = crate::grid_cell_reference::parse_cell_reference(&cell)
                            .expect("validated input");
                        let label = format!("Edit input {cell}: {}", t.rows[a.row][a.column]);
                        let key = format!("calculator-input-{cell}");
                        let snap = snapshot.clone();
                        let formulas = raw.clone();
                        body = body.child(
                            Button::new(label)
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.begin_calculator_input(&cell, &snap, &formulas)
                                })
                                .build(k)
                                .key(key),
                        );
                    }
                    for cell in contract.outputs {
                        let a = crate::grid_cell_reference::parse_cell_reference(&cell)
                            .expect("validated output");
                        body = body
                            .child(p(&format!("Output {cell}: {}", t.rows[a.row][a.column]), k));
                    }
                    if state.calculator_input.is_some() {
                        body = body
                            .child(
                                TextInput::new(&state.calculator_value)
                                    .label("Numeric input")
                                    .width(None)
                                    .on_edit(|s: &mut State| &mut s.calculator_value)
                                    .height(crate::theme::TOUCH_TARGET)
                                    .build(k)
                                    .key("calculator-value"),
                            )
                            .child(
                                Button::new("Apply input edit")
                                    .on_press(State::apply_calculator_input)
                                    .build(k)
                                    .key("calculator-input-apply"),
                            )
                            .child(
                                Button::new("Discard input edit")
                                    .on_press(|s: &mut State| s.calculator_input = None)
                                    .build(k),
                            );
                    }
                }
                if state.formula_applied.is_some() {
                    body=body.child(Button::new(if state.formula_auto{"Disable automatic recalculation"}else{"Enable automatic recalculation for this draft"}).variant(ButtonVariant::Outline).on_press(State::toggle_formula_auto).build(k).key("formula-auto"))
                        .child(p("Opt-in: recalculates only already reviewed definitions after valid grid edits and on explicit save. Invalid calculations reject the edit. Structural row changes require manual mode.",k));
                    body=body.child(p("Formula definitions are attached to this draft. Changes to inputs require reviewed recalculation before save; cell addresses stay fixed.",k))
                        .child(Button::new("Remove formula definitions (keep values)").variant(ButtonVariant::Ghost).on_press(State::clear_formula_definitions).build(k).key("formula-remove"));
                }
                if let (Some(preview), Some((_, token, _))) =
                    (&state.formula_preview, &state.calculator_review)
                {
                    let token = token.clone();
                    for v in &preview.values {
                        body = body.child(
                            text(format!("{} ← {} = {}", v.cell, v.expression, v.result))
                                .font(k.ty.small)
                                .wrap_anywhere(),
                        );
                    }
                    body = body
                        .child(
                            Button::new("Apply reviewed formula values")
                                .variant(ButtonVariant::Submit)
                                .on_press(move |s: &mut State| s.confirm_formula_batch(&token))
                                .build(k)
                                .key("formula-apply"),
                        )
                        .child(
                            Button::new("Discard formula preview")
                                .variant(ButtonVariant::Ghost)
                                .on_press(State::clear_calculator_review)
                                .build(k),
                        );
                }
                body=body.child(sub("Cell range tools",k)).child(p("A1 references are based on data rows, excluding headers. Select a rectangle to summarize or paste text into existing cells.",k))
                    .child(TextInput::new(&state.range_first).label("First cell").width(None).on_edit(|s:&mut State|&mut s.range_first).height(crate::theme::TOUCH_TARGET).build(k).key("range-first"))
                    .child(TextInput::new(&state.range_last).label("Last cell").width(None).on_edit(|s:&mut State|&mut s.range_last).height(crate::theme::TOUCH_TARGET).build(k).key("range-last"));
                match crate::table_range::summary(&t,&state.range_first.text,&state.range_last.text){
                    Ok(v)=>body=body.child(p(&format!("{} cells · {} blank · {} numeric · {} text · sum {:?} · mean {:?} · min {:?} · max {:?}",v.count,v.missing,v.numeric,v.text,v.sum,v.mean,v.min,v.max),k)),
                    Err(e)=>body=body.child(p(&e,k)),
                }
                body = body
                    .child(
                        TextInput::new(&state.range_paste)
                            .label("Paste tab-separated text")
                            .width(None)
                            .height(90.)
                            .on_edit(|s: &mut State| &mut s.range_paste)
                            .build(k)
                            .key("range-paste"),
                    )
                    .child(
                        Button::new("Preview range paste")
                            .variant(ButtonVariant::Outline)
                            .on_press(State::preview_range_paste)
                            .build(k)
                            .key("range-preview"),
                    );
                if let Some(preview) = &state.range_preview {
                    body=body.child(p(&format!("Replace cells {}–{} ({} rows × {} columns) using the reviewed text below. Draft only.",preview.first,preview.last,preview.values.len(),preview.values[0].len()),k));
                    let raw = serde_json::to_string(&preview.values).unwrap_or_default();
                    body = body
                        .child(
                            text(raw)
                                .font(k.ty.small)
                                .color(k.c.text_base)
                                .wrap_anywhere(),
                        )
                        .child(
                            Button::new("Apply reviewed range paste")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::apply_range_paste)
                                .build(k)
                                .key("range-apply"),
                        )
                        .child(
                            Button::new("Discard paste preview")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.range_preview = None)
                                .build(k),
                        );
                }
                let selected = state.table_column.min(t.columns.len() - 1);
                for (i, header) in t.columns.iter().enumerate() {
                    let old = header.clone();
                    body = body.child(
                        row()
                            .gap(5.)
                            .child(
                                Button::new(format!(
                                    "{}{}",
                                    if i == selected { "Selected: " } else { "" },
                                    header
                                ))
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.table_column = i;
                                    s.table_offset = 0;
                                })
                                .build(k)
                                .key(format!("table-select-column-{i}")),
                            )
                            .child(
                                Button::new("Rename")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| s.edit_table_header(i, &old))
                                    .build(k)
                                    .key(format!("table-header-{i}")),
                            ),
                    );
                }
                if state.table_header.is_some() {
                    body = body
                        .child(
                            TextInput::new(&state.table_header_text)
                                .label("New column name")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.table_header_text)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("table-header-text"),
                        )
                        .child(
                            Button::new("Apply column name")
                                .on_press(State::apply_table_header)
                                .build(k),
                        )
                        .child(
                            Button::new("Discard header edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.table_header = None)
                                .build(k),
                        );
                }
                body = body
                    .child(p(&format!("Filter and sort by {}", t.columns[selected]), k))
                    .child(
                        TextInput::new(&state.table_filter_text)
                            .label(if state.table_filter_exact {
                                "Exact text"
                            } else {
                                "Contains text"
                            })
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.table_filter_text)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("table-filter-text"),
                    )
                    .child(
                        Button::new(if state.table_filter_exact {
                            "Use contains filter"
                        } else {
                            "Use exact filter"
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut State| {
                            s.table_filter_exact = !s.table_filter_exact;
                            s.table_offset = 0;
                        })
                        .build(k),
                    )
                    .child(
                        Button::new("Sort text ascending")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| s.sort_table(false, false))
                            .build(k),
                    )
                    .child(
                        Button::new("Sort numeric descending")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| s.sort_table(true, true))
                            .build(k),
                    );
                let indices = crate::table_filter::matching_row_indices(
                    &t.rows,
                    selected,
                    &state.table_filter_text.text,
                    if state.table_filter_exact {
                        crate::table_filter::FilterMode::Exact
                    } else {
                        crate::table_filter::FilterMode::Contains
                    },
                );
                if let Ok(indices) = indices {
                    let offset = state.table_offset.min(indices.len().saturating_sub(1));
                    if let Ok(window) =
                        crate::table_pagination::row_window(indices.len(), offset, 8)
                    {
                        body = body.child(p(
                            &format!(
                                "Showing {}–{} of {} matching rows",
                                if indices.is_empty() {
                                    0
                                } else {
                                    window.start + 1
                                },
                                window.end,
                                indices.len()
                            ),
                            k,
                        ));
                        body = body.child(
                            Button::new(if state.table_grid {
                                "Switch to row details"
                            } else {
                                "Switch to grid"
                            })
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut State| s.table_grid = !s.table_grid)
                            .build(k)
                            .key("table-grid-toggle"),
                        );
                        if state.table_grid {
                            let page = if handheld { 2 } else { 4 };
                            let start = state
                                .table_column_offset
                                .min((t.columns.len() - 1) / page * page);
                            let end = (start + page).min(t.columns.len());
                            body = body.child(p(
                                &format!(
                                    "Columns {}–{} of {} · click a cell to edit full text",
                                    start + 1,
                                    end,
                                    t.columns.len()
                                ),
                                k,
                            ));
                            let mut grid = col().w_full().gap(4.);
                            let mut header = row().w_full().gap(4.).child(p("#", k).w(30.));
                            for c in start..end {
                                let label = t.columns[c].chars().take(20).collect::<String>();
                                header = header.child(
                                    col()
                                        .grow(1.)
                                        .min_w(0.)
                                        .padding(5.)
                                        .fill(k.c.layer_02)
                                        .child(text(label).font(k.ty.small).wrap_anywhere()),
                                );
                            }
                            grid = grid.child(header);
                            for &i in &indices[window.start..window.end] {
                                let mut line = row()
                                    .w_full()
                                    .gap(4.)
                                    .center_y()
                                    .child(p(&(i + 1).to_string(), k).w(30.));
                                for c in start..end {
                                    let old = t.rows[i][c].clone();
                                    let preview = old.chars().take(22).collect::<String>();
                                    let label = if old.is_empty() {
                                        "—".into()
                                    } else if old.chars().count() > 22 {
                                        format!("{preview}…")
                                    } else {
                                        preview
                                    };
                                    line = line.child(
                                        Button::new(label)
                                            .variant(ButtonVariant::Outline)
                                            .on_press(move |s: &mut State| {
                                                s.edit_table_cell(i, c, &old)
                                            })
                                            .build(k)
                                            .key(format!("grid-cell-{i}-{c}"))
                                            .grow(1.)
                                            .min_w(0.),
                                    );
                                }
                                grid = grid.child(line.key(format!("grid-row-{i}")));
                            }
                            body = body.child(grid.key("native-data-grid"));
                            if start > 0 {
                                body = body.child(
                                    Button::new("Previous columns")
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| {
                                            s.table_column_offset = start.saturating_sub(page)
                                        })
                                        .build(k),
                                );
                            }
                            if end < t.columns.len() {
                                body = body.child(
                                    Button::new("Next columns")
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| s.table_column_offset = end)
                                        .build(k),
                                );
                            }
                        } else {
                            for &i in &indices[window.start..window.end] {
                                let r = &t.rows[i];
                                let mut entry = col()
                                    .gap(5.)
                                    .padding(10.)
                                    .radius(8.)
                                    .fill(k.c.layer_01)
                                    .child(sub(&format!("Row {}", i + 1), k));
                                for (c, (header, cell)) in t.columns.iter().zip(r).enumerate() {
                                    let old = cell.clone();
                                    entry = entry.child(p(header, k)).child(
                                        Button::new(format!(
                                            "{}: {}",
                                            crate::table_range::address(i, c),
                                            if cell.is_empty() { "(empty)" } else { cell }
                                        ))
                                        .variant(ButtonVariant::Outline)
                                        .on_press(move |s: &mut State| {
                                            s.edit_table_cell(i, c, &old)
                                        })
                                        .build(k)
                                        .key(format!("cell-{i}-{c}")),
                                    );
                                }
                                let expected = r.clone();
                                entry = entry.child(
                                    Button::new("Remove row from draft")
                                        .variant(ButtonVariant::Ghost)
                                        .on_press(move |s: &mut State| {
                                            s.remove_table_row(i, &expected)
                                        })
                                        .build(k)
                                        .key(format!("table-remove-row-{i}")),
                                );
                                body = body.child(entry.key(format!("table-row-{i}")));
                            }
                        }
                        if let Some(previous) = window.previous {
                            body = body.child(
                                Button::new("Previous rows")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| s.table_offset = previous)
                                    .build(k),
                            );
                        }
                        if let Some(next) = window.next {
                            body = body.child(
                                Button::new("Next rows")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| s.table_offset = next)
                                    .build(k),
                            );
                        }
                    }
                } else {
                    body = body.child(p("Invalid filter.", k));
                }
                if let Some((r, c, _)) = &state.table_cell {
                    body = body
                        .child(sub(&format!("Edit row {}, column {}", r + 1, c + 1), k))
                        .child(
                            TextInput::new(&state.table_cell_text)
                                .label("Cell text")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.table_cell_text)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(k)
                                .key("table-cell-text"),
                        )
                        .child(
                            Button::new("Apply cell edit")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::apply_table_cell)
                                .build(k)
                                .key("table-cell-apply"),
                        )
                        .child(
                            Button::new("Discard cell edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.table_cell = None)
                                .build(k),
                        );
                }
                let nums = t
                    .rows
                    .iter()
                    .map(|r| {
                        let v = r[selected].trim();
                        if v.is_empty() {
                            Ok(None)
                        } else {
                            v.parse::<f64>().map(Some)
                        }
                    })
                    .collect::<Result<Vec<_>, _>>();
                if let Ok(nums) = nums
                    && let Ok(summary) = crate::table_summary::summarize(&nums)
                {
                    body = body.child(sub("Numeric summary", k)).child(p(
                        &format!(
                            "{} present · {} missing · min {:?} · max {:?} · mean {:?}",
                            summary.count, summary.missing, summary.min, summary.max, summary.mean
                        ),
                        k,
                    ));
                }
                if t.columns.len() > 1
                    && let Ok(series) = crate::table_chart_series::to_series(
                        &t.rows,
                        if selected == 0 { 1 } else { 0 },
                        selected,
                    )
                {
                    let scale = series
                        .iter()
                        .filter_map(|v| v.value)
                        .map(f64::abs)
                        .fold(0.0, f64::max)
                        .max(1.0);
                    body = body.child(sub("Numeric series preview · magnitude bars", k));
                    for v in series.iter().take(25) {
                        let label = format!(
                            "{}: {}",
                            v.label,
                            v.value.map_or_else(|| "missing".into(), |x| x.to_string())
                        );
                        body = body.child(p(&label, k));
                        if let Some(x) = v.value {
                            body = body.child(
                                el().w(180.0 * (x.abs() / scale) as f32)
                                    .h(8.)
                                    .radius(4.)
                                    .fill(k.c.text_base),
                            );
                        }
                    }
                }
            }
            Err(e) => body = body.child(p(&e, k)),
        }
        return page_frame("workspace-table", body, k);
    }

    if !state.is_demo()
        || (state.artifact_title != "Garden planning notes"
            && state.artifact_title != "A weekend project brief")
    {
        return page_frame("workspace-artifact",col().gap(18.0)
            .child(row().w_full().center_y().child(h(&state.artifact_title,k).grow(1.0))
            .child(Button::new("Back to Spaces").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.open_section(Section::Spaces)).build(k).key("artifact-back").h(crate::theme::TOUCH_TARGET)))
            .child(col().w_full().padding(24.0).radius(16.0).fill(k.c.layer_01).gap(12.0)
                .child(sub("Your space is ready",k)).child(p("This is a local frontend preview. Documents and generated artifacts will be connected later.",k))),k);
    }
    if state.artifact_title == "A weekend project brief" {
        return page_frame("workspace-artifact",col().gap(18.0)
            .child(row().w_full().center_y().child(h(&state.artifact_title,k).grow(1.0))
            .child(Button::new("Back to Spaces").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.open_section(Section::Spaces)).build(k).key("artifact-back").h(crate::theme::TOUCH_TARGET)))
            .child(col().w_full().padding(24.0).radius(16.0).fill(k.c.layer_01).gap(12.0)
                .child(sub("Weekend project",k)).child(p("Define one outcome, gather materials, set aside two focused sessions, and review what you built.",k))),k);
    }
    let mut body = col()
        .gap(18.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(h(&state.artifact_title, k).grow(1.0))
                .child(
                    Button::new("Back to Spaces")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.open_section(Section::Spaces))
                        .build(k)
                        .key("artifact-back")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        )
        .child(
            col()
                .w_full()
                .padding(24.0)
                .gap(12.0)
                .radius(16.0)
                .fill(k.c.layer_01)
                .child(
                    text("GARDEN / WEEKEND PLAN")
                        .font(k.ty.small)
                        .color(accent(k)),
                )
                .child(h("A small garden, ready to begin.", k))
                .child(p(
                    "Two containers, a sunny corner, and a realistic care routine.",
                    k,
                ))
                .child(row().w_full().gap(8.0).children(
                    ["2 containers", "3 simple steps", "1 weekend"].map(|v| {
                        col()
                            .grow(1.0)
                            .padding(12.0)
                            .radius(10.0)
                            .fill(k.c.layer_02)
                            .child(sub(v, k))
                    }),
                )),
        );
    body = body.child(sub("Quick overview", k));
    for (title, description) in [
        (
            "1. Space",
            "Choose the sunniest spot and keep the walkway clear.",
        ),
        ("2. Plants", "Start with basil and leafy greens."),
        (
            "3. Care",
            "Check soil moisture and record how the plants grow.",
        ),
        (
            "4. Next steps",
            "Gather the materials and prepare the first planting.",
        ),
    ] {
        body = body.child(
            col()
                .w_full()
                .padding(15.0)
                .radius(12.0)
                .fill(k.c.layer_01)
                .gap(5.0)
                .child(sub(title, k))
                .child(p(description, k)),
        );
    }
    page_frame("workspace-artifact", body, k)
}

#[cfg(test)]
mod gap_goals_feed_tests {
    use super::{
        feed_empty_copy, feed_item_matches, feed_media_label, feed_source_notice,
        goal_category_hint, spaces_media_empty_copy,
    };

    #[test]
    fn feed_media_label_names_topic_and_demo() {
        assert_eq!(feed_media_label("Learning"), "Demo preview \u{b7} Learning");
    }

    #[test]
    fn spaces_media_empty_copy_is_honest_per_category() {
        assert!(spaces_media_empty_copy(2).1.contains("Library"));
        assert!(spaces_media_empty_copy(3).1.contains("not available yet"));
        assert!(spaces_media_empty_copy(4).1.contains("not available yet"));
        assert!(spaces_media_empty_copy(5).1.contains("does not browse"));
    }
    #[test]
    #[test]
    fn feed_item_matches_filters_topic_query_and_liked() {
        assert!(feed_item_matches(
            "Garden",
            "Plants",
            "Garden & home",
            None,
            "garden",
            false,
            false
        ));
        assert!(!feed_item_matches(
            "Garden",
            "Plants",
            "Garden & home",
            Some("Learning"),
            "",
            false,
            false
        ));
        assert!(!feed_item_matches(
            "Garden",
            "Plants",
            "Garden & home",
            None,
            "zzz",
            false,
            false
        ));
        assert!(!feed_item_matches(
            "Garden",
            "Plants",
            "Garden & home",
            None,
            "",
            true,
            false
        ));
        assert!(feed_item_matches(
            "Garden",
            "Plants",
            "Garden & home",
            None,
            "  ",
            true,
            true
        ));
    }
    #[test]
    fn feed_source_notice_never_claims_live() {
        assert!(feed_source_notice(true).contains("No live feed source"));
        assert!(feed_source_notice(false).contains("Connect a source"));
    }
    #[test]
    fn feed_empty_copy_gives_next_step_without_live_claim() {
        let copy = feed_empty_copy();
        assert!(copy.contains("Generate"));
        assert!(copy.contains("demo mode"));
    }

    #[test]
    fn goal_category_hints_cover_all_rows() {
        for i in 0..7 {
            assert!(!goal_category_hint(i).is_empty());
        }
        assert_eq!(goal_category_hint(99), goal_category_hint(6));
    }
}
