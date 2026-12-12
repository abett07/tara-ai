use crate::{
    app::{MobilePane, State},
    services::ACTIVITY,
    theme::ShellLayout,
    widgets::{self, icon_action},
};
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar};

pub fn panel(state: &State, kit: &Kit, layout: &ShellLayout) -> El {
    let handheld = layout.handheld;
    let close = icon_action(kit.glyph.close, "Close details")
        .on_press(move |s: &mut State| {
            if handheld {
                s.mobile_pane = MobilePane::Chat;
            } else {
                s.show_activity = false;
            }
        })
        .build(kit)
        .key("hide-activity")
        .size(32.0, 32.0)
        .pin(None, Some(14.0), Some(12.0), None);
    let avatar_size = state.presentation.avatar_scale.profile();
    let identity = col()
        .w_full()
        .h(286.0)
        .pt(70.0)
        .items_center()
        .gap(6.0)
        .child(
            el().size(avatar_size, avatar_size)
                .child(widgets::framed_profile_avatar(state, avatar_size, kit))
                .child(
                    icon_action(&widgets::PENCIL, "Edit avatar")
                        .on_press(|s: &mut State| {
                            s.settings_error = None;
                            s.dialog = crate::app::Dialog::AvatarMenu;
                        })
                        .build(kit)
                        .key("edit-avatar")
                        .size(34.0, 34.0)
                        .radius(17.0)
                        .fill(kit.c.layer_02)
                        .absolute(avatar_size - 34., avatar_size - 34.),
                ),
        )
        .child(
            text(&state.profile.name)
                .font(TextStyle::new(13.0, 400.0))
                .color(kit.c.text_base),
        )
        .child(
            text(if state.provider.live {
                "● Provider configured"
            } else {
                "● Local preview"
            })
            .font(TextStyle::new(10.0, 400.0))
            .color(kit.c.text_muted),
        );
    let mut tabs = row()
        .key("activity-tabs")
        .w_full()
        .h(36.0)
        .padding(4.0)
        .radius(20.0)
        .fill(kit.c.layer_01)
        .justify_between()
        .center_y();
    for (i, glyph, label) in [
        (0, &widgets::LIST, "Timeline"),
        (1, &widgets::SHIELD, "Approvals history"),
        (4, &widgets::COMPUTER, "Computer"),
        (2, &widgets::FINGERPRINT, "Identity"),
        (3, &widgets::MAIL, "Inbox"),
    ] {
        tabs = tabs.child(
            icon_action(glyph, label)
                .on_press(move |s: &mut State| {
                    if i == 4 {
                        s.open_computer()
                    } else {
                        s.activity_tab = i
                    }
                })
                .build(kit)
                .key(format!("activity-tab-{i}"))
                .grow(1.0)
                .h(28.0)
                .radius(16.0)
                .fill(if state.activity_tab == i {
                    kit.c.bg_base
                } else {
                    kit.c.layer_01
                }),
        );
    }
    let mut entries = col().w_full().gap(16.0);
    if state.activity_tab == 0 {
        entries = entries.child(super::bots::computer_card(kit));
        entries = entries.child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Today")
                        .font(TextStyle::new(16.0, 500.0))
                        .color(kit.c.text_base)
                        .grow(1.0),
                )
                .child(
                    icon_action(kit.glyph.chevron_down, "Toggle activity group")
                        .on_press(|s: &mut State| s.activity_collapsed = !s.activity_collapsed)
                        .build(kit)
                        .key("activity-collapse")
                        .size(26.0, 26.0),
                ),
        );
        for &(title, detail, time) in ACTIVITY
            .iter()
            .filter(|_| !state.activity_collapsed && state.active_bot_id() == 0 && state.is_demo())
        {
            entries = entries.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        el().size(40.0, 40.0)
                            .radius(12.0)
                            .fill(kit.c.layer_01)
                            .center()
                            .child(icon(&widgets::CHECK, 20.0).color(kit.c.icon_base)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                text(title)
                                    .font(TextStyle::new(14.0, 500.0).lh(20.0))
                                    .color(kit.c.text_base)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(
                                text(detail)
                                    .font(TextStyle::new(13.0, 400.0).lh(18.0))
                                    .color(kit.c.text_muted)
                                    .w_full()
                                    .wrap(),
                            )
                            .child(
                                text(time)
                                    .font(TextStyle::new(12.0, 400.0).lh(16.0))
                                    .color(kit.c.text_muted),
                            ),
                    ),
            );
        }
    } else if state.activity_tab == 1 {
        entries = entries.child(
            text("Approvals history")
                .font(TextStyle::new(16.0, 500.0))
                .color(kit.c.text_base),
        );
        if let Some(error) = &state.run_error {
            entries = entries.child(text(error).role("alert").color(kit.c.danger.fg).wrap());
        }
        if state.unreadable_runs > 0 {
            entries=entries.child(text(format!("{} unreadable run record(s) isolated. Existing chats remain available; records retained for repair.",state.unreadable_runs)).role("alert").color(kit.c.danger.fg).wrap());
        }
        let mut count = 0;
        for run in state.runs.iter().filter(|r| r.bot == state.active_bot_id()) {
            count += 1;
            let mut card = col()
                .w_full()
                .gap(8.0)
                .padding(12.0)
                .radius(12.0)
                .fill(kit.c.layer_01)
                .child(
                    text(format!("{} #{}", run.operation.label(), run.id))
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(format!(
                        "Conversation: {} (#{})",
                        state
                            .conversations
                            .iter()
                            .find(|c| c.id == run.chat && c.bot_id == run.bot)
                            .map(|c| c.title.as_str())
                            .unwrap_or("Unavailable"),
                        run.chat
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .wrap(),
                )
                .child(
                    text(run.operation.target())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                )
                .child(
                    text(&run.payload)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(run.status.label())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                );
            if let Some(context) = &run.context {
                card = card
                    .child(
                        text(context.destination())
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .w_full()
                            .wrap(),
                    )
                    .child(
                        text("Exact bot instructions sent with this prompt:")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap(),
                    )
                    .child(
                        text(if context.instructions.is_empty() {
                            "None"
                        } else {
                            &context.instructions
                        })
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .w_full()
                        .wrap(),
                    );
            }
            if let Some(error) = &run.error {
                card = card.child(text(error).font(kit.ty.small).color(kit.c.danger.fg).wrap());
            }
            if state.can_stop_run(run.id) {
                let id = run.id;
                card = card.child(
                    Button::new("Stop run")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.stop_run(id))
                        .build(kit)
                        .key(format!("run-{id}-stop")),
                );
            }
            if let Some(result) = &run.result {
                card = card.child(
                    text(result)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .w_full()
                        .wrap(),
                );
            }
            let actions = match run.status {
                crate::runs::Status::AwaitingApproval => vec![
                    ("Approve", crate::runs::Decision::Approve),
                    ("Deny", crate::runs::Decision::Deny),
                ],
                crate::runs::Status::Approved => vec![("Revoke", crate::runs::Decision::Revoke)],
                _ => Vec::new(),
            };
            for (label, decision) in actions {
                let snapshot = run.clone();
                card = card.child(
                    Button::new(label)
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.decide_run(&snapshot, decision))
                        .build(kit)
                        .key(format!("run-{}-{}", run.id, label.to_lowercase())),
                );
            }
            entries = entries.child(card);
        }
        if count == 0 && !state.is_demo() {
            entries=entries.child(text("No recorded approvals. In chat, use /checklist followed by items separated by semicolons, /note followed by text, or /reason followed by a reasoning task. Review the proposal here.").font(kit.ty.ui).color(kit.c.text_muted).wrap());
        }
        for (title, detail) in [
            (
                "Access local workspace",
                "Your companion can use the local notes and tasks you create.",
            ),
            (
                "Read selected text file",
                "Text import is available only after you choose a file.",
            ),
            (
                "Connect a provider",
                "External services require configuration and explicit actions.",
            ),
        ]
        .into_iter()
        .filter(|_| state.is_demo())
        {
            entries = entries.child(
                row()
                    .w_full()
                    .gap(9.0)
                    .child(
                        el().size(36.0, 36.0)
                            .radius(12.0)
                            .fill(kit.c.layer_01)
                            .center()
                            .child(icon(&widgets::SHIELD, 17.0).color(kit.c.icon_base)),
                    )
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(4.0)
                            .child(
                                text(title)
                                    .font(kit.ty.ui_medium)
                                    .color(kit.c.text_base)
                                    .wrap(),
                            )
                            .child(text(detail).font(kit.ty.ui).color(kit.c.text_muted).wrap())
                            .child(
                                text("Local preview · no external approval recorded")
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted)
                                    .wrap(),
                            ),
                    ),
            );
        }
    } else if state.activity_tab == 2 {
        let card = |title: &str, color: &str| {
            col()
                .grow(1.0)
                .min_w(0.0)
                .h(118.0)
                .radius(18.0)
                .padding(12.0)
                .fill(rune::color::hex(color).unwrap())
                .gap(5.0)
                .child(
                    text(title)
                        .font(TextStyle::new(14.0, 650.0))
                        .color(rune::Color::WHITE),
                )
                .child(
                    text("ACCESS WITH CARE")
                        .font(TextStyle::new(9.0, 500.0))
                        .color(rune::Color::WHITE),
                )
                .child(col().grow(1.0))
                .child(
                    text("Local preview")
                        .font(kit.ty.small)
                        .color(rune::Color::WHITE),
                )
        };
        entries = entries
            .child(
                col()
                    .w_full()
                    .padding(14.0)
                    .radius(18.0)
                    .fill(kit.c.layer_01)
                    .gap(8.0)
                    .child(
                        text(&state.profile.name)
                            .font(kit.ty.ui_medium)
                            .color(kit.c.text_base),
                    )
                    .child(
                        text("Your personal companion")
                            .font(kit.ty.ui)
                            .color(kit.c.text_muted),
                    )
                    .child(text("VIBE").font(kit.ty.small).color(kit.c.text_muted))
                    .child(
                        text("Friendly, thoughtful, and practical.")
                            .font(kit.ty.body)
                            .color(kit.c.text_base)
                            .wrap(),
                    )
                    .child(
                        Button::new("Edit")
                            .variant(ButtonVariant::Ghost)
                            .on_press(State::edit_profile)
                            .build(kit)
                            .key("identity-edit")
                            .radius(18.0),
                    ),
            )
            .child(
                row()
                    .gap(10.0)
                    .w_full()
                    .child(card("SOUL", "#bd3956"))
                    .child(card("MEMORY", "#304bc0")),
            );
    } else {
        entries = entries
            .child(
                text("Inbox")
                    .font(TextStyle::new(16.0, 500.0))
                    .color(kit.c.text_base),
            )
            .child(
                col()
                    .w_full()
                    .h(300.0)
                    .justify_center()
                    .items_center()
                    .gap(12.0)
                    .child(
                        el().size(62.0, 50.0)
                            .radius(12.0)
                            .fill(kit.c.layer_02)
                            .center()
                            .child(icon(&widgets::MAIL, 32.0).color(kit.c.icon_base)),
                    )
                    .child(
                        text("Give your companion an email address")
                            .font(kit.ty.ui_medium)
                            .color(kit.c.text_base)
                            .wrap(),
                    )
                    .child(
                        text(format!(
                            "{} doesn't have an email address yet",
                            state.profile.name
                        ))
                        .font(kit.ty.ui)
                        .color(kit.c.text_muted)
                        .wrap(),
                    )
                    .child(
                        Button::new("Create an email")
                            .variant(ButtonVariant::Submit)
                            .on_press(|s: &mut State| s.dialog = crate::app::Dialog::EmailPreview)
                            .build(kit)
                            .key("create-email")
                            .radius(24.0),
                    ),
            );
    }
    let panel = col()
        .key("activity")
        .role("complementary")
        .label("Activity")
        .h_full()
        .min_h(0.0)
        .px(16.0)
        .gap(16.0)
        .fill(kit.c.page)
        .child(identity)
        .child(tabs)
        .child(
            col()
                .key("activity-list")
                .pt(2.0)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(entries)
                .scroll_bar(kit),
        )
        .child(close);
    let panel = if state.dialog == crate::app::Dialog::AvatarMenu {
        panel.child(super::dialogs::profile_menu(state, kit).pin(
            Some(16.0),
            Some(208.0),
            Some(16.0),
            None,
        ))
    } else {
        panel
    };
    if handheld {
        panel.w_full().grow(1.0)
    } else {
        panel.w(layout.activity_width)
    }
}
