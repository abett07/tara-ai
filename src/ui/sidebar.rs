use crate::{
    app::{MobilePane, State},
    theme::ShellLayout,
    widgets::{self, icon_action},
    workspace::Section,
};
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextInput};

pub fn sidebar(state: &State, kit: &Kit, layout: &ShellLayout) -> El {
    let handheld = layout.handheld;
    let query = state.search.text.trim().to_lowercase();
    let mut history = col().w_full();
    let mut visible = Vec::new();
    for (index, chat) in state.conversations.iter().enumerate().rev() {
        if chat.bot_id != state.active_bot_id() || chat.archived {
            continue;
        }
        if !chat.title.to_lowercase().contains(&query)
            && !chat
                .messages
                .iter()
                .any(|m| m.body.to_lowercase().contains(&query))
        {
            continue;
        }
        if state.is_demo() && (chat.title == "Main chat" || chat.title == "Garden club") {
            continue;
        }
        visible.push(index);
    }
    for (is_side, section_label, section_key) in [
        (false, "Chats", "history-group-main"),
        (true, "Side chats", "history-group-side"),
    ] {
        let section_visible: Vec<usize> = visible
            .iter()
            .copied()
            .filter(|&i| state.conversations[i].parent_chat.is_some() == is_side)
            .collect();
        if section_visible.is_empty() {
            continue;
        }
        history = history.child(
            text(format!("{section_label} \u{b7} {}", section_visible.len()))
                .key(section_key)
                .role("heading")
                .font(rune::TextStyle::new(12.0, 600.0))
                .color(kit.c.text_muted)
                .px(10.0)
                .py(6.0),
        );
        let stamps: Vec<_> = section_visible
            .iter()
            .map(|&i| state.conversations[i].updated_at_ms)
            .collect();
        let groups = crate::ui::history_grouping::grouped_indices(
            &stamps,
            jiff::Timestamp::now().as_millisecond(),
            0,
        );
        for (group, positions) in groups {
        if !state.is_demo() {
            let label = if group == crate::ui::history_grouping::HistoryGroup::Undated {
                group.label().to_owned()
            } else {
                format!("{} (UTC)", group.label())
            };
            history = history.child(
                text(&label)
                    .font(rune::TextStyle::new(11.0, 400.0))
                    .color(kit.c.text_muted)
                    .px(10.0),
            );
        }
        for position in positions {
            let index = section_visible[position];
            let chat = &state.conversations[index];
            let owner = chat.bot_id;
            let chat_id = chat.id;
            history = history.child(
                row()
                    .key(format!("history-row-{chat_id}"))
                    .w_full()
                    .radius(crate::theme::RADIUS_MD)
                    .fill(if index == state.active {
                        kit.c.layer_01
                    } else {
                        kit.c.page
                    })
                    .a11y_selected(index == state.active)
                    .h(crate::theme::TOUCH_TARGET)
                    .center_y()
                    .gap(2.0)
                    .child(
                        Button::new(&chat.title)
                            .label_with({
                                let title = if chat.parent_chat.is_some() {
                                    format!("↳ {}", chat.title)
                                } else {
                                    chat.title.clone()
                                };
                                move |_, ink| {
                                    text(&title)
                                        .font(rune::TextStyle::new(13.0, 400.0))
                                        .color(ink)
                                        .truncate()
                                }
                            })
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut State| s.open_owned_chat(owner, chat_id))
                            .build(kit)
                            .key(format!("conversation-{index}"))
                            .h(crate::theme::TOUCH_TARGET)
                            .grow(1.0)
                            .min_w(0.0)
                            .justify_start(),
                    )
                    .child(
                        text(if !state.is_demo() {
                            ""
                        } else if index == state.active {
                            "12h"
                        } else {
                            "Nov 28"
                        })
                        .font(rune::TextStyle::new(11.0, 400.0))
                        .color(kit.c.text_muted),
                    )
                    .child(
                        icon_action(&widgets::MORE, "Conversation menu")
                            .on_press(move |s: &mut State| {
                                s.open_owned_chat(owner, chat_id);
                                if s.current().id != chat_id || s.active_bot_id() != owner {
                                    return;
                                }
                                if handheld {
                                    s.mobile_pane = MobilePane::History;
                                }
                                s.history_menu = !s.history_menu;
                            })
                            .build(kit)
                            .key(format!("conversation-menu-{index}"))
                            .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                    ),
            );
        }
        }
    }
    if visible.is_empty() {
        let query = state.search.text.trim();
        history = history.child(
            text(if query.is_empty() {
                "No conversations yet.".to_owned()
            } else {
                format!("No conversations match \u{201c}{query}\u{201d}.")
            })
            .key("history-empty")
            .role("status")
            .font(rune::TextStyle::new(13.0, 400.0))
            .color(kit.c.text_muted)
            .px(10.0)
            .wrap(),
        );
    }
    let heading = |label: &str| {
        text(label)
            .font(rune::TextStyle::new(14.0, 400.0))
            .color(kit.c.text_muted)
            .px(10.0)
    };
    let panel = col()
        .key("sidebar")
        .role("navigation")
        .label("Conversations")
        .h_full()
        .padding(12.0)
        .gap(8.0)
        .fill(kit.c.page)
        .child(
            row()
                .w_full()
                .gap(6.0)
                .center_y()
                .child(
                    TextInput::new(&state.search)
                        .label("Search conversations")
                        .placeholder("Search")
                        .leading_icon(kit.glyph.search)
                        .width(None)
                        .height(crate::theme::TOUCH_TARGET)
                        .on_edit(|s: &mut State| &mut s.search)
                        .build(kit)
                        .key("history-search")
                        .radius(20.0)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    icon_action(&widgets::MORE, "History menu")
                        .on_press(|s: &mut State| s.history_menu = !s.history_menu)
                        .build(kit)
                        .key("history-menu")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                ),
        );
    let panel = if layout.handheld {
        let mut tabs = col()
            .w_full()
            .gap(2.)
            .child(
                text(&state.profile.name)
                    .font(rune::TextStyle::new(20., 600.))
                    .color(kit.c.text_base)
                    .wrap(),
            )
            .child(heading("TABS"))
            .child(text("You can reorder with long press").font(rune::TextStyle::new(12.0,400.0)).color(kit.c.text_muted).px(10.0));
        for (label, glyph, section) in [
            ("Main chat", &widgets::CHAT, None),
            ("Feed", &widgets::NOTE, Some(Section::Feed)),
            ("Ideas", &widgets::BULB, Some(Section::Ideas)),
            ("Goals", &widgets::CHECK, Some(Section::Goals)),
            ("Library", &widgets::SHAPES, Some(Section::Library)),
        ] {
            tabs = tabs.child(
                Button::new(label)
                    .label_with(move |style, ink| {
                        row()
                            .center_y()
                            .gap(9.)
                            .child(rune::icon(glyph, 17.).color(ink))
                            .child(text(label).font(style).color(ink))
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| match section {
                        Some(Section::Library) => s.open_library(),
                        Some(section) => s.open_section(section),
                        None => s.show_chat(),
                    })
                    .build(kit)
                    .key(format!("drawer-{}", label.to_lowercase().replace(' ', "-")))
                    .w_full()
                    .h(crate::theme::TOUCH_TARGET)
                    .radius(14.0)
                    .fill(if state.section == section { kit.c.page } else { kit.c.layer_01 })
                    .justify_start(),
            );
        }
        tabs = tabs.child(heading("MORE"));
        for (label, glyph, section) in [
            ("Connectors", &widgets::SHAPES, Section::Connectors),
            ("Spaces", &widgets::FOLDER, Section::Spaces),
            ("Create a space", &widgets::PLUS, Section::Spaces),
        ] {
            tabs = tabs.child(
                Button::new(label)
                    .label_with(move |style, ink| {
                        row()
                            .center_y()
                            .gap(9.)
                            .child(rune::icon(glyph, 17.).color(ink))
                            .child(text(label).font(style).color(ink))
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        if section == Section::Connectors {
                            s.open_connectors()
                        } else {
                            s.open_section(section)
                        }
                    })
                    .build(kit)
                    .key(format!("drawer-{}", label.to_lowercase().replace(' ', "-")))
                    .w_full()
                    .h(crate::theme::TOUCH_TARGET)
                    .justify_start(),
            );
        }
        panel.child(tabs)
    } else {
        panel
    };
    let panel = if state.is_demo() && !layout.handheld {
        panel
            .child(
                Button::new("Main chat")
                    .label_with(|style, ink| {
                        row()
                            .w_full()
                            .center_y()
                            .child(text("Main chat").font(style).color(ink).grow(1.0))
                            .child(
                                text("12h")
                                    .font(rune::TextStyle::new(11.0, 400.0))
                                    .color(ink),
                            )
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.open_named_chat("Main chat"))
                    .build(kit)
                    .key("main-chat")
                    .w_full()
                    .h(crate::theme::TOUCH_TARGET)
                    .radius(14.0)
                    .justify_start()
                    .fill(kit.c.layer_01),
            )
            .child(heading("Channels"))
            .child(
                Button::new("Garden club")
                    .label_with(|style, ink| {
                        row()
                            .w_full()
                            .center_y()
                            .gap(10.0)
                            .child(rune::icon(&widgets::CHAT, 16.0).color(ink))
                            .child(text("Garden club").font(style).color(ink).grow(1.0))
                            .child(
                                el().size(7.0, 7.0)
                                    .radius(4.0)
                                    .fill(rune::color::hex("#0075e9").unwrap()),
                            )
                            .child(
                                text("Sun")
                                    .font(rune::TextStyle::new(11.0, 400.0))
                                    .color(ink),
                            )
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut State| s.open_named_chat("Garden club"))
                    .build(kit)
                    .key("channel-garden")
                    .w_full()
                    .h(crate::theme::TOUCH_TARGET)
                    .justify_start(),
            )
    } else {
        panel
    };
    let owner = state.active_bot_id();
    let parent = state.current().id;
    // Grouped sections below carry their own Chats/Side-chats counts.
    let panel = panel
        .child(
            row()
                .w_full()
                .center_y()
                .child(heading("Conversations").grow(1.0))
                .child(
                    Button::new("Link")
                        .help("Start linked side chat")
                        .variant(ButtonVariant::Ghost)
                        .disabled(state.busy() || state.section.is_some())
                        .on_press(move |s: &mut State| s.start_side_chat(owner, parent))
                        .build(kit)
                        .key("new-linked-side-chat")
                        .h(crate::theme::TOUCH_TARGET),
                )
                .child(
                    icon_action(&widgets::PLUS, "New conversation")
                        .on_press(State::new_conversation)
                        .build(kit)
                        .key("new-chat")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                ),
        )
        .child(
            col()
                .key("history-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(history)
                .scroll_bar(kit),
        );
    let panel = if layout.handheld {
        panel.child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    icon_action(&widgets::SUN, "Settings")
                        .on_press(State::open_settings)
                        .build(kit)
                        .key("drawer-settings")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                        .radius(22.0)
                        .fill(kit.c.layer_01),
                )
                .child(
                    Button::new("Search")
                        .label_with(|style, ink| {
                            row().center_y().gap(8.0)
                                .child(rune::icon(&widgets::SEARCH, 15.0).color(ink))
                                .child(text("Search").font(style).color(ink))
                        })
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.open_section(Section::Search))
                        .build(kit)
                        .key("drawer-search")
                        .grow(1.0)
                        .h(crate::theme::TOUCH_TARGET)
                        .radius(22.0)
                        .fill(kit.c.layer_01)
                        .justify_start(),
                )
                .child(
                    icon_action(&widgets::PENCIL, "New conversation")
                        .on_press(State::new_conversation)
                        .build(kit)
                        .key("drawer-compose")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                        .radius(22.0)
                        .fill(kit.c.layer_01),
                ),
        )
    } else {
        panel
    };
    let panel = if state.history_menu {
        panel.child(
            col()
                .pin(Some(12.0), Some(52.0), Some(12.0), None)
                .padding(8.0)
                .radius(12.0)
                .fill(kit.c.bg_base)
                .border(1.0, kit.c.border_base)
                .shadow(4.0, 16.0, kit.c.border_base)
                .child(
                    Button::new("Rename conversation")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| {
                            s.history_menu = false;
                            s.start_rename();
                        })
                        .build(kit)
                        .key("rename-chat"),
                )
                .child(
                    Button::new("Archive conversation")
                        .variant(ButtonVariant::Ghost)
                        .disabled(state.busy())
                        .on_press(State::archive_current)
                        .build(kit)
                        .key("archive-chat"),
                )
                .child(
                    Button::new("Delete conversation")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| {
                            s.history_menu = false;
                            s.request_delete();
                        })
                        .build(kit)
                        .key("delete-chat"),
                ),
        )
    } else {
        panel
    };
    if layout.handheld {
        panel.w_full().grow(1.0).min_h(0.0)
    } else {
        panel.w(layout.sidebar_width)
    }
}

