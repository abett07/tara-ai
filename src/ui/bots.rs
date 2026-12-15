use crate::{
    app::{Dialog, State},
    widgets::{self, icon_action},
};
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextArea, TextInput};
fn h(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(24.0, 600.0))
        .color(k.c.text_base)
        .wrap()
}
fn p(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(14.0, 400.0).lh(20.0))
        .color(k.c.text_muted)
        .wrap()
}
fn title(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(16.0, 550.0))
        .color(k.c.text_base)
        .wrap()
}
fn header(name: &str, k: &Kit) -> El {
    row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            icon_action(k.glyph.close, "Back")
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    let computer = s.dialog == Dialog::BotComputer;
                    s.close_dialog();
                    if computer {
                        tx.focus_when_shown(
                            if s.computer_from_activity_tab {
                                "activity-tab-4"
                            } else {
                                "bot-computer-card"
                            },
                            true,
                        );
                    }
                })
                .build(k)
                .key("bot-back")
                .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                .radius(22.0)
                .fill(k.c.layer_01),
        )
        .child(h(name, k).grow(1.0))
}
fn frame(key: &str, body: El, k: &Kit) -> El {
    col()
        .key(key)
        .w_full()
        .h_full()
        .fill(k.c.page)
        .items_center()
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(640.0)
                .padding(20.0)
                .gap(18.0)
                .child(body),
        )
        .scroll_bar(k)
}
fn avatar(profile: &crate::profile::Profile, size: f32) -> El {
    let pixels = profile
        .pixels
        .as_ref()
        .unwrap_or_else(|| crate::profile::default_avatar());
    el().size(size, size)
        .pixels_fit(pixels, rune::SurfaceFit::Fit)
        .radius(size / 2.0)
        .a11y_hidden()
}
fn pill(label: &str, k: &Kit) -> El {
    el().radius(18.0)
        .px(11.0)
        .py(7.0)
        .fill(k.c.layer_02)
        .child(p(label, k))
}
pub fn directory(s: &State, k: &Kit) -> El {
    let mut body = col()
        .gap(17.0)
        .child(
            header("Bots", k).child(
                icon_action(&widgets::PLUS, "Create a bot")
                    .on_press(State::start_bot)
                    .build(k)
                    .key("create-bot")
                    .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                    .radius(22.0)
                    .fill(k.c.layer_01),
            ),
        )
        .child(
            TextInput::new(&s.bot_search)
                .label("Search bots")
                .placeholder("Search bots")
                .width(None)
                .leading_icon(k.glyph.search)
                .on_edit(|s: &mut State| &mut s.bot_search)
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key("bot-search")
                .h(crate::theme::TOUCH_TARGET),
        );
    body = body.child(
        Button::new("Discover specialist agents")
            .variant(ButtonVariant::Submit)
            .on_press(State::open_marketplace)
            .build(k)
            .key("open-marketplace")
            .w_full()
            .h(44.0)
            .radius(22.0),
    );
    body = body.child(
        Button::new("Agent Builder")
            .on_press(State::open_agent_builder)
            .build(k)
            .key("agent-builder-open")
            .w_full()
            .h(44.0),
    );
    body=body.child(Button::new(if s.show_hidden_bots {"Show visible agents"} else {"Show hidden agents"})
        .variant(ButtonVariant::Outline).on_press(|s:&mut State|s.show_hidden_bots=!s.show_hidden_bots)
        .build(k).key("bot-hidden-filter").h(crate::theme::TOUCH_TARGET))
        .child(p("Hiding only removes an agent from the default directory. Histories, routines and existing permissions are unchanged. Switch agents before hiding the current one.",k));
    body = body.child(
        Button::new("Group discussions")
            .disabled(!s.live_allowed() || s.current().archived)
            .on_press(State::open_group_discussions)
            .build(k)
            .key("group-discussions-open")
            .h(crate::theme::TOUCH_TARGET),
    );
    let query = s.bot_search.text.trim().to_lowercase();
    if query.is_empty() {
        body = body.child(
            col()
                .w_full()
                .items_center()
                .gap(7.0)
                .padding(16.0)
                .child(widgets::profile_avatar(s, 100.0, k))
                .child(h(&s.profile.name, k))
                .child(p(
                    &format!(
                        "Agent #{} · conversation #{}",
                        s.active_bot_id(),
                        s.current().id
                    ),
                    k,
                ))
                .child(pill("Current bot", k)),
        );
    }
    for bot in s.bots.iter().filter(|b| {
        b.hidden == s.show_hidden_bots
            && (b.profile.name.to_lowercase().contains(&query)
                || b.instructions.to_lowercase().contains(&query))
    }) {
        let id = bot.id;
        let last = s
            .conversations
            .iter()
            .rev()
            .filter(|c| c.bot_id == id && !c.archived)
            .find_map(|c| c.messages.last())
            .map(|m| m.body.split_whitespace().collect::<Vec<_>>().join(" "))
            .unwrap_or_else(|| {
                if bot.instructions.is_empty() {
                    "Start a conversation".into()
                } else {
                    bot.instructions.clone()
                }
            });
        body = body.child(
            row()
                .key(format!("bot-{id}"))
                .role("button")
                .label(&bot.profile.name)
                .w_full()
                .center_y()
                .gap(13.0)
                .padding(12.0)
                .radius(16.0)
                .on_press(move |s: &mut State| s.choose_bot(id))
                .child(avatar(&bot.profile, 54.0))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(5.0)
                        .child(title(&bot.profile.name, k))
                        .child(text(last).font(k.ty.ui).color(k.c.text_muted).truncate()),
                )
                .child(if id == s.active_bot_id() {
                    el().size(8.0, 8.0).radius(4.0).fill(k.c.bg_accent)
                } else {
                    icon(k.glyph.caret_right, 16.0).color(k.c.text_muted)
                }),
        );
        if id != s.active_bot_id() {
            let hidden = bot.hidden;
            body = body.child(
                Button::new(if hidden { "Unhide agent" } else { "Hide agent" })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.set_bot_hidden(id, hidden))
                    .build(k)
                    .key(format!("bot-visibility-{id}")),
            );
        }
    }
    frame("bot-directory", body, k)
}
pub fn create(s: &State, k: &Kit) -> El {
    let editing = s.dialog == Dialog::EditBot;
    frame("bot-create",col().gap(16.0).child(p(s.settings_error.as_deref().unwrap_or(""),k))
        .child(header(if editing{"Edit bot"}else{"Create a bot"},k))
        .child(col().w_full().items_center().gap(8.0).padding(18.0).child(avatar(&s.profile,85.0)).child(p("Give your new companion a purpose.",k)))
        .child(title("Name",k))
        .child(TextInput::new(&s.bot_name).label("Bot name").placeholder("e.g. Research assistant").width(None).height(46.0).on_edit(|s:&mut State|&mut s.bot_name).build(k).key("bot-name"))
        .child(title("Instructions",k))
        .child(TextInput::new(&s.bot_instructions).label("Bot instructions").placeholder("What should this bot help with?").width(None).height(48.0).on_edit(|s:&mut State|&mut s.bot_instructions).build(k).key("bot-instructions"))
        .child(p("Each bot has its own profile and chat history. Instructions are saved locally; autonomous execution is not connected.",k))
        .child(Button::new(if editing{"Save changes"}else{"Create bot"}).variant(ButtonVariant::Submit).disabled(s.bot_name.text.trim().is_empty()).on_press(move |s:&mut State|if editing{s.save_bot_edit()}else{s.create_bot()}).build(k).key("save-bot").w_full().h(46.0).radius(24.0)),k)
}
pub fn details(s: &State, k: &Kit) -> El {
    let bot = s.bots.iter().find(|b| b.id == s.active_bot_id());
    let notified = bot.is_some_and(|b| b.notifications);
    let routine = bot.map(|b| b.routine.as_str()).unwrap_or("");
    let mut body = col()
        .child(
            Button::new("Soul and personality")
                .on_press(State::open_soul)
                .build(k)
                .key("bot-soul")
                .h(crate::theme::TOUCH_TARGET),
        )
        .child(
            Button::new("Memories")
                .on_press(State::open_memories)
                .build(k)
                .key("bot-memory")
                .h(crate::theme::TOUCH_TARGET),
        )
        .gap(19.0)
        .child(
            header("Bot", k).child(
                icon_action(&widgets::MORE, "Bot settings")
                    .on_press(State::open_profile)
                    .build(k)
                    .key("bot-more")
                    .size(44.0, 44.0),
            ),
        )
        .child(
            col()
                .w_full()
                .items_center()
                .gap(12.0)
                .py(15.0)
                .child(widgets::profile_avatar(s, 126.0, k))
                .child(h(&s.profile.name, k))
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            Button::new("Edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(State::edit_bot)
                                .build(k)
                                .key("bot-edit")
                                .h(44.0)
                                .radius(20.0)
                                .fill(k.c.layer_01),
                        )
                        .child(
                            Button::new("Open chat")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::open_bot_chat)
                                .build(k)
                                .key("bot-chat")
                                .h(44.0)
                                .radius(20.0),
                        ),
                ),
        )
        .child(
            row().justify_center().gap(6.0).children(
                ["Activity", "Library"]
                    .into_iter()
                    .enumerate()
                    .map(|(i, label)| {
                        Button::new(label)
                            .variant(ButtonVariant::Ghost)
                            .pressed(s.bot_library == (i == 1))
                            .on_press(move |s: &mut State| s.bot_library = i == 1)
                            .build(k)
                            .key(format!("bot-tab-{i}"))
                            .radius(20.0)
                            .h(44.0)
                            .fill(if s.bot_library == (i == 1) {
                                k.c.layer_01
                            } else {
                                k.c.page
                            })
                    }),
            ),
        );
    if s.bot_library {
        body = body.child(
            col()
                .gap(10.0)
                .child(title("Library", k))
                .child(p("Conversations for this bot", k)),
        );
        for (i, c) in s
            .conversations
            .iter()
            .enumerate()
            .rev()
            .filter(|(_, c)| c.bot_id == s.active_bot_id() && !c.archived)
        {
            body = body.child(
                Button::new(&c.title)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| {
                        s.open_conversation(i);
                        s.open_bot_chat();
                    })
                    .build(k)
                    .key(format!("bot-library-{i}"))
                    .w_full()
                    .h(44.0)
                    .justify_start()
                    .radius(14.0)
                    .fill(k.c.layer_01),
            );
        }
    } else {
        body = body.child(computer_card(k)).child(
            row()
                .w_full()
                .center_y()
                .child(title("Suggested", k).grow(1.0))
                .child(
                    Button::new(if s.bot_suggestions { "Hide" } else { "Show" })
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.bot_suggestions = !s.bot_suggestions)
                        .build(k)
                        .key("bot-suggestions")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        );
        if s.bot_suggestions {
            body = body.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.0)
                    .padding(16.0)
                    .radius(24.0)
                    .fill(k.c.layer_01)
                    .on_press(State::start_bot_routine)
                    .key("bot-routine")
                    .role("button")
                    .child(icon(&widgets::LIST, 23.0).color(k.c.icon_muted))
                    .child(
                        title(
                            if routine.is_empty() {
                                "Create a routine"
                            } else {
                                routine
                            },
                            k,
                        )
                        .grow(1.0),
                    )
                    .child(icon(k.glyph.caret_right, 18.0).color(k.c.icon_muted)),
            );
        }
        body = body
            .child(
                row()
                    .w_full()
                    .center_y()
                    .gap(12.0)
                    .padding(16.0)
                    .radius(24.0)
                    .fill(k.c.layer_01)
                    .child(title("Notifications", k).grow(1.0))
                    .child(
                        el().size(54.0, crate::theme::TOUCH_TARGET)
                            .radius(22.0)
                            .fill(if notified {
                                k.c.bg_accent
                            } else {
                                k.c.layer_02
                            })
                            .role("button")
                            .label(if notified {
                                "Disable notifications"
                            } else {
                                "Enable notifications"
                            })
                            .on_press(State::bot_notifications)
                            .key("bot-notifications")
                            .child(
                                el().size(22.0, 22.0)
                                    .radius(11.0)
                                    .fill(rune::Color::WHITE)
                                    .absolute(if notified { 28.0 } else { 4.0 }, 11.0),
                            ),
                    ),
            )
            .child(p(
                "Notification preference is stored locally. No delivery service is connected.",
                k,
            ));
    }
    let owner = s.active_bot_id();
    let chat = s.current().id;
    let mut orbit=col().w_full().gap(8.).padding(14.).radius(12.).fill(k.c.layer_01)
        .child(title("Orbit · selected agent actions",k))
        .child(p("Prepare a message, clarification, local note or one-time scheduled note for this conversation. Nothing runs until the exact chat draft is submitted and any required approval is granted.",k));
    if s.orbit_action.scope == Some((owner, chat)) {
        orbit = orbit.child(
            TextInput::new(&s.orbit_action.text)
                .label("Action text")
                .width(None)
                .on_edit(|s: &mut State| &mut s.orbit_action.text)
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key("orbit-action-text"),
        );
        for (key, label, kind) in [
            (
                "orbit-message",
                "Prepare message",
                crate::agent_orbit::Action::Message,
            ),
            (
                "orbit-clarification",
                "Prepare clarification",
                crate::agent_orbit::Action::Clarification,
            ),
            (
                "orbit-note",
                "Prepare reviewed local note",
                crate::agent_orbit::Action::LocalNote,
            ),
            (
                "orbit-schedule",
                "Prepare note in 60 seconds",
                crate::agent_orbit::Action::ScheduledNote,
            ),
        ] {
            orbit = orbit.child(
                Button::new(label)
                    .variant(ButtonVariant::Outline)
                    .press_on_return(true)
                    .disabled(
                        !s.live_allowed()
                            || s.current().archived
                            || s.dispatch_is_paused()
                            || s.busy(),
                    )
                    .on_press(move |s: &mut State| s.stage_orbit_action(owner, chat, kind))
                    .build(k)
                    .key(key),
            );
        }
        if let Some(notice) = s.orbit_action.notice {
            orbit = orbit.child(p(notice, k));
        }
    } else {
        orbit = orbit.child(
            Button::new("Prepare Orbit action")
                .variant(ButtonVariant::Outline)
                .press_on_return(true)
                .disabled(!s.live_allowed() || s.current().archived)
                .on_press(State::open_orbit_actions)
                .build(k)
                .key("orbit-actions-open"),
        );
    }
    body = body.child(orbit.key("orbit-actions"));
    frame("bot-details", body, k)
}
pub fn computer_card(k: &Kit) -> El {
    row()
        .w_full()
        .center_y()
        .gap(12.0)
        .padding(14.0)
        .radius(22.0)
        .fill(k.c.layer_01)
        .key("bot-computer-card")
        .role("button")
        .label("Bot's computer")
        .focusable(true)
        .tab_always(true)
        .press_on_return()
        .on_press(|s: &mut State, tx: &mut rune::Tx| {
            s.open_computer();
            tx.focus_when_shown("bot-back", true);
        })
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(title("Bot’s computer", k))
                .child(p("Shared fixture desktop · manual handoff", k)),
        )
        .child(
            el().size(72.0, 45.0)
                .radius(12.0)
                .fill(k.c.layer_02)
                .center()
                .child(icon(&widgets::SHAPES, 25.0).color(k.c.icon_muted)),
        )
}
/// Honest permission row: disabled, labelled, fail-closed. Grants nothing.
fn perm_row(label: &str, detail: &str, value: &str, k: &Kit) -> El {
    let (name, detail, value) = (label.to_owned(), detail.to_owned(), value.to_owned());
    let muted = k.c.text_muted;
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .disabled(true)
        .label_with(move |style, ink| {
            row()
                .w_full()
                .center_y()
                .gap(11.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(&name).font(style).color(ink).wrap())
                        .child(
                            text(&detail)
                                .font(TextStyle::new(12.5, 400.0))
                                .color(muted)
                                .wrap(),
                        ),
                )
                .child(text(&value).font(TextStyle::new(12.5, 500.0)).color(muted))
        })
        .build(k)
        .w_full()
        .h(crate::theme::SETTINGS_ROW)
        .justify_start()
}
fn perm_toggle(label: &str, detail_text: &str, key: &str, notice: &str, k: &Kit) -> El {
    let notice = notice.to_owned();
    Button::new(format!("{label} — Off"))
        .variant(ButtonVariant::Outline)
        .pressed(false)
        .press_on_return(true)
        .on_press(move |s: &mut State| s.browser_perm_notice = Some(notice.clone()))
        .build(k)
        .key(key.to_owned())
        .h(crate::theme::TOUCH_TARGET)
        .w_full()
        .justify_start()
        .label(format!("{label}. {detail_text}. Currently off."))
}
fn browser_permissions(s: &State, k: &Kit) -> El {
    col()
        .w_full()
        .gap(8.)
        .key("browser-permissions")
        .child(title("Permissions", k))
        .child(p("Connector defaults", k))
        .child(col().w_full().padding(8.).gap(2.).radius(20.).fill(k.c.layer_01)
            .child(perm_row("Ask for some actions", "Before actions that may share your information or make important changes.", "Selected", k).key("perm-connector-default-some"))
            .child(perm_row("Always ask", "Before any action.", "Not selected", k).key("perm-connector-default-always")))
        .child(p("Web access defaults", k))
        .child(col().w_full().padding(8.).gap(2.).radius(20.).fill(k.c.layer_01)
            .child(perm_row("Ask for some actions", "When your information may be shared or the website is unfamiliar.", "Selected", k).key("perm-web-default-some"))
            .child(perm_row("Always ask", "Ask before accessing any website.", "Not selected", k).key("perm-web-default-always")))
        .child(p("Manage permissions", k))
        .child(Button::new("Connectors").variant(ButtonVariant::Outline).press_on_return(true).on_press(State::open_connectors).build(k).key("perm-manage-connectors").h(crate::theme::TOUCH_TARGET).w_full().justify_start())
        .child(Button::new("Spaces and scheduled tasks").variant(ButtonVariant::Outline).press_on_return(true).on_press(State::open_connectors).build(k).key("perm-manage-spaces-scheduled").h(crate::theme::TOUCH_TARGET).w_full().justify_start())
        .child(title("Browser permissions", k))
        .child(p(
            "Default deny. Nothing below grants browser, network, or account authority.",
            k,
        ))
        .child(
            col()
                .w_full()
                .padding(8.)
                .gap(2.)
                .radius(20.)
                .fill(k.c.layer_01)
                .child(
                    perm_row(
                        "Browser extension",
                        "Not installed. Isolated native browser only; no store install.",
                        "Unavailable",
                        k,
                    )
                    .key("browser-extension"),
                )
                .child(
                    perm_row(
                        "Agent sidebar (extension)",
                        "Preview only. No extension sidebar is installed or connected.",
                        "Unavailable",
                        k,
                    )
                    .key("browser-extension-sidebar"),
                )
                .child(
                    perm_row(
                        "Extension approvals",
                        "Approvals stay in Activity. The extension cannot approve actions.",
                        "In-app only",
                        k,
                    )
                    .key("browser-extension-approvals"),
                )
                .child(
                    perm_row(
                        "Read pages",
                        "Exact-origin review required before any read.",
                        "Ask · default deny",
                        k,
                    )
                    .key("browser-perm-read"),
                )
                .child(
                    perm_row(
                        "Write or act on pages",
                        "Reviewed action required; no standing write grant.",
                        "Ask · default deny",
                        k,
                    )
                    .key("browser-perm-write"),
                )
                .child(
                    perm_row(
                        "Background sync",
                        "No background browser sync configured.",
                        "Off",
                        k,
                    )
                    .key("browser-background-sync"),
                )
                .child(
                    perm_row(
                        "Clear cookies",
                        "No cookie store. Clearing would require confirmation.",
                        "Unavailable",
                        k,
                    )
                    .key("browser-clear-cookies"),
                )
                .child(
                    perm_row(
                        "Websites",
                        "No websites granted. Per-site decisions appear here.",
                        "None granted",
                        k,
                    )
                    .key("browser-websites"),
                ),
        )
        .child(title("Per-site toggles", k))
        .child(p("Fail-closed: turning a toggle on here grants nothing. Each site still needs an exact-origin reviewed decision before any access.", k))
        .child(perm_toggle("Read pages per site", "Exact-origin review required", "browser-toggle-read", "Read stays off: no exact-origin reviewed grant exists, so nothing was granted.", k))
        .child(perm_toggle("Write or act per site", "Reviewed action required, no standing grant", "browser-toggle-write", "Write stays off: reviewed actions are required and no standing grant exists.", k))
        .child(perm_toggle("Cookies per site", "No cookie store is connected", "browser-toggle-cookies", "Cookies stay off: no cookie store is connected, so nothing was stored or cleared.", k))
        .child(perm_toggle("Background sync per site", "No background browser sync configured", "browser-toggle-sync", "Background sync stays off: no sync backend is configured.", k))
        .child(if s.website_policies.iter().any(|p| p.bot == s.active_bot_id()) {
            let mut sites = col().w_full().gap(6.).key("browser-site-list");
            for pol in s.website_policies.iter().filter(|pol| pol.bot == s.active_bot_id()) {
                let host = pol.host.clone();
                let host_key = host.clone();
                let url = format!("https://{}/", pol.host);
                sites = sites.child(
                    row().w_full().center_y().gap(8.)
                        .child(p(&format!("{} · {}", pol.host, if pol.blocked { "Restricted" } else { "No added restriction" }), k).grow(1.))
                        .child(Button::new("Review").variant(ButtonVariant::Outline).press_on_return(true).on_press(move |s: &mut State| { s.website_policy_input.replace_text(&url); s.browser_perm_notice = Some(format!("{host} selected. Confirm or discard the reviewed host change in Library policies; no permission was granted here.")); }).build(k).key(format!("browser-site-{host_key}")).h(crate::theme::TOUCH_TARGET)),
                );
            }
            sites
        } else {
            col().w_full().padding(12.).radius(14.).fill(k.c.layer_01).key("browser-site-empty")
                .child(text("No websites granted. Per-site decisions appear here after an exact-origin review.").role("status").font(k.ty.small).color(k.c.text_muted).wrap())
        })
        .child(if let Some(notice) = &s.browser_perm_notice {
            text(notice).role("status").key("browser-perm-notice").font(k.ty.small).color(k.c.text_muted).wrap()
        } else {
            col()
        })
        .child(Button::new("Clear cookies\u{2026}").variant(ButtonVariant::Outline).disabled(true).build(k).key("browser-clear-cookies-confirm").h(crate::theme::TOUCH_TARGET).w_full().justify_start().label("Clear cookies. Unavailable: no cookie store is connected, so there is nothing to clear and no confirmation can run."))
        .child(title("Direct protocols", k))
        .child(p("Fail-closed toggles: switching one on here opens no socket and grants no protocol access.", k))
        .child(perm_toggle("SSH", "Direct protocol access is fail-closed", "browser-toggle-ssh", "SSH stays off: direct protocol access is fail-closed and nothing was enabled.", k))
        .child(perm_toggle("SMTP", "Direct protocol access is fail-closed", "browser-toggle-smtp", "SMTP stays off: direct protocol access is fail-closed and nothing was enabled.", k))
        .child(perm_toggle("TCP / UDP", "No arbitrary outbound sockets", "browser-toggle-tcp-udp", "TCP / UDP stays off: no arbitrary outbound sockets are permitted.", k))
        .child(
            col()
                .w_full()
                .padding(8.)
                .gap(2.)
                .radius(20.)
                .fill(k.c.layer_01)
                .child(
                    perm_row("SSH", "Direct protocol access is fail-closed.", "Off", k)
                        .key("browser-protocol-ssh"),
                )
                .child(
                    perm_row("SMTP", "Direct protocol access is fail-closed.", "Off", k)
                        .key("browser-protocol-smtp"),
                )
                .child(
                    perm_row("TCP / UDP", "No arbitrary outbound sockets.", "Off", k)
                        .key("browser-protocol-tcp-udp"),
                ),
        )
}
pub fn computer(s: &State, k: &Kit, width: f32) -> El {
    let preview = if let Some((bot, run, pixels)) = &s.computer_preview {
        if *bot == s.active_bot_id() {
            col()
                .gap(6.)
                .child(
                    el().w_full()
                        .h(235.)
                        .pixels_fit(pixels, rune::SurfaceFit::Fit),
                )
                .child(p(
                    &format!("Recorded synthetic fixture still · run #{run} · not a live desktop"),
                    k,
                ))
        } else {
            col().child(p("No recorded fixture image for this agent.", k))
        }
    } else {
        col().child(p(
            "No recorded fixture image. Prepare and approve a capture first.",
            k,
        ))
    };
    let mut live=col().gap(8.).child(title("Live synthetic session",k)).child(p("Separate temporary browser context for this agent. Local fixture only, no real website, keyboard, login or host desktop. Frames refresh while this dialog is open; session expires after five minutes.",k));
    if let Some(v) = s
        .computer_live
        .as_ref()
        .filter(|v| v.bot == s.active_bot_id())
    {
        use crate::desktop_session_status::SessionStatus as S;
        // Put status next to the controls, rather than above the large
        // moving preview where it can scroll offscreen on a phone.
        let status = p(
            &format!(
                "Session status: {:?}{}",
                v.state,
                if v.waiting {
                    " — control request pending"
                } else {
                    ""
                }
            ),
            k,
        )
        .key("live-custody-status");
        if let Some((seq, pixels)) = &v.frame {
            live = live
                .child(
                    el().w_full()
                        .h(240.)
                        .pixels_fit(pixels, rune::SurfaceFit::Fit),
                )
                .child(p(&format!("Live fixture frame #{seq}"), k));
        }
        live = live
            .child(status)
            .child(
                Button::new("Take human control")
                    .variant(ButtonVariant::Outline)
                    .disabled(v.state != S::ReadOnly || v.waiting)
                    .on_press(|s: &mut State| {
                        s.computer_control(crate::desktop_live::Control::Takeover)
                    })
                    .build(k)
                    .key("live-takeover")
                    .h(44.)
                    .min_h(44.),
            )
            .child(
                Button::new("Click inert test button")
                    .variant(ButtonVariant::Outline)
                    .disabled(v.state != S::HumanControl || v.waiting)
                    .on_press(|s: &mut State| {
                        s.computer_control(crate::desktop_live::Control::Click)
                    })
                    .build(k)
                    .key("live-click")
                    .h(44.)
                    .min_h(44.),
            )
            .child(
                Button::new("Return to read-only viewer")
                    .variant(ButtonVariant::Outline)
                    .disabled(v.state != S::HumanControl || v.waiting)
                    .on_press(|s: &mut State| {
                        s.computer_control(crate::desktop_live::Control::Release)
                    })
                    .build(k)
                    .key("live-release")
                    .h(44.)
                    .min_h(44.),
            )
            .child(
                (if width < 660. { col() } else { row() })
                    .w_full()
                    .gap(8.)
                    .child(
                        Button::new("Observe page")
                            .variant(ButtonVariant::Outline)
                            .disabled(v.state != S::ReadOnly || v.waiting)
                            .on_press(|s: &mut State| {
                                s.computer_control(crate::desktop_live::Control::Observe)
                            })
                            .build(k)
                            .key("live-observe")
                            .h(44.)
                            .min_h(44.),
                    )
                    .child(
                        Button::new("Open synthetic article")
                            .variant(ButtonVariant::Outline)
                            .disabled(v.state != S::ReadOnly || v.waiting)
                            .on_press(|s: &mut State| {
                                s.computer_control(crate::desktop_live::Control::Navigate(
                                    crate::desktop_live::Page::Article,
                                ))
                            })
                            .build(k)
                            .key("live-navigate-article")
                            .h(44.)
                            .min_h(44.),
                    )
                    .child(
                        Button::new("Return to start")
                            .variant(ButtonVariant::Outline)
                            .disabled(v.state != S::ReadOnly || v.waiting)
                            .on_press(|s: &mut State| {
                                s.computer_control(crate::desktop_live::Control::Navigate(
                                    crate::desktop_live::Page::Start,
                                ))
                            })
                            .build(k)
                            .key("live-navigate-start")
                            .h(44.)
                            .min_h(44.),
                    ),
            )
            .child(
                Button::new("Close session")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::stop_computer_live)
                    .build(k)
                    .key("live-close")
                    .h(44.)
                    .min_h(44.),
            );
        if let Some(o) = &v.observation {
            live = live.child(
                col()
                    .w_full()
                    .gap(5.)
                    .padding(12.)
                    .radius(14.)
                    .fill(k.c.layer_02)
                    .key("browser-agent-observation")
                    .child(title("Structured observation", k))
                    .child(p(
                        &format!(
                            "{} · revision {} · {} links · no website contacted",
                            o.title,
                            o.document_revision,
                            o.links.len()
                        ),
                        k,
                    ))
                    .child(p(&o.text, k))
                    .child(p(
                        &format!(
                            "Digest {}…{}",
                            &o.digest[..8.min(o.digest.len())],
                            &o.digest[o.digest.len().saturating_sub(8)..]
                        ),
                        k,
                    )),
            );
        }
    } else {
        live = live.child(
            Button::new("Start live fixture session")
                .variant(ButtonVariant::Outline)
                .disabled(!s.live_allowed())
                .on_press(State::start_computer_live)
                .build(k)
                .key("live-start")
                .h(44.)
                .min_h(44.),
        );
    }
    frame("bot-computer",col().gap(16.0).child(header("Bot’s computer",k))
        .child(col().w_full().radius(22.0).fill(k.c.layer_01).gap(0.0)
            .child(row().w_full().padding(12.0).gap(7.0).center_y().children(["#f46a65","#e8bb53","#64bc7b"].map(|c|el().size(8.0,8.0).radius(4.0).fill(rune::color::hex(c).unwrap())))
                .child(p("  Desktop preview",k)))
            .child(col().w_full().h(235.0).radius(18.0).fill(k.c.layer_02).items_center().justify_center().gap(10.0)
                .child(widgets::profile_avatar(s,68.0,k)).child(h("Local fixture desktop",k)).child(p("No agent-controlled session attached",k))))
        .child(browser_permissions(s, k))
        .child(live)
        .child(col().gap(5.).w_full().key("browser-agent-egress")
            .child(title("Browser agent egress",k))
            .child(p("Default deny. External HTTPS origins are unavailable until an owner-reviewed exact-origin allowlist is stored and revalidated at claim time. Synthetic session navigation uses in-memory pages only; no website, DNS, packet or credential is contacted.",k))
            .child(p("Session/action reviews bind the exact owner, agent, session generation and page observation. A changed page, takeover, pause, expiry or restart invalidates an undispatched review. Unknown outcomes are consumed, never retried.",k)))
        .child(crate::profile_fixture::card(s,k))
        .child(col().gap(5.).w_full().key("semantic-browser-action-status")
            .child(title("Reviewed agent browser input — unavailable",k))
            .child(p(crate::native_browser_action::STATUS,k))
            .child(p("Existing human-only inert click and fixed synthetic form validation are separate. No agent semantic-action approval, dispatch or result is available.",k)))

        .child(col().gap(5.).w_full().key("browser-handoff-status")
            .child(title("Reviewed browser takeover and resume — blocked",k))
            .child(p(crate::desktop_session_status::takeover_review::BLOCKED,k))
            .child(Button::new("Prepare takeover request").disabled(!s.live_allowed()).variant(ButtonVariant::Outline).on_press(|s:&mut State|s.prepare_tool("/browser takeover")).build(k).key("browser-takeover-prepare").h(crate::theme::TOUCH_TARGET))
            .child(Button::new("Prepare agent resume request").disabled(!s.live_allowed()).variant(ButtonVariant::Outline).on_press(|s:&mut State|s.prepare_tool("/browser resume")).build(k).key("browser-resume-prepare").h(crate::theme::TOUCH_TARGET)))
        .child(preview)
        .child(Button::new("Prepare native fixture capture").variant(ButtonVariant::Outline).disabled(!s.live_allowed()).on_press(|s:&mut State|s.prepare_tool("/browser preview")).build(k).key("computer-preview").h(crate::theme::TOUCH_TARGET))
        .child(title("Status",k)).child(p("The isolated shared noVNC/Playwright fixture desktop opens in your system browser. It is not an embedded screen, private agent desktop or grant of tool control.",k))
        .child(Button::new("Dispatch browser worker (local fixture)").disabled(!s.live_allowed() || s.browser_dispatch_rx.is_some()).variant(ButtonVariant::Outline).on_press(State::dispatch_browser_fixture).build(k).key("computer-browser-dispatch").h(crate::theme::TOUCH_TARGET))
        .child(col().gap(5.).w_full().key("browser-signer-rotation")
            .child(title("Browser worker signer",k))
            .child(p(s.signer_status.as_deref().unwrap_or("Current signer epoch: unavailable until Bot\u{2019}s computer is reopened."),k))
            .child(p("Rotate creates a fresh key at epoch+1; same-key rotation is denied and shown below. The old key is archived 0600 as retired-epoch<epoch>.pem and revoked when settings move to the new epoch. The private key is never shown.",k))
            .child(Button::new("Rotate signer to next epoch (fresh key)").disabled(!s.live_allowed() || s.browser_dispatch_rx.is_some()).variant(ButtonVariant::Outline).on_press(State::rotate_browser_signer).build(k).key("browser-signer-rotate").h(crate::theme::TOUCH_TARGET).min_h(crate::theme::TOUCH_TARGET)))
        .child(Button::new("Open local fixture desktop").disabled(!s.live_allowed()).variant(ButtonVariant::Outline).on_press(State::open_fixture_desktop).build(k).key("computer-open-fixture").h(crate::theme::TOUCH_TARGET))
        .child(p(s.computer_notice.as_deref().unwrap_or("Enter the noVNC password in the browser. No provider credential is shared."),k))
        .child(col().padding(14.).radius(18.).fill(k.c.layer_01).gap(8.).child(title("Prepare a reviewed action",k))
          .child(p("Edit the command in chat, Send to create a proposal, then approve the exact action in Activity.",k))
          .children([("Open website","/open-web https://example.com/"),("Read public website","/read-web https://example.com/"),("Search public web","/search-web "),("Discover jobs","/jobs search "),("Scout research","/scout search "),("Validate synthetic browser form","/browser fixture"),("Launch Calculator","/open-app calculator"),("Discover local MCP","/mcp-list http://127.0.0.1:8765/mcp"),("Schedule proposal","/schedule 60 note: Review the task"),("Delegate","/delegate ")].into_iter().enumerate().map(|(i,(label,command))|Button::new(label).disabled(!s.live_allowed()).variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.prepare_tool(command)).build(k).key(format!("computer-tool-{i}")).h(crate::theme::TOUCH_TARGET)))
          .child(p("Only trusted local MCP servers. Calls use /mcp-call with a JSON endpoint, name and arguments. Delegation uses recipient bot ID/chat ID and task text; the recipient must approve separately.",k))),k)
}
pub fn routine(s: &State, k: &Kit) -> El {
    frame("bot-routine-page",col().gap(16.0).child(header("Create a routine",k)).child(p("Save a description of a routine for this bot. Scheduling and execution are not connected yet.",k))
        .child(TextInput::new(&s.bot_routine).label("Routine").placeholder("e.g. Prepare a morning brief").width(None).height(46.0).on_edit(|s:&mut State|&mut s.bot_routine).build(k).key("routine-input"))
        .child(Button::new("Save routine").variant(ButtonVariant::Submit).on_press(State::save_bot_routine).build(k).key("routine-save").w_full().h(44.0).radius(22.0)),k)
}

