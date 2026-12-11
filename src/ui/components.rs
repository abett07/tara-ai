use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Kit, TextInput};

use crate::{
    app::State,
    services::{Role, STARTERS},
    theme::{BODY, ChatSurfaces, ShellLayout, TITLE},
    widgets::MessageSide,
};

pub fn message(
    key: impl Into<String>,
    role: &Role,
    body: &str,
    reacted: bool,
    kit: &Kit,
    layout: &ShellLayout,
) -> El {
    let (side, label) = match role {
        Role::User => (MessageSide::Outgoing, "You"),
        Role::Assistant => (MessageSide::Incoming, "Stillroom"),
    };
    let _ = label;
    crate::widgets::message_bubble_interactive(
        key,
        side,
        body,
        kit,
        if layout.handheld || layout.compact {
            0.86
        } else {
            0.90
        },
        reacted,
    )
}

pub fn starters(kit: &Kit, layout: &ShellLayout) -> El {
    col()
        .key("empty-chat")
        .grow(1.0)
        .min_h(0.0)
        .justify_center()
        .items_center()
        .child(
            col()
                .w_full()
                .max_w(560.0)
                .px(layout.gutter)
                .gap(10.0)
                .child(
                    text("What are you working on?")
                        .font(TITLE)
                        .color(kit.c.text_base)
                        .wrap(),
                )
                .child(
                    text("Write a message or try a sample prompt.")
                        .font(BODY)
                        .color(kit.c.text_muted)
                        .wrap(),
                )
                .child(
                    col().pt(10.0).gap(6.0).items_start().children(
                        STARTERS
                            .iter()
                            .enumerate()
                            .map(|(index, &(label, prompt))| {
                                Button::new(label)
                                    .variant(ButtonVariant::Outline)
                                    .control_size(ControlSize::ExtraLarge)
                                    .press_on_return(true)
                                    .on_press(move |state: &mut State| {
                                        state.send(prompt);
                                    })
                                    .build(kit)
                                    .key(format!("starter-{index}"))
                            }),
                    ),
                ),
        )
}

pub fn composer(state: &State, kit: &Kit, scroll_key: &str) -> El {
    let active = state.current().id;
    let send = {
        let scroll_key = scroll_key.to_owned();
        move |state: &mut State, tx: &mut Tx| {
            if state.send_draft() {
                tx.scroll_to_bottom_instant(&scroll_key);
            }
        }
    };

    let button = if state.busy() {
        Button::new("Stop")
            .variant(ButtonVariant::Outline)
            .control_size(ControlSize::ExtraLarge)
            .press_on_return(true)
            .on_press(State::stop)
            .build(kit)
            .key("stop")
    } else {
        Button::new("Send")
            .variant(ButtonVariant::Submit)
            .control_size(ControlSize::ExtraLarge)
            .press_on_return(true)
            .disabled(state.current().draft.text.trim().is_empty())
            .on_press(send.clone())
            .build(kit)
            .key("send")
    };

    let input_row = row()
        .key(format!("composer-{active}"))
        .w_full()
        .center_y()
        .gap(10.0)
        .padding(10.0)
        .radius(29.0)
        .fill(ChatSurfaces::new(kit).composer)
        .shadow(2.0, 10.0, kit.c.border_base)
        .child(
            crate::widgets::icon_action(&crate::widgets::PLUS, "Attach a text file to the draft")
                .on_press(move |_: &mut State, tx: &mut Tx| {
                    let options = rune::file_dialog::FileDialogOptions {
                        title: "Attach a UTF-8 text file".into(),
                        filters: vec![(
                            "Text".into(),
                            vec![
                                "txt".into(),
                                "md".into(),
                                "csv".into(),
                                "json".into(),
                                "log".into(),
                            ],
                        )],
                        ..Default::default()
                    };
                    tx.open_file(options, move |s: &mut State, result, _| {
                        if let Ok(Some(path)) = result {
                            s.attach_text_file(active, &path);
                        }
                    });
                })
                .build(kit)
                .key("attach-text")
                .size(24.0, 24.0),
        )
        .child(
            TextInput::new(&state.current().draft)
                .label("Message")
                .placeholder("Message")
                .plain()
                .text_style(BODY)
                .height(40.0)
                .width(None)
                .on_edit(move |state: &mut State| state.draft_for(active))
                .on_change(|state: &mut State, _| state.mark_dirty())
                .on_submit(send.clone())
                .on_key(State::on_key)
                .build(kit)
                .key("message-input")
                .grow(1.0)
                .min_w(0.0),
        )
        .child(if state.busy() || !state.current().draft.text.is_empty() {
            button
        } else {
            crate::widgets::icon_action(&crate::widgets::MIC, "Voice — UI preview only")
                .on_press(State::ui_only)
                .build(kit)
                .size(24.0, 24.0)
        });
    let mut wrapper = col().w_full().gap(6.0).instant_changes();
    if let Some(index) = state.current().reply_to {
        if let Some(original) = state.current().messages.get(index) {
            let excerpt: String = original
                .body
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .chars()
                .take(100)
                .collect();
            wrapper = wrapper.child(
                row()
                    .key("reply-preview")
                    .instant_changes()
                    .w_full()
                    .center_y()
                    .gap(10.0)
                    .padding(12.0)
                    .radius(16.0)
                    .fill(kit.c.layer_01)
                    .child(el().w(3.0).h(36.0).radius(2.0).fill(kit.c.bg_accent))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(3.0)
                            .child(
                                text(if original.role == Role::User {
                                    "Replying to you"
                                } else {
                                    "Replying to companion"
                                })
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base),
                            )
                            .child(
                                text(excerpt)
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted)
                                    .truncate(),
                            ),
                    )
                    .child(
                        crate::widgets::icon_action(kit.glyph.close, "Cancel reply")
                            .on_press(State::cancel_reply)
                            .build(kit)
                            .key("cancel-reply")
                            .instant_changes()
                            .size(30.0, 30.0),
                    ),
            );
        }
    }
    wrapper.child(input_row)
}