pub fn rail(state: &State, kit: &Kit, layout: &ShellLayout) -> El {
    let mobile = layout.handheld;
    let chats = icon_action(&widgets::CHAT, "Conversations")
        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
            s.local_routines.clear_replacement();
            if s.section.take().is_some() {
                s.mobile_pane = MobilePane::Chat;
                return;
            }
            if mobile {
                if s.mobile_pane == MobilePane::History {
                    s.dismiss_mobile_history(tx);
                } else {
                    s.open_mobile_history("show-chats", tx);
                }
            } else {
                s.show_history = !s.show_history;
            }
        })
        .build(kit)
        .key("show-chats")
        .size(44.0, 44.0)
        .radius(22.0)
        .fill(if state.section.is_none() {
            kit.c.layer_01
        } else {
            kit.c.page
        })
        .child(
            el().size(7.0, 7.0)
                .radius(4.0)
                .fill(kit.c.bg_accent)
                .absolute(30.0, 1.0),
        );
    let activity = icon_action(&widgets::NOTE, "Activity")
        .on_press(move |s: &mut State| {
            s.local_routines.clear_replacement();
            s.schedule_lifecycle = Default::default();
            s.section = None;
            if mobile {
                s.mobile_pane = if s.mobile_pane == MobilePane::Activity {
                    MobilePane::Chat
                } else {
                    MobilePane::Activity
                };
            } else {
                s.show_activity = !s.show_activity;
            }
        })
        .build(kit)
        .key("show-activity")
        .size(44.0, 44.0);
    let settings = icon_action(&widgets::SUN, "Settings and provider")
        .on_press(State::open_settings)
        .build(kit)
        .key("settings")
        .size(44.0, 44.0);
    let menu = icon_action(&widgets::MENU, "Application menu")
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.dialog = crate::app::Dialog::AppMenu;
            tx.focus_when_shown("menu-bots", true);
        })
        .build(kit)
        .key("app-menu")
        .size(44.0, 44.0);
    let new = icon_action(&widgets::PLUS, "New chat")
        .on_press(State::new_conversation)
        .build(kit)
        .key("quick-new")
        .size(44.0, 44.0);
    if mobile {
        row()
            .key("mobile-nav")
            .role("navigation")
            .label("Workspace")
            .w_full()
            .h(52.0)
            .px(12.0)
            .center_y()
            .justify_between()
            .fill(kit.c.page)
            .child(chats)
            .child(
                icon_action(&widgets::NOTE, "Feed")
                    .on_press(|s: &mut State| s.open_section(Section::Feed))
                    .build(kit)
                    .key("feed")
                    .size(44.0, 44.0)
                    .radius(22.0)
                    .fill(if state.section == Some(Section::Feed) {
                        kit.c.layer_01
                    } else {
                        kit.c.page
                    }),
            )
            .child(
                icon_action(&widgets::BULB, "Ideas")
                    .on_press(|s: &mut State| s.open_section(Section::Ideas))
                    .build(kit)
                    .key("ideas")
                    .size(44.0, 44.0)
                    .radius(22.0)
                    .fill(if state.section == Some(Section::Ideas) {
                        kit.c.layer_01
                    } else {
                        kit.c.page
                    }),
            )
            .child(
                icon_action(&widgets::CHECK, "Goals")
                    .on_press(|s: &mut State| s.open_section(Section::Goals))
                    .build(kit)
                    .key("goals")
                    .size(44.0, 44.0)
                    .radius(22.0)
                    .fill(if state.section == Some(Section::Goals) {
                        kit.c.layer_01
                    } else {
                        kit.c.page
                    }),
            )
            .child(
                icon_action(&widgets::SHAPES, "Library")
                    .on_press(State::open_library)
                    .build(kit)
                    .key("library")
                    .size(44., 44.)
                    .radius(22.)
                    .fill(if state.section == Some(Section::Library) {
                        kit.c.layer_01
                    } else {
                        kit.c.page
                    }),
            )
    } else {
        col()
            .key("desktop-rail")
            .role("navigation")
            .label("Workspace")
            .w(layout.rail_width)
            .h_full()
            .items_center()
            .py(12.0)
            .fill(kit.c.page)
            .child(
                el().size(44.0, 44.0)
                    .center()
                    .key("rail-avatar")
                    .role("button")
                    .label("Edit profile")
                    .cursor(rune::Cursor::Pointer)
                    .on_press(State::open_profile)
                    .child(widgets::profile_avatar(state, 42.0, kit)),
            )
            .child(
                icon_action(&widgets::SHAPES, "Bots")
                    .on_press(State::open_bots)
                    .build(kit)
                    .key("bots")
                    .size(44.0, 44.0),
            )
            .child(col().grow(0.85))
            .child(
                col()
                    .gap(12.0)
                    .items_center()
                    .child(chats)
                    .child(
                        icon_action(kit.glyph.search, "Global search")
                            .on_press(|s: &mut State| s.open_section(Section::Search))
                            .build(kit)
                            .key("global-search")
                            .size(44.0, 44.0),
                    )
                    .child(
                        icon_action(&widgets::NOTE, "Feed")
                            .on_press(|s: &mut State| s.open_section(Section::Feed))
                            .build(kit)
                            .key("feed")
                            .size(44.0, 44.0)
                            .radius(22.0)
                            .fill(if state.section == Some(Section::Feed) {
                                kit.c.layer_01
                            } else {
                                kit.c.page
                            }),
                    )
                    .child(
                        icon_action(&widgets::BULB, "Ideas")
                            .on_press(|s: &mut State| s.open_section(Section::Ideas))
                            .build(kit)
                            .key("ideas")
                            .size(44.0, 44.0)
                            .radius(22.0)
                            .fill(if state.section == Some(Section::Ideas) {
                                kit.c.layer_01
                            } else {
                                kit.c.page
                            }),
                    )
                    .child(
                        icon_action(&widgets::CHECK, "Goals")
                            .on_press(|s: &mut State| s.open_section(Section::Goals))
                            .build(kit)
                            .key("goals")
                            .size(44.0, 44.0)
                            .radius(22.0)
                            .fill(if state.section == Some(Section::Goals) {
                                kit.c.layer_01
                            } else {
                                kit.c.page
                            }),
                    )
                    .child(
                        icon_action(&widgets::SHAPES, "Spaces")
                            .on_press(|s: &mut State| s.open_section(Section::Spaces))
                            .build(kit)
                            .key("spaces")
                            .size(44.0, 44.0)
                            .radius(22.0)
                            .fill(if state.section == Some(Section::Spaces) {
                                kit.c.layer_01
                            } else {
                                kit.c.page
                            }),
                    )
                    .child(el().w(28.0).h(1.0).fill(kit.c.border_base))
                    .child(
                        icon_action(&widgets::FOLDER, "Open saved collections")
                            .on_press(|s: &mut State| s.open_section(Section::Collections))
                            .build(kit)
                            .key("collections")
                            .size(44.0, 44.0),
                    )
                    .child(settings)
                    .child(new),
            )
            .child(col().grow(1.0))
            .child(activity)
            .child(menu)
    }
}