pub fn builder(s: &State, k: &Kit, width: f32) -> El {
    let mut body = col().gap(12.0).child(header("Agent Builder", k))
        .child(p("Create a local specialist. No tools, schedules, connectors or execution permissions are granted.",k));
    if s.dialog == Dialog::AgentBuilderReview {
        body = body.child(p(s.agent_builder.notice.unwrap_or(""), k));
        if let Some(review) = &s.agent_builder.review {
            body = body
                .child(title("Review exact identity", k))
                .child(title("Name", k))
                .child(p(&review.draft.name, k))
                .child(title("Saved instructions", k))
                .child(
                    text(review.draft.identity())
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(title("Proposed capabilities (not granted)",k))
                .child(p(&if review.draft.proposed_tool_ids.is_empty() {"None".into()} else {review.draft.proposed_tool_ids.join(", ")},k))
                .child(title("Proposed schedule (not deployed)",k))
                .child(p(review.draft.schedule_description.as_deref().unwrap_or("None"),k))
                .child(p("Create saves only identity and an empty chat. Save a local template revision or export to retain proposals. No actions are authorized. Review expires in five minutes.",k))
                .child({
                    let snapshot=review.clone();
                    Button::new("Export reviewed template").on_press(move |_:&mut State,tx:&mut rune::Tx|{
                        let snapshot=snapshot.clone();
                        tx.save_file(rune::file_dialog::FileDialogOptions{title:"Export new agent template".into(),file_name:Some("tara-agent-v1.json".into()),..Default::default()},move|s:&mut State,result,_|{
                            if let Ok(Some(path))=result {s.export_agent_template(&snapshot,&path);}
                        });
                    }).build(k).key("agent-builder-export").h(crate::theme::TOUCH_TARGET)
                })
                .child(
                    Button::new("Create reviewed agent")
                        .variant(ButtonVariant::Submit)
                        .on_press(State::confirm_agent_builder)
                        .build(k)
                        .key("agent-builder-confirm").h(crate::theme::TOUCH_TARGET),
                )
                .child(Button::new(if s.agent_builder.library_base.is_some(){"Save new template revision"}else{"Save to template library"})
                    .disabled(!s.live_allowed()).variant(ButtonVariant::Outline).on_press(State::save_agent_template_revision)
                    .build(k).key("agent-template-save").h(crate::theme::TOUCH_TARGET))
                .child(
                    Button::new("Edit draft")
                        .on_press(State::revise_agent_builder)
                        .build(k)
                        .key("agent-builder-revise").h(crate::theme::TOUCH_TARGET),
                );
        }
    } else {
        let snapshot = s.agent_template_import_snapshot();
        body = body
            .child(p(s.agent_builder.notice.unwrap_or(""), k))
            .child(
                Button::new("Import template JSON")
                    .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                        let snapshot = snapshot.clone();
                        tx.open_file(
                            rune::file_dialog::FileDialogOptions {
                                title: "Choose agent template JSON".into(),
                                ..Default::default()
                            },
                            move |s: &mut State, result, _| {
                                if let Ok(Some(path)) = result {
                                    s.import_agent_template(&snapshot, &path);
                                }
                            },
                        );
                    })
                    .build(k)
                    .key("agent-builder-import").h(crate::theme::TOUCH_TARGET),
            )
            .child(title("AI-assisted draft (optional)",k))
            .child(TextInput::new(&s.agent_builder.ai_objective).label("Describe the agent you want").width(None).on_edit(|s:&mut State|&mut s.agent_builder.ai_objective).height(crate::theme::TOUCH_TARGET).build(k).key("agent-builder-ai-objective"))
            .child(p("Only this objective and fixed template instructions are sent after separate Reason approval. No private context. Existing unsaved builder fields are discarded if a proposal is created.",k))
            .child(Button::new("Prepare AI draft proposal").disabled(!s.live_allowed()).on_press(State::request_agent_builder_ai).build(k).key("agent-builder-ai-request").h(crate::theme::TOUCH_TARGET))
            .child(title("Name", k))
            .child(
                TextInput::new(&s.agent_builder.name)
                    .label("Agent name")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.agent_builder.name)
                    .height(crate::theme::TOUCH_TARGET).build(k)
                    .key("agent-builder-name"),
            )
            .child(title("Objective", k))
            .child(
                TextArea::new(&s.agent_builder.objective)
                    .label("Agent objective")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.agent_builder.objective)
                    .build(k)
                    .key("agent-builder-objective"),
            )
            .child(title("Instructions", k))
            .child(
                TextArea::new(&s.agent_builder.instructions)
                    .label("Agent instructions")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.agent_builder.instructions)
                    .build(k)
                    .key("agent-builder-instructions"),
            )
            .child(title("Proposed capabilities (optional)", k))
            .child(
                TextInput::new(&s.agent_builder.tools)
                    .label("Operation IDs, comma separated")
                    .placeholder("draft_note, read_library")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.agent_builder.tools)
                    .height(crate::theme::TOUCH_TARGET).build(k)
                    .key("agent-builder-tools"),
            )
            .child(p(
                "Known operation IDs only; proposals never grant access.",
                k,
            ))
            .child(title("Proposed schedule (optional)", k))
            .child(
                TextInput::new(&s.agent_builder.schedule)
                    .label("Schedule description")
                    .placeholder("Weekly reviewed summary")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.agent_builder.schedule)
                    .height(crate::theme::TOUCH_TARGET).build(k)
                    .key("agent-builder-schedule"),
            )
            .child(
                Button::new("Review agent")
                    .variant(ButtonVariant::Submit)
                    .on_press(State::preview_agent_builder)
                    .build(k)
                    .key("agent-builder-review").h(crate::theme::TOUCH_TARGET),
            );
        let mut orbit = if width >= 900. {
            row().w_full().gap(8.)
        } else {
            col().w_full().gap(8.)
        };
        for column in crate::agent_orbit::columns(&s.agent_builder) {
            let mut card = col()
                .w_full()
                .min_w(0.)
                .padding(12.)
                .gap(4.)
                .radius(12.)
                .fill(k.c.layer_01)
                .child(title(column.title, k));
            if column.rows.is_empty() {
                card = card.child(p(column.empty, k));
            }
            for line in &column.rows {
                card = card.child(p(line, k));
            }
            if width >= 900. {
                card = card.grow(1.).w_frac(1. / 3.);
            }
            orbit = orbit.child(card.key(column.key));
        }
        body=body.child(title("Orbit · local draft overview",k))
            .child(p(&crate::agent_orbit::progress(&s.agent_builder),k))
            .child(orbit)
            .child(p("Proposed identity, capabilities and schedule only. No desktop session, grant or action is created by this preview.",k));
    }
    if s.dialog == Dialog::AgentBuilder && s.live_allowed() {
        body=body.child(title("Saved templates · selected agent",k))
            .child(p("Loading replaces the current draft. Revisions are retained; no tools or schedules are activated.",k));
        if let Some(base) = &s.agent_builder.library_base {
            body = body
                .child(p(
                    &format!("Editing template #{} v{}", base.id, base.revision),
                    k,
                ))
                .child(
                    Button::new("Save as a separate template instead")
                        .on_press(State::detach_agent_template_revision)
                        .build(k)
                        .key("agent-template-detach")
                        .h(crate::theme::TOUCH_TARGET),
                );
        }
        let instance = s.agent_builder.instance;
        for version in &s.agent_builder.library {
            if s.agent_builder
                .library
                .iter()
                .any(|v| v.id == version.id && v.revision > version.revision)
            {
                let selected = version.clone();
                let chat = s.current().id;
                body = body.child(
                    Button::new(format!(
                        "Review historical restore #{} v{}",
                        version.id, version.revision
                    ))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        s.review_agent_template_restore(instance, chat, &selected)
                    })
                    .build(k)
                    .key(format!(
                        "agent-template-restore-{}-{}",
                        version.id, version.revision
                    ))
                    .h(crate::theme::TOUCH_TARGET),
                );
            }
            if let Some(r) = s
                .agent_builder
                .restoration_history
                .iter()
                .find(|r| r.restored == *version)
            {
                body = body.child(p(
                    &format!(
                        "Restored from v{} replacing v{} · UTC {} · selected SHA-256 {}",
                        r.review.selected.revision,
                        r.review.current.revision,
                        r.confirmed,
                        r.review.selected_digest
                    ),
                    k,
                ));
            }
            let share = version.clone();
            if let Some(v) = s
                .agent_builder
                .share_provenance
                .iter()
                .find(|v| v.copy == version.id)
            {
                body = body.child(p(
                    &format!(
                        "Shared copy · source agent #{} template #{} v{} · {}",
                        v.owner,
                        v.source,
                        v.revision,
                        if version.revision == 1 && v.original {
                            "original copy"
                        } else {
                            "subsequent or changed revision"
                        }
                    ),
                    k,
                ));
            }
            body = body.child(
                Button::new(format!(
                    "Select #{} v{} for local sharing",
                    version.id, version.revision
                ))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.select_template_share(instance, &share))
                .build(k)
                .key(format!(
                    "template-share-select-{}-{}",
                    version.id, version.revision
                ))
                .h(crate::theme::TOUCH_TARGET),
            );
            let snap = version.clone();
            body = body.child(
                Button::new(format!(
                    "{} · #{} v{}",
                    version.draft.name, version.id, version.revision
                ))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.load_agent_template_revision(instance, &snap))
                .build(k)
                .key(format!(
                    "agent-template-load-{}-{}",
                    version.id, version.revision
                ))
                .h(crate::theme::TOUCH_TARGET),
            );
        }
    }
    if s.dialog == Dialog::AgentBuilder && s.live_allowed() {
        if let Some((instance, r, _)) = &s.agent_builder.restoration_review {
            if *instance == s.agent_builder.instance
                && r.chat == s.current().id
                && r.selected.owner == s.active_bot_id()
                && !s.current().archived
            {
                let instance = *instance;
                let nonce = r.nonce.clone();
                body=body.child(title("Exact historical template restore",k)).child(p(&format!("Current v{} SHA-256 {} → selected v{} SHA-256 {}. Creates a NEW inert revision; no bot creation, tool grant, share or execution.",r.current.revision,r.current_digest,r.selected.revision,r.selected_digest),k)).child(text(r.current_portable.clone()).font(k.ty.small).wrap_anywhere()).child(text(r.selected_portable.clone()).font(k.ty.small).wrap_anywhere());
                for origin in r.sharing_provenance() {
                    body = body.child(p(
                        &format!(
                            "Preserved source agent #{} template #{} v{}",
                            origin.owner, origin.source, origin.revision
                        ),
                        k,
                    ));
                }
                body = body
                    .child(
                        Button::new("Confirm inert template restoration")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| {
                                s.confirm_agent_template_restore(instance, &nonce)
                            })
                            .build(k)
                            .key("agent-template-restore-confirm")
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Discard restoration review")
                            .on_press(|s: &mut State| s.agent_builder.restoration_review = None)
                            .build(k),
                    );
            }
        }
        let instance = s.agent_builder.instance;
        body=body.child(title("Outgoing template provenance",k)).child(p("Retire a source-side historical copy label only. A completed local copy is not an outstanding grant; recipient-owned copies and versions cannot be recalled.",k)).child(Button::new("Inspect outgoing copy provenance").on_press(move|s:&mut State|s.inspect_outgoing_template_shares(instance)).build(k).key("template-outgoing-inspect").h(crate::theme::TOUCH_TARGET));
        if let Some((owner, chat, rows)) =
            s.agent_builder
                .outgoing_shares
                .as_ref()
                .filter(|(b, c, _)| {
                    *b == s.active_bot_id() && *c == s.current().id && !s.current().archived
                })
        {
            let _ = (owner, chat);
            for row in rows {
                let e = &row.evidence;
                body = body.child(p(
                    &format!(
                        "Source #{} v{} → recipient agent #{} copy #{} · {} · source digest {}",
                        e.source,
                        e.source_revision,
                        e.recipient,
                        e.copy,
                        if row.retirement.is_some() {
                            "provenance retired"
                        } else {
                            "completed local copy"
                        },
                        e.share_digest
                    ),
                    k,
                ));
                if let Some(r) = &row.retirement {
                    body = body.child(p(
                        &format!(
                            "Source-side retirement UTC {} · SHA-256 {} · recipient copy unchanged",
                            r.recorded, r.digest
                        ),
                        k,
                    ));
                } else {
                    let snap = row.clone();
                    body = body.child(
                        Button::new("Review source-side provenance retirement")
                            .on_press(move |s: &mut State| {
                                s.review_template_share_retirement(instance, &snap)
                            })
                            .build(k)
                            .key(format!("template-retire-review-{}", e.copy)),
                    );
                }
            }
            if let Some((i, r, until)) =
                s.agent_builder
                    .share_retirement_review
                    .as_ref()
                    .filter(|(i, r, _)| {
                        *i == instance
                            && r.chat == s.current().id
                            && r.evidence.owner == s.active_bot_id()
                    })
            {
                let _ = i;
                let nonce = r.nonce.clone();
                body=body.child(p("Exact metadata review; no recipient content, deletion, grant revocation, recall or new copy.",k)).child(p(&serde_json::to_string_pretty(&r.evidence).unwrap_or_default(),k)).child(Button::new("Confirm provenance retirement").disabled(std::time::Instant::now()>=*until).on_press(move|s:&mut State|s.confirm_template_share_retirement(instance,&nonce)).build(k).key("template-retire-confirm")).child(Button::new("Discard retirement review").on_press(|s:&mut State|s.agent_builder.share_retirement_review=None).build(k));
            }
            body = body.child(
                Button::new("Close outgoing provenance")
                    .on_press(State::clear_share_retirement)
                    .build(k),
            );
        }
        if let Some(v) = &s.agent_builder.share_source {
            body=body.child(title("Review exact saved template sharing",k)).child(p(&format!("Template #{} v{} · {}. Full saved template data copied, including inert capability/schedule descriptions. No context, grants, credentials or actual schedules.",v.id,v.revision,v.draft.name),k));
            for c in s
                .conversations
                .iter()
                .filter(|c| c.bot_id != s.active_bot_id() && !c.archived)
            {
                let bot = c.bot_id;
                let chat = c.id;
                let name = s
                    .bots
                    .iter()
                    .find(|b| b.id == bot)
                    .map(|b| b.profile.name.as_str())
                    .unwrap_or("Unknown agent");
                body = body.child(
                    Button::new(format!("Review copy to {name} · agent #{bot} chat #{chat}"))
                        .on_press(move |s: &mut State| s.review_template_share(bot, chat))
                        .build(k)
                        .key(format!("template-share-target-{bot}-{chat}")),
                );
            }
            if let Some((r, _)) = &s.agent_builder.share_review {
                body = body
                    .child(p(
                        &format!(
                            "Exact recipient #{} chat #{} · source #{} v{} · SHA-256 {}",
                            r.recipient, r.recipient_chat, r.source.id, r.source.revision, r.digest
                        ),
                        k,
                    ))
                    .child(p(&r.source.draft.encode().unwrap_or_default(), k))
                    .child(
                        Button::new("Confirm reviewed local copy")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::confirm_template_share)
                            .build(k)
                            .key("template-share-confirm"),
                    );
            }
            body = body.child(
                Button::new("Discard share")
                    .on_press(|s: &mut State| {
                        s.agent_builder.share_source = None;
                        s.agent_builder.share_review = None;
                    })
                    .build(k),
            );
        }
    }
    frame("agent-builder", body, k)
}

