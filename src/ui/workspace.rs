use crate::{
    app::State,
    widgets::{self, icon_action},
    workspace::{Scope, Section},
};
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextInput};

pub fn page(state: &State, kit: &Kit, section: Section) -> El {
    let mut content = col().w_full().gap(12.0);
    if section == Section::Search {
        content = content.child(
            TextInput::new(&state.search)
                .label("Search messages and conversations")
                .placeholder("Search conversations and messages")
                .width(None)
                .height(44.0)
                .leading_icon(kit.glyph.search)
                .on_edit(|s: &mut State| &mut s.search)
                .on_key(State::on_key)
                .build(kit)
                .key("global-search-input"),
        );
        let query = state.search.text.trim().to_lowercase();
        let mut count = 0;
        if query.is_empty() {
            content = content.child(
                text("Recents")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_muted),
            );
        }
        for (index, chat) in state.conversations.iter().enumerate().rev() {
            if chat.bot_id != state.active_bot_id() || chat.archived {
                continue;
            }
            if query.is_empty() && count >= 6 {
                break;
            }
            let matching_message = chat
                .messages
                .iter()
                .find(|m| m.body.to_lowercase().contains(&query));
            if !chat.title.to_lowercase().contains(&query) && matching_message.is_none() {
                continue;
            }
            count += 1;
            let excerpt: String = matching_message
                .or_else(|| chat.messages.last())
                .map_or("", |m| m.body.as_str())
                .chars()
                .take(160)
                .collect();
            let title = chat.title.clone();
            content = content.child(
                Button::new(&chat.title)
                    .label_with(move |_, ink| {
                        col()
                            .w_full()
                            .gap(4.0)
                            .child(
                                text(&title)
                                    .font(rune::TextStyle::new(15.0, 500.0))
                                    .color(ink)
                                    .wrap(),
                            )
                            .child(
                                text(&excerpt)
                                    .font(rune::TextStyle::new(13.0, 400.0))
                                    .color(ink)
                                    .wrap(),
                            )
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.open_conversation(index))
                    .build(kit)
                    .key(format!("search-result-{index}"))
                    .w_full()
                    .min_h(60.0)
                    .justify_start()
                    .radius(14.0)
                    .fill(kit.c.layer_01),
            );
        }
        if count == 0 {
            content = content.child(
                text(if query.is_empty() {
                    "Enter a search term."
                } else {
                    "No matching conversations."
                })
                .font(kit.ty.body)
                .color(kit.c.text_muted),
            );
        }
    } else {
        content = content.child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    TextInput::new(&state.workspace_input)
                        .label("New item")
                        .placeholder("Write something…")
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.workspace_input)
                        .on_submit(|s: &mut State, _| s.add_workspace_item())
                        .build(kit)
                        .key("workspace-input")
                        .grow(1.0)
                        .min_w(0.0)
                        .h(crate::theme::TOUCH_TARGET),
                )
                .child(
                    Button::new("Add")
                        .disabled(state.workspace_input.text.trim().is_empty())
                        .on_press(State::add_workspace_item)
                        .build(kit)
                        .key("workspace-add")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        );
        let scope = Scope::new(state.active_bot_id(), &state.workspace_items);
        let agent = state
            .bots
            .iter()
            .find(|bot| bot.id == scope.bot)
            .map_or("Unknown agent", |bot| bot.profile.name.as_str());
        content = content.child(
            col()
                .w_full()
                .gap(2.0)
                .padding(12.0)
                .radius(12.0)
                .fill(kit.c.layer_01)
                .child(
                    text(format!("Agent workspace · {agent}"))
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(scope.summary())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                )
                .child(
                    text("Items are stored per agent. Switching agents shows a different workspace; nothing is shared or merged.")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap(),
                ),
        );
        let mut count = 0;
        for item in scope.section(section).collect::<Vec<_>>().into_iter().rev() {
            count += 1;
            let id = item.id;
            let mut line = row()
                .w_full()
                .center_y()
                .gap(10.0)
                .padding(12.0)
                .radius(14.0)
                .fill(kit.c.layer_01);
            if section == Section::Tasks {
                line = line.child(
                    Button::new(if item.done { "Done" } else { "To do" })
                        .pressed(item.done)
                        .on_press(move |s: &mut State| s.toggle_workspace_item(id))
                        .build(kit)
                        .key(format!("workspace-toggle-{id}"))
                        .min_w(crate::theme::TOUCH_TARGET)
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            line = line
                .child(
                    text(&item.body)
                        .font(kit.ty.body)
                        .color(kit.c.text_base)
                        .wrap()
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    icon_action(kit.glyph.close, "Remove local item")
                        .on_press(move |s: &mut State| s.remove_workspace_item(id))
                        .build(kit)
                        .key(format!("workspace-delete-{id}"))
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                );
            content = content.child(line);
        }
        if count == 0 {
            content = content.child(
                text(format!(
                    "No {} items for this agent yet. Add one above; other agents stay unaffected.",
                    section.title()
                ))
                .font(kit.ty.body)
                .color(kit.c.text_muted)
                .wrap(),
            );
        }
    }
    col()
        .key(format!("workspace-{}", section.key()))
        .role("main")
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .padding(24.0)
        .gap(20.0)
        .fill(kit.c.page)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text(section.title())
                        .font(rune::TextStyle::new(25.0, 600.0))
                        .color(kit.c.text_base)
                        .grow(1.0),
                )
                .child(
                    icon_action(&widgets::CHAT, "Return to chat")
                        .on_press(State::show_chat)
                        .build(kit)
                        .key("workspace-back")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                ),
        )
        .child(
            text(section.description())
                .font(kit.ty.body)
                .color(kit.c.text_muted)
                .wrap(),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content)
                .scroll_bar(kit),
        )
}
