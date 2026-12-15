use crate::widgets::{self, icon_action};
use rune::{El, ScrollSpec, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar};

use crate::{
    app::{MobilePane, State},
    services::Role,
    theme::ShellLayout,
};

use super::components::{composer, message, starters};

pub fn chat(state: &State, kit: &Kit, layout: &ShellLayout) -> El {
    let current = state.current();
    // F11: the demo external channel is a view-only transcript. Sending
    // stays explicitly unavailable instead of offering a live composer.
    let channel_view_only = state.is_demo() && current.title == "Garden club";
    let scroll_key = format!("transcript-{}", current.id);
    let content = if channel_view_only && current.messages.is_empty() {
        col()
            .key("channel-empty")
            .grow(1.0)
            .min_h(0.0)
            .justify_center()
            .items_center()
            .child(
                text("No channel messages in this preview.")
                    .role("status")
                    .font(kit.ty.body)
                    .color(kit.c.text_muted)
                    .wrap(),
            )
    } else if current.messages.is_empty() {
        starters(kit, layout)
    } else {
        let mut history = chat_column(layout)
            .px(if layout.handheld {
                16.0
            } else if layout.compact {
                14.0
            } else {
                22.0
            })
            .min_h(if layout.handheld { 766.0 } else { 818.0 })
            .justify_end()
            .pt(0.0)
            .pb(24.0)
            .gap(16.0)
            .children(current.messages.iter().enumerate().map(|(index, entry)| {
                let bubble = message(
                    format!("message-{index}"),
                    &entry.role,
                    &entry.body,
                    entry.reacted,
                    kit,
                    layout,
                    state.presentation.palette,
                );
                if let Some(original) = entry.reply_to.and_then(|i| current.messages.get(i)) {
                    let quote: String = original
                        .body
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ")
                        .chars()
                        .take(100)
                        .collect();
                    col()
                        .w_full()
                        .gap(5.0)
                        .child(
                            row().w_full().justify_end().child(
                                row()
                                    .max_w_frac(0.8)
                                    .padding(9.0)
                                    .radius(10.0)
                                    .fill(kit.c.layer_01)
                                    .gap(8.0)
                                    .child(el().w(3.0).h(32.0).radius(2.0).fill(kit.c.bg_accent))
                                    .child(
                                        col()
                                            .min_w(0.0)
                                            .gap(3.0)
                                            .child(
                                                text("Reply")
                                                    .font(kit.ty.small)
                                                    .color(kit.c.text_muted),
                                            )
                                            .child(
                                                text(quote)
                                                    .font(kit.ty.ui)
                                                    .color(kit.c.text_base)
                                                    .truncate(),
                                            ),
                                    ),
                            ),
                        )
                        .child(bubble)
                } else {
                    bubble
                }
            }));
        if let Some(part) = state.streaming_text() {
            history = history.child(if part.is_empty() {
                text("T.A.R.A. is thinking…")
                    .key("provider-loading")
                    .role("status")
                    .font(kit.ty.ui)
                    .color(kit.c.text_muted)
            } else {
                col()
                    .w_full()
                    .gap(6.0)
                    .child(message(
                        "provider-stream",
                        &Role::Assistant,
                        part,
                        false,
                        kit,
                        layout,
                        state.presentation.palette,
                    ))
                    .child(
                        text(format!(
                            "Streaming reply \u{b7} {} characters received",
                            part.chars().count()
                        ))
                        .key("streaming-status")
                        .role("status")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                    )
            });
        }
        col()
            .key(&scroll_key)
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .scroll(ScrollSpec::stick_bottom())
            .child(history)
            .scroll_bar(kit)
    };

    let float_control = |glyph: &'static rune::Icon, label: &'static str| {
        let control = if layout.compact {
            icon_action(glyph, &format!("{label} — UI preview only"))
                .on_press(move |s: &mut State| {
                    s.dialog = if label == "Call" {
                        crate::app::Dialog::CallPreview
                    } else {
                        crate::app::Dialog::InvitePreview
                    }
                })
                .build(kit)
                .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
        } else {
            Button::new(label)
                .label_with(move |style, ink| {
                    row()
                        .gap(7.0)
                        .center_y()
                        .child(rune::icon(glyph, 16.0).color(ink))
                        .child(text(label).font(style).color(ink))
                })
                .variant(ButtonVariant::Ghost)
                .help("UI preview only")
                .on_press(move |s: &mut State| {
                    s.dialog = if label == "Call" {
                        crate::app::Dialog::CallPreview
                    } else {
                        crate::app::Dialog::InvitePreview
                    }
                })
                .build(kit)
                .h(crate::theme::TOUCH_TARGET)
                .px(14.0)
        };
        control
            .key(if label == "Call" {
                "call-control"
            } else {
                "invite-control"
            })
            .radius(20.0)
            .fill(crate::theme::ChatSurfaces::new(kit).composer)
            .shadow(3.0, 18.0, kit.c.border_base)
    };
    let floating = row()
        .gap(8.0)
        .center_y()
        .child(float_control(&widgets::PHONE, "Call"))
        .child(float_control(&widgets::GIFT, "Invite"))
        .pin(None, Some(12.0), Some(12.0), None);
    let mut feedback = chat_column(layout).gap(4.0);
    for message in [state.storage_error.as_deref(), state.notice()]
        .into_iter()
        .flatten()
    {
        feedback = feedback.child(
            text(message)
                .role("alert")
                .w_full()
                .wrap()
                .font(kit.ty.ui)
                .color(kit.c.danger.fg),
        );
    }
    if state.live_allowed()
        && state.provider.live
        && !state.busy()
        && !state.can_retry_reply()
        && current
            .messages
            .last()
            .is_some_and(|m| m.role == Role::User)
    {
        feedback=feedback.child(text("Live Retry unavailable: previous dispatch may be uncertain. Review the prior response before sending new work.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
    }
    if state.can_retry_reply() {
        feedback = feedback.child(
            Button::new("Retry reply")
                .variant(ButtonVariant::Outline)
                .press_on_return(true)
                .on_press(State::retry)
                .build(kit)
                .key("retry-reply"),
        );
    }

    let owner = current.bot_id;
    let child = current.id;
    let mut links = col().key("thread-links").w_full().gap(4.);
    if let Some(parent) = current.parent_chat {
        if let Some(source) = state
            .conversations
            .iter()
            .find(|c| c.id == parent && c.bot_id == owner)
        {
            links = links.child(
                Button::new(if source.archived {
                    "Parent chat archived".into()
                } else {
                    format!("Return to {}", source.title)
                })
                .variant(ButtonVariant::Ghost)
                .disabled(source.archived)
                .on_press(move |s: &mut State| s.open_thread_parent(owner, child, parent))
                .build(kit)
                .key("thread-parent"),
            );
        }
    }
    let children: Vec<_> = state
        .conversations
        .iter()
        .filter(|c| c.parent_chat == Some(child) && c.bot_id == owner)
        .collect();
    let archived_children = children.iter().filter(|c| c.archived).count();
    let visible_children: Vec<_> = children
        .iter()
        .filter(|c| !c.archived)
        .rev()
        .take(5)
        .collect();
    for c in &visible_children {
        let id = c.id;
        links = links.child(
            Button::new(
                if c.title.starts_with("Side chat") || c.title.contains("(side chat") {
                    c.title.clone()
                } else {
                    format!("Side chat \u{b7} {}", c.title)
                },
            )
            .variant(ButtonVariant::Ghost)
            .on_press(move |s: &mut State| s.open_owned_chat(owner, id))
            .build(kit)
            .key(format!("thread-child-{id}")).h(crate::theme::TOUCH_TARGET),
        );
    }
    // The five-link cap and archived children were silent; say what is hidden.
    if children.len() > visible_children.len() {
        links = links.child(
            text(format!(
                "Showing {} of {} side chats \u{b7} {} archived \u{2014} search history for the rest",
                visible_children.len(),
                children.len(),
                archived_children
            ))
            .key("thread-children-summary")
            .role("status")
            .font(kit.ty.small)
            .color(kit.c.text_muted)
            .px(12.0)
            .wrap(),
        );
    }
    col()
        .key("chat")
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .fill(kit.c.page)
        // Gradient first so thread links paint above it, not faded under it.
        .child(
            el().h(85.0)
                .pin(Some(0.0), Some(0.0), Some(0.0), None)
                .linear_gradient(
                    std::f32::consts::PI,
                    [
                        (0.0, kit.c.page),
                        (
                            1.0,
                            rune::Color {
                                a: 0.0,
                                ..kit.c.page
                            },
                        ),
                    ],
                )
                .a11y_hidden(),
        )
        .child(links)
        .child(content)
        .child(
            col()
                .key("chat-feedback")
                .w_full()
                .items_center()
                .child(feedback),
        )
        .child(if channel_view_only {
            col()
                .key("channel-view-only")
                .w_full()
                .items_center()
                .child(
                    chat_column(layout)
                        .pt(8.0)
                        .pb(if layout.handheld { 11.0 } else { 14.0 })
                        .child(
                            row()
                                .key("channel-composer-disabled")
                                .role("status")
                                .w_full()
                                .center_y()
                                .padding(14.0)
                                .radius(24.0)
                                .fill(kit.c.layer_01)
                                .child(
                                    text("View only \u{b7} sending is unavailable in this channel preview.")
                                        .font(kit.ty.small)
                                        .color(kit.c.text_muted)
                                        .wrap(),
                                ),
                        ),
                )
        } else {
            col().w_full().items_center().child(
                chat_column(layout)
                    .pt(8.0)
                    .pb(if layout.handheld { 11.0 } else { 14.0 })
                    .child(composer(state, kit, &scroll_key)),
            )
        })
        .child(if current.messages.len() >= 4 {
            let jump_key = scroll_key.clone();
            row()
                .key("jump-to-latest-row")
                .justify_center()
                .child(
                    Button::new("Jump to latest")
                        .label_with(|style, ink| {
                            text("\u{2193}").font(style).color(ink)
                        })
                        .variant(ButtonVariant::Submit)
                        .press_on_return(true)
                        .help("Scroll to the newest message")
                        .on_press(move |_state: &mut State, tx: &mut Tx| {
                            tx.scroll_to_bottom_instant(&jump_key);
                        })
                        .build(kit)
                        .key("jump-to-latest")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                        .radius(22.0),
                )
                .pin(Some(0.0), None, Some(0.0), Some(96.0))
        } else {
            row().key("jump-to-latest-row")
        })
        .child(floating)
        .child(if layout.handheld || !state.show_activity {
            row()
                .justify_center()
                .child(
                    col()
                        .items_center()
                        .gap(2.0)
                        .child(
                            el().size(
                                state.presentation.avatar_scale.header(),
                                state.presentation.avatar_scale.header(),
                            )
                            .key("mobile-profile")
                            .role("button")
                            .label("Open companion profile")
                            .cursor(rune::Cursor::Pointer)
                            .on_press(|s: &mut State| {
                                s.section = None;
                                s.mobile_pane = MobilePane::Activity;
                                s.show_activity = true;
                            })
                            .child(widgets::framed_profile_avatar(
                                state,
                                state.presentation.avatar_scale.header(),
                                kit,
                            )),
                        )
                        .child(
                            text(format!(
                                "{} \u{b7} {}",
                                state.profile.name,
                                if state.provider.live {
                                    "Provider configured"
                                } else {
                                    "Local preview"
                                }
                            ))
                            .key("chat-connection-status")
                            .role("status")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted),
                        ),
                )
                .pin(Some(105.0), Some(12.0), Some(105.0), None)
        } else {
            col()
        })
        .child(if layout.handheld {
            icon_action(&widgets::MENU, "Open history")
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.open_mobile_history("open-history", tx);
                })
                .build(kit)
                .key("open-history")
                .size(44.0, 44.0)
                .radius(22.0)
                .fill(kit.c.bg_base)
                .absolute(12.0, 12.0)
                .child(
                    el().size(7.0, 7.0)
                        .radius(4.0)
                        .fill(kit.c.bg_accent)
                        .absolute(32.0, 5.0),
                )
        } else if !state.show_history {
            Button::new("Chats")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.show_history = true)
                .build(kit)
                .key("floating-chats")
                .h(crate::theme::TOUCH_TARGET)
                .radius(20.0)
                .fill(kit.c.layer_01)
                .absolute(12.0, 12.0)
        } else {
            col()
        })
}

fn chat_column(layout: &ShellLayout) -> El {
    col().w_full().max_w(780.0).px(layout.gutter)
}