pub fn discussions(s: &State, k: &Kit) -> El {
    use crate::group_discussion::Change;
    let d = &s.discussions;
    // Revalidate at render too: cached selection/status must not survive a scope change.
    let fresh = (|| {
        let c = s
            .store
            .as_ref()
            .ok_or(rusqlite::Error::InvalidQuery)?
            .connection();
        if s.current().archived || d.scope != Some((s.active_bot_id(), s.current().id)) {
            return Err(rusqlite::Error::InvalidQuery);
        }
        let groups = crate::group_discussion::list(c, s.active_bot_id(), s.current().id)?;
        if groups != d.groups {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if let Some(g) = &d.selected {
            if !groups.contains(g) {
                return Err(rusqlite::Error::InvalidQuery);
            }
            let rows = crate::group_discussion::messages(c, s.active_bot_id(), s.current().id, g)?;
            if rows != d.messages {
                return Err(rusqlite::Error::InvalidQuery);
            }
            if let Some(id) = d.inspected_message {
                let replies = crate::group_discussion::reply_history(
                    c,
                    s.active_bot_id(),
                    s.current().id,
                    g,
                    id,
                )?;
                if replies != d.replies {
                    return Err(rusqlite::Error::InvalidQuery);
                }
            }
        }
        Ok(())
    })();
    if fresh.is_err() || d.history_unavailable {
        return frame("group-discussions", col().gap(12.)
            .child(header("Group discussions", k))
            .child(p("Discussion history unavailable: scope or stored evidence could not be validated.", k))
            .child(Button::new("Refresh discussion history").on_press(State::refresh_discussions).build(k)).child(crate::group_discussion::lifecycle_card(s,k)), k);
    }

    let name = |id| {
        s.bots
            .iter()
            .find(|b| b.id == id)
            .map(|b| b.profile.name.clone())
            .unwrap_or_else(|| format!("Agent #{id}"))
    };
    let audience = |g: &crate::group_discussion::Group| {
        g.members
            .iter()
            .map(|(b, c)| format!("{} · chat #{}", name(*b), c))
            .collect::<Vec<_>>()
            .join(", ")
    };
    let mut body=col().gap(12.).child(header("Group discussions",k))
        .child(p("Up to eight named agents share only explicitly reviewed messages with the audience at the time of sharing. Replies become separate proposals in the recipient chat; no private history is copied or reply automatically shared.",k))
        .child(p(d.notice.unwrap_or(""),k));
    if let Some(r) = &d.review {
        let nonce = r.nonce().to_owned();
        let label = match &r.change {
            Change::Create(bot, chat) => {
                format!("Create discussion with {} · chat #{}", name(*bot), chat)
            }
            Change::Share(g, body, source) => format!(
                "Share to discussion #{} r{} with {}. Source: {}. Exact text:\n{}",
                g.id,
                g.revision,
                audience(g),
                source
                    .as_ref()
                    .map(|r| format!("run #{}", r.id))
                    .unwrap_or("User-authored".into()),
                body
            ),
            Change::Reply(g, m, b, c) => format!(
                "Prepare separate Reason proposal for {} · chat #{} · discussion #{} r{} · message #{}:\n{}",
                name(*b),
                c,
                g.id,
                g.revision,
                m.id,
                m.body
            ),
            Change::Member(g, b, c, add) => format!(
                "{} {} · chat #{} in discussion #{} r{}. Current members: {}. No earlier history is shared with new members. All queued replies are cancelled/revoked.",
                if *add { "Add" } else { "Remove" },
                name(*b),
                c,
                g.id,
                g.revision,
                audience(g)
            ),
            Change::Revoke(g) => format!(
                "Revoke discussion #{}; recipient access and queued replies stop. History retained; already-dispatched effects cannot be recalled.",
                g.id
            ),
        };
        return frame(
            "group-discussions",
            body.child(title("Review exact change", k))
                .child(p(&label, k))
                .child(
                    Button::new("Confirm reviewed change")
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.confirm_discussion_nonce(&nonce))
                        .build(k)
                        .key("discussion-confirm"),
                )
                .child(
                    Button::new("Discard review")
                        .on_press(|s: &mut State| s.discussions.review = None)
                        .build(k),
                ),
            k,
        );
    }
    for g in &d.groups {
        let snap = g.clone();
        body = body.child(
            Button::new(format!(
                "#{} · {} · {}",
                g.id,
                audience(g),
                if g.active { "Open" } else { "Revoked" }
            ))
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| s.select_discussion(&snap))
            .build(k)
            .key(format!("discussion-{}", g.id)),
        );
    }
    if let Some(g) = &d.selected {
        body = body.child(title(&format!("Discussion #{}", g.id), k));
        body = body.child(crate::group_discussion::lifecycle_card(s, k));
        for m in &d.messages {
            body = body.child(p(
                &format!(
                    "{} · {} · {}",
                    name(m.bot),
                    m.source
                        .map(|id| format!("Shared run #{id}"))
                        .unwrap_or("User text".into()),
                    m.body
                ),
                k,
            ));
            let snap = g.clone();
            let id = m.id;
            body = body.child(
                Button::new("Inspect reply status and approval evidence")
                    .on_press(move |s: &mut State| s.inspect_discussion_replies(&snap, id))
                    .build(k)
                    .key(format!("discussion-history-{id}")),
            );
            if d.inspected_message == Some(id) {
                if d.replies.is_empty() {
                    body = body.child(p("No recorded reply proposals for this message.", k));
                }
                for reply in &d.replies {
                    body = body.child(p(&format!(
                        "{} · chat #{} · run #{} · recorded membership r{} · {} · exact approval receipt: {}{}",
                        name(reply.bot), reply.chat, reply.run, reply.revision, reply.status.label(),
                        if reply.exact_approval { "verified" } else { "absent or mismatched" },
                        if reply.historical_member { " · removed member (historical only)" } else { "" }
                    ), k));
                }
                body = body.child(p("Status and approval are separate evidence. Private reply text is not shared. Historical records grant no visibility or execution authority.", k));
            }
            if g.active && (m.bot, m.chat) == (s.active_bot_id(), s.current().id) {
                for &(b, c) in &g.members {
                    if b == m.bot || !m.audience.contains(&(b, c)) {
                        continue;
                    }
                    let group = g.clone();
                    let msg = m.clone();
                    body = body.child(
                        Button::new(format!("Review reply from {} · chat #{}", name(b), c))
                            .on_press(move |s: &mut State| {
                                s.review_discussion(Change::Reply(group.clone(), msg.clone(), b, c))
                            })
                            .build(k)
                            .key(format!("discussion-reply-{}-{b}", m.id)),
                    );
                }
            }
        }
        if g.active {
            body = body.child(p(
                &format!("Current membership r{}: {}", g.revision, audience(g)),
                k,
            ));
            if (g.owner, g.owner_chat) == (s.active_bot_id(), s.current().id) {
                for &(b, c) in &g.members {
                    if b == g.owner {
                        continue;
                    }
                    let snap = g.clone();
                    body = body.child(
                        Button::new(format!("Review remove {}", name(b)))
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.review_discussion(Change::Member(snap.clone(), b, c, false))
                            })
                            .build(k)
                            .key(format!("discussion-remove-{b}")),
                    );
                }
                for bot in s
                    .bots
                    .iter()
                    .filter(|b| !b.hidden && !g.members.iter().any(|(id, _)| *id == b.id))
                {
                    if let Some(chat) = s
                        .conversations
                        .iter()
                        .rev()
                        .find(|c| c.bot_id == bot.id && !c.archived)
                    {
                        let snap = g.clone();
                        let b = bot.id;
                        let c = chat.id;
                        body = body.child(
                            Button::new(format!(
                                "Review add {} · {}",
                                bot.profile.name, chat.title
                            ))
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| {
                                s.review_discussion(Change::Member(snap.clone(), b, c, true))
                            })
                            .build(k)
                            .key(format!("discussion-add-{b}")),
                        );
                    }
                }
            }
            body=body.child(title("Share an exact excerpt",k))
                .child(p("Choose an approved completed Reason result below or write your own text. Only the selected text is shared.",k))
                .child(Button::new("User-authored message").on_press(|s:&mut State|{s.discussions.source=None;s.discussions.body.replace_text("");}).build(k));
            for run in s
                .runs
                .iter()
                .filter(|r| {
                    r.bot == s.active_bot_id()
                        && r.chat == s.current().id
                        && r.operation == crate::runs::Operation::Reason
                        && r.status == crate::runs::Status::Completed
                })
                .take(12)
            {
                let snap = run.clone();
                body = body.child(
                    Button::new(format!("Select source run #{}", run.id))
                        .on_press(move |s: &mut State| {
                            s.discussions.source = Some(snap.clone());
                            s.discussions.body.replace_text(
                                snap.result
                                    .as_deref()
                                    .filter(|v| v.len() <= 2000)
                                    .unwrap_or(""),
                            );
                        })
                        .build(k)
                        .key(format!("discussion-source-{}", run.id)),
                );
            }
            if let Some(r) = &d.source {
                body=body.child(p(&format!("Source run #{} · select/copy an exact excerpt from result (max 2000 bytes)",r.id),k)).child(p(r.result.as_deref().unwrap_or(""),k));
            }
            body = body
                .child(
                    TextArea::new(&d.body)
                        .label("Exact shared text")
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.discussions.body)
                        .build(k)
                        .key("discussion-body"),
                )
                .child(
                    Button::new("Review sharing")
                        .on_press(State::review_discussion_share)
                        .build(k)
                        .key("discussion-share"),
                );
            if g.contains(s.active_bot_id(), s.current().id) {
                let snap = g.clone();
                body = body.child(
                    Button::new("Review revocation")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            s.review_discussion(Change::Revoke(snap.clone()))
                        })
                        .build(k)
                        .key("discussion-revoke"),
                );
            }
        }
    }
    body = body.child(title("Start a discussion", k));
    for bot in s
        .bots
        .iter()
        .filter(|b| b.id != s.active_bot_id() && !b.hidden)
    {
        if let Some(chat) = s
            .conversations
            .iter()
            .rev()
            .find(|c| c.bot_id == bot.id && !c.archived)
        {
            let id = bot.id;
            let cid = chat.id;
            body = body.child(
                Button::new(format!("{} · {}", bot.profile.name, chat.title))
                    .on_press(move |s: &mut State| s.review_discussion(Change::Create(id, cid)))
                    .build(k)
                    .key(format!("discussion-create-{id}")),
            );
        }
    }
    frame("group-discussions", body, k)
}
