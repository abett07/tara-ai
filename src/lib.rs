#![forbid(unsafe_code)]

mod app;
mod profile;
mod services;
mod storage;
pub mod theme;
mod ui;
mod view;
pub mod widgets;
mod workspace;

use app::State;
use rune::AppSpec;

pub fn run() {
    rune::run(AppSpec {
        setup: Some(State::setup),
        poll: Some(State::poll),
        on_key: Some(State::on_key),
        min_size: Some(theme::MIN_WINDOW_SIZE),
        scenes: &[
            ("empty", |state: &mut State| state.new_conversation()),
            ("feed", |s: &mut State| {
                s.open_section(workspace::Section::Feed)
            }),
            ("ideas", |s: &mut State| {
                s.open_section(workspace::Section::Ideas)
            }),
            ("goals", |s: &mut State| {
                s.open_section(workspace::Section::Goals)
            }),
            ("spaces", |s: &mut State| {
                s.open_section(workspace::Section::Spaces)
            }),
            ("artifact", |s: &mut State| {
                s.open_section(workspace::Section::Artifact)
            }),
            ("profile", |s: &mut State| {
                s.mobile_pane = app::MobilePane::Activity;
                s.show_activity = true;
            }),
            ("bots", |s: &mut State| s.open_bots()),
            ("bot-details", |s: &mut State| s.bot_details()),
            ("bot-computer", |s: &mut State| {
                s.dialog = app::Dialog::BotComputer
            }),
            ("shortcuts", |s: &mut State| s.open_shortcuts()),
            ("avatar-menu", |s: &mut State| s.open_profile()),
            ("avatar-studio", |s: &mut State| s.open_avatar_studio()),
            ("settings", |s: &mut State| s.open_settings()),
            ("shortcuts", |s: &mut State| s.open_shortcuts()),
            ("edit-name", |s: &mut State| {
                s.open_profile();
                s.edit_profile();
            }),
            ("reply", |s: &mut State| s.reply_to_message(3)),
            ("message-menu", |s: &mut State| s.open_message_actions(3)),
            ("inbox", |s: &mut State| {
                s.mobile_pane = app::MobilePane::Activity;
                s.activity_tab = 3;
            }),
            ("history", |s: &mut State| {
                s.mobile_pane = app::MobilePane::History;
            }),
        ],
        ..AppSpec::new("Stillroom", theme::WINDOW_SIZE, State::start, view::view)
    });
}
