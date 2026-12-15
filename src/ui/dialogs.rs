use rune::{El, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Dialog as KitDialog, Kit, ScrollBar, TextInput, root};

use crate::app::{Dialog, State};

/// Mail folder views (pure): label + honest status. No mail backend is
/// connected, so every folder states that instead of faking messages.
pub(crate) fn mail_folder_copy(view: usize) -> (&'static str, &'static str) {
    match view {
        1 => (
            "Sent",
            "Nothing has been sent. Sending needs a connected email service and a companion address.",
        ),
        2 => (
            "Drafts",
            "Local drafts only. A draft saved here stays on this device and is never sent.",
        ),
        3 => (
            "Compose",
            "Write a local draft below. It cannot be sent until an email service is connected.",
        ),
        _ => (
            "Inbox",
            "No inbox yet. Connect an email service in Connectors to enable receiving mail. Local deadline reminders keep working without it.",
        ),
    }
}

pub fn overlays(body: El, state: &State, kit: &Kit, width: f32) -> El {
    let dialog_width = (width - 30.0).clamp(260.0, 460.0);
    let mut layer = Vec::new();
    let cancel = || {
        Button::new("Cancel")
            .press_on_return(true)
            .on_press(State::close_dialog)
            .build(kit)
            .key("dialog-cancel")
            .h(crate::theme::TOUCH_TARGET)
    };
    match state.dialog {
        Dialog::None => return body,
        Dialog::Soul => return super::intelligence::soul(state, kit),
        Dialog::Memories => return super::intelligence::memories(state, kit),
        Dialog::ContextTrace => return super::intelligence::trace(state, kit),
        Dialog::Bots => return super::bots::directory(state, kit),
        Dialog::Marketplace => return super::catalog::marketplace(state, kit),
        Dialog::MarketplaceDivisions => return super::catalog::divisions(kit),
        Dialog::TemplateReview(index) => return super::catalog::review(index, kit),
        Dialog::CreateBot | Dialog::EditBot => return super::bots::create(state, kit),
        Dialog::AgentBuilder | Dialog::AgentBuilderReview => {
            return super::bots::builder(state, kit, width);
        }
        Dialog::GroupDiscussions => return super::bots::discussions(state, kit),
        Dialog::BotDetails => return super::bots::details(state, kit),
        Dialog::BotComputer => return super::bots::computer(state, kit, width),
        Dialog::BotRoutine => return super::bots::routine(state, kit),
        Dialog::AvatarStudio => return avatar_studio(state, kit, width),
        Dialog::CallPreview => return call_preview(state, kit),
        Dialog::Settings => return settings_page(state, kit, width),
        Dialog::AppearanceSettings => {
            return settings_subpage("Appearance", presentation_settings(state, kit), kit, width);
        }
        Dialog::DataControls => {
            return settings_subpage("Data controls", data_controls(state, kit), kit, width);
        }
        Dialog::ArchivedChats => {
            return settings_subpage(
                "Archived conversations",
                archived_chats(state, kit),
                kit,
                width,
            );
        }
        Dialog::AvatarMenu => return body,
        Dialog::AttachMenu => {
            let bot = state.active_bot_id();
            let chat = state.current().id;
            KitDialog::new("attachment-menu","Add to conversation").open(true).fit().width(dialog_width).on_close(State::close_dialog)
                .child(text("Choose a file or browse the selected agent's library. Text is added to your draft for review before Send.").font(kit.ty.small).color(kit.c.text_muted).wrap())
                .child(Button::new("Attach text file").on_press(move|s:&mut State,tx:&mut rune::Tx|{
                    s.close_dialog();
                    tx.open_file(super::library::file_options(false),move|s:&mut State,result,_|{if s.active_bot_id()==bot&&s.current().id==chat&&let Ok(Some(path))=result{s.attach_text_file(chat,&path);}});
                }).build(kit).key("attachment-file").h(crate::theme::TOUCH_TARGET))
                .child(Button::new("Browse Files and Media").on_press(State::open_library).build(kit).key("attachment-library").h(crate::theme::TOUCH_TARGET))
                .footer(cancel()).build(kit,&mut layer);
        }
        Dialog::CreateSpace => {
            KitDialog::new("create-space-dialog", "Create a space")
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(
                    text("Give your new space a name.")
                        .font(kit.ty.body)
                        .color(kit.c.text_muted),
                )
                .child(
                    TextInput::new(&state.workspace_input)
                        .label("Space name")
                        .placeholder("New space")
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.workspace_input)
                        .on_submit(|s: &mut State, _| s.finish_space())
                        .height(crate::theme::TOUCH_TARGET)
                        .build(kit)
                        .key("space-name"),
                )
                .child(
                    text(state.settings_error.as_deref().unwrap_or(""))
                        .font(kit.ty.small)
                        .color(kit.c.danger.fg)
                        .wrap(),
                )
                .footer(
                    row().gap(8.0).justify_end().child(cancel()).child(
                        Button::new("Create")
                            .on_press(State::finish_space)
                            .build(kit)
                            .key("space-save"),
                    ),
                )
                .build(kit, &mut layer);
        }
        Dialog::AppMenu => return body,
        Dialog::Shortcuts => {
            return col()
                .w_full()
                .h_full()
                .fill(kit.c.page)
                .items_center()
                .scroll(rune::ScrollSpec::default())
                .child(
                    col()
                        .w_full()
                        .max_w(620.0)
                        .padding(20.0)
                        .gap(16.0)
                        .child(shortcut_panel(kit, (width - 40.0).min(580.0))),
                );
        }
        Dialog::EditProfile => {
            let content = col()
                .w(300.0_f32.min(width - 32.0))
                .padding(16.0)
                .gap(14.0)
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .child(
                            text("Edit name")
                                .font(rune::TextStyle::new(18.0, 600.0))
                                .color(kit.c.text_base)
                                .grow(1.0),
                        )
                        .child(
                            crate::widgets::icon_action(kit.glyph.close, "Close")
                                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                    s.close_dialog();
                                    tx.focus_when_shown("edit-avatar", true);
                                })
                                .build(kit)
                                .key("profile-name-close")
                                .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                        ),
                )
                .child(
                    TextInput::new(&state.profile_draft)
                        .label("Display name")
                        .placeholder("Companion name")
                        .width(None)
                        .height(44.0)
                        .on_edit(|s: &mut State| &mut s.profile_draft)
                        .on_submit(|s: &mut State, _| s.save_profile_name())
                        .build(kit)
                        .key("profile-name-input"),
                )
                .child(
                    row().w_full().justify_end().gap(8.0).child(cancel()).child(
                        Button::new("Save")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_profile_name)
                            .build(kit)
                            .key("profile-name-save")
                            .h(crate::theme::TOUCH_TARGET)
                            .radius(20.0),
                    ),
                );
            layer.push(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .on_press(State::close_dialog),
            );
            layer.push(rune_kit::popover::anchored(
                kit,
                rune_kit::popover::raised(kit, content, 20.0),
                "edit-avatar",
                rune_kit::Placement::BottomEnd,
                8.0,
            ));
        }
        Dialog::VoicePreview => {
            let (status, detail_text) = match state.mic_capture_state {
                1 => (
                    "Microphone unavailable",
                    "No audio provider is connected, so no capture started and nothing was recorded. Connect an audio provider to enable voice input.",
                ),
                2 => (
                    "Permission not requested",
                    "T.A.R.A. has not asked for microphone permission. When a provider is connected, permission is requested only after you tap Check microphone, and recording never starts silently.",
                ),
                _ => (
                    "Microphone idle",
                    "Voice input is not recording. Checking the microphone does not start capture.",
                ),
            };
            KitDialog::new("mic-capture", "Voice input")
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(
                    col()
                        .w_full()
                        .gap(10.0)
                        .key("mic-capture-states")
                        .child(
                            text(status)
                                .role("status")
                                .key("mic-status")
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base)
                                .wrap(),
                        )
                        .child(
                            text(detail_text)
                                .font(kit.ty.body)
                                .color(kit.c.text_muted)
                                .wrap(),
                        )
                        .child(
                            col()
                                .w_full()
                                .gap(8.0)
                                .child(
                                    Button::new("Check microphone")
                                        .variant(ButtonVariant::Outline)
                                        .press_on_return(true)
                                        .on_press(|s: &mut State| s.mic_capture_state = 1)
                                        .build(kit)
                                        .key("mic-check")
                                        .h(crate::theme::TOUCH_TARGET)
                                        .grow(1.0),
                                )
                                .child(
                                    Button::new("Permission info")
                                        .variant(ButtonVariant::Ghost)
                                        .press_on_return(true)
                                        .on_press(|s: &mut State| s.mic_capture_state = 2)
                                        .build(kit)
                                        .key("mic-permission-info")
                                        .h(crate::theme::TOUCH_TARGET)
                                        .grow(1.0),
                                )
                                .child(
                                    Button::new("Reset")
                                        .variant(ButtonVariant::Ghost)
                                        .press_on_return(true)
                                        .on_press(|s: &mut State| s.mic_capture_state = 0)
                                        .build(kit)
                                        .key("mic-reset")
                                        .h(crate::theme::TOUCH_TARGET),
                                ),
                        ),
                )
                .footer(row().justify_end().child(cancel()))
                .build(kit, &mut layer);
        }
        Dialog::EmailPreview | Dialog::InvitePreview | Dialog::WalletPreview => {
            let (title, message) = match state.dialog {
                Dialog::InvitePreview => (
                    "Invite",
                    "Invitations require a connected account service. Nothing has been sent.",
                ),
                Dialog::WalletPreview => (
                    "Wallet & purchases",
                    "No payment method is connected and no card details are collected here. Purchases stay unavailable until a wallet provider is connected; nothing can be charged from this app today.",
                ),
                _ => (
                    "Create an email",
                    "Your companion does not have an email address yet. Connect an email service to enable inbox functionality.",
                ),
            };
            KitDialog::new("integration-preview", title)
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(if state.dialog == Dialog::EmailPreview {
                    let mut mail = col().w_full().gap(10.0).key("mail-surface");
                    let mut folders = row().w_full().gap(8.0);
                    for (idx, label) in ["Inbox", "Sent", "Drafts", "Compose"]
                        .into_iter()
                        .enumerate()
                    {
                        folders = folders.child(
                            Button::new(label)
                                .pressed(state.mail_view == idx)
                                .variant(ButtonVariant::Ghost)
                                .press_on_return(true)
                                .on_press(move |s: &mut State| s.mail_view = idx)
                                .build(kit)
                                .key(format!("mail-folder-{idx}"))
                                .h(crate::theme::TOUCH_TARGET)
                                .radius(20.0)
                                .grow(1.0),
                        );
                    }
                    let (folder_title, folder_copy) = mail_folder_copy(state.mail_view);
                    mail = mail
                        .child(folders)
                        .child(
                            text(folder_title)
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base),
                        )
                        .child(
                            text(folder_copy)
                                .key("mail-folder-status")
                                .role("status")
                                .font(kit.ty.body)
                                .color(kit.c.text_muted)
                                .wrap(),
                        );
                    if state.mail_view >= 2 {
                        mail = mail
                            .child(
                                TextInput::new(&state.mail_draft)
                                    .label("Local mail draft")
                                    .placeholder("Write a local draft (not sent)")
                                    .width(None)
                                    .on_edit(|s: &mut State| {
                                        s.mail_draft_saved = false;
                                        &mut s.mail_draft
                                    })
                                    .height(crate::theme::TOUCH_TARGET)
                                    .build(kit)
                                    .key("mail-draft")
                                    .h(crate::theme::TOUCH_TARGET),
                            )
                            .child(
                                row()
                                    .gap(8.0)
                                    .child(
                                        Button::new("Save local draft")
                                            .variant(ButtonVariant::Outline)
                                            .press_on_return(true)
                                            .disabled(state.mail_draft.text.trim().is_empty())
                                            .on_press(|s: &mut State| s.mail_draft_saved = true)
                                            .build(kit)
                                            .key("mail-draft-save")
                                            .h(crate::theme::TOUCH_TARGET),
                                    )
                                    .child(
                                        Button::new("Discard draft")
                                            .variant(ButtonVariant::Ghost)
                                            .press_on_return(true)
                                            .on_press(|s: &mut State| {
                                                s.mail_draft = Default::default();
                                                s.mail_draft_saved = false;
                                            })
                                            .build(kit)
                                            .key("mail-draft-discard")
                                            .h(crate::theme::TOUCH_TARGET),
                                    ),
                            );
                        if state.mail_draft_saved {
                            mail = mail.child(
                                text("Local draft saved on this device. It has not been sent.")
                                    .key("mail-draft-saved")
                                    .role("status")
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted)
                                    .wrap(),
                            );
                        }
                    }
                    mail
                } else {
                    col().child(
                        text(message)
                            .font(kit.ty.body)
                            .color(kit.c.text_muted)
                            .wrap(),
                    )
                })
                .footer(row().gap(8.0).justify_end().child(cancel()).child(
                    if state.dialog == Dialog::EmailPreview {
                        Button::new("Open Connectors")
                            .variant(ButtonVariant::Submit)
                            .on_press(|s: &mut State| {
                                s.dialog = Dialog::None;
                                s.open_section(crate::workspace::Section::Connectors);
                            })
                            .build(kit)
                            .key("email-open-connectors")
                            .h(crate::theme::TOUCH_TARGET)
                    } else {
                        col()
                    },
                ))
                .build(kit, &mut layer);
        }
        Dialog::PersonalEdit | Dialog::PlanEdit => {
            let plan = state.dialog == Dialog::PlanEdit;
            let title = if plan {
                "Create ordered plan"
            } else if state.personal_edit.is_some() {
                "Edit personal context"
            } else {
                "Add personal preference"
            };
            let mut fields = col().w_full().gap(10.0);
            if plan {
                if let Some(goal) = &state.personal_edit {
                    fields = fields.child(text(&goal.body).font(kit.ty.ui_medium).wrap());
                }
                fields=fields.child(text("Enter ordered steps separated by |. Use note:, checklist:, reason:, read-library:, open-web:, read-web:, open-app:, mcp-list:, mcp-call:, or delegate:. Each step requires separate approval. A delegate step is handoff only.").font(kit.ty.small).color(kit.c.text_muted).wrap());
            } else {
                fields = fields.child(
                    text("Private by default. Editing invalidates existing sharing grants.")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap(),
                );
            }
            if plan {
                fields = fields
                    .child(
                        text("Workflow starters · editable local plans, not external integrations")
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap(),
                    )
                    .child(
                        col()
                            .h(128.)
                            .scroll(rune::ScrollSpec::default())
                            .gap(4.)
                            .children(crate::workflows::STARTERS.iter().enumerate().map(
                                |(i, starter)| {
                                    col()
                                        .w_full()
                                        .gap(2.)
                                        .child(
                                            Button::new(starter.name)
                                                .variant(ButtonVariant::Ghost)
                                                .on_press(move |s: &mut State| {
                                                    s.use_workflow_starter(i)
                                                })
                                                .build(kit)
                                                .key(format!("workflow-starter-{i}"))
                                                .justify_start(),
                                        )
                                        .child(
                                            text(starter.detail)
                                                .font(kit.ty.small)
                                                .color(kit.c.text_muted)
                                                .wrap(),
                                        )
                                },
                            )),
                    );
            }
            fields = fields.child(
                TextInput::new(&state.personal_input)
                    .label(if plan {
                        "Plan steps"
                    } else {
                        "Personal context"
                    })
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.personal_input)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(kit)
                    .key("personal-input"),
            );
            if let Some(error) = &state.personal_error {
                fields = fields.child(text(error).color(kit.c.danger.fg).wrap());
            }
            KitDialog::new("personal-dialog", title)
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(fields)
                .footer(
                    row().gap(8.0).justify_end().child(cancel()).child(
                        Button::new("Save")
                            .on_press(move |s: &mut State| {
                                if plan {
                                    s.save_plan()
                                } else {
                                    s.save_personal()
                                }
                            })
                            .build(kit)
                            .key("personal-save"),
                    ),
                )
                .build(kit, &mut layer);
        }
        Dialog::GoalCategory => {
            KitDialog::new(
                "goal-category-dialog",
                format!("Create a {} goal", state.goal_category),
            )
            .open(true)
            .fit()
            .width(dialog_width)
            .on_close(State::close_dialog)
            .child(
                text("What would you like to accomplish?")
                    .font(kit.ty.body)
                    .color(kit.c.text_muted),
            )
            .child(
                TextInput::new(&state.workspace_input)
                    .label("Goal")
                    .placeholder("Tell me what you want to achieve")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.workspace_input)
                    .on_submit(|s: &mut State, _| s.finish_goal())
                    .height(crate::theme::TOUCH_TARGET)
                    .build(kit)
                    .key("goal-input"),
            )
            .child(
                text(state.personal_error.as_deref().unwrap_or(""))
                    .font(kit.ty.small)
                    .color(kit.c.danger.fg)
                    .wrap(),
            )
            .footer(
                row().gap(8.0).justify_end().child(cancel()).child(
                    Button::new("Create goal")
                        .on_press(State::finish_goal)
                        .build(kit)
                        .key("goal-save"),
                ),
            )
            .build(kit, &mut layer);
        }
        Dialog::FeedPrompt => {
            KitDialog::new("feed-prompt-dialog", "Edit feed prompt")
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(
                    TextInput::new(&state.feed_draft)
                        .label("Your feed prompt")
                        .width(None)
                        .on_edit(|s: &mut State| &mut s.feed_draft)
                        .on_submit(|s: &mut State, _| s.save_feed_prompt())
                        .height(crate::theme::TOUCH_TARGET)
                        .build(kit)
                        .key("feed-prompt-input"),
                )
                .footer(
                    row().gap(8.0).justify_end().child(cancel()).child(
                        Button::new("Save")
                            .on_press(State::save_feed_prompt)
                            .build(kit)
                            .key("feed-prompt-save"),
                    ),
                )
                .build(kit, &mut layer);
        }
        Dialog::ProviderSettings => {
            let mut fields = col()
                .w_full()
                .padding(16.0)
                .gap(12.0)
                .child(
                    text("Provider")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    row()
                        .gap(8.0)
                        .child(
                            Button::new("Offline mock")
                                .pressed(!state.settings.live)
                                .on_press(|state: &mut State| {
                                    state.select_provider_mode(false, false)
                                })
                                .build(kit)
                                .key("provider-mock"),
                        )
                        .child(
                            Button::new("OpenAI-compatible")
                                .disabled(!state.live_allowed())
                                .pressed(state.settings.live && !state.settings.chatgpt)
                                .on_press(|state: &mut State| {
                                    state.select_provider_mode(true, false)
                                })
                                .build(kit)
                                .key("provider-live"),
                        ),
                )
                .child(
                    Button::new("ChatGPT subscription")
                        .disabled(!state.live_allowed())
                        .pressed(state.settings.chatgpt)
                        .on_press(|s: &mut State| s.select_provider_mode(true, true))
                        .build(kit)
                        .key("provider-chatgpt"),
                );
            if !state.live_allowed() {
                fields=fields.child(text("Demo and temporary sessions are offline only. Open a saved workspace to connect a live provider.").font(kit.ty.small).color(kit.c.text_muted).wrap());
            }
            if state.settings.chatgpt {
                use crate::services::chatgpt::runtime::Action;
                fields = fields.child(
                    Button::new("View ChatGPT plan usage")
                        .variant(ButtonVariant::Ghost)
                        .disabled(!state.live_allowed())
                        .on_press(State::open_chatgpt_usage)
                        .build(kit)
                        .key("chatgpt-usage"),
                );
                fields=fields.child(text("Use your eligible ChatGPT plan. Sign-in opens the official system browser. No API-key fallback.").font(kit.ty.small).color(kit.c.text_muted).wrap());
                if state.auth_busy() {
                    if state.auth_cancellable() {
                        fields = fields.child(
                            Button::new("Cancel account operation")
                                .variant(ButtonVariant::Outline)
                                .on_press(State::cancel_auth)
                                .build(kit)
                                .key("chatgpt-cancel"),
                        );
                    }
                } else {
                    fields = fields.child(
                        Button::new("Continue with ChatGPT")
                            .on_press(|s: &mut State| s.start_auth(Action::SignIn(None)))
                            .build(kit)
                            .key("chatgpt-connect"),
                    );
                    for (i, account) in state.auth_accounts.iter().enumerate() {
                        let mut entry = col().gap(3.0).w_full().child(
                            text(account.label())
                                .font(kit.ty.small)
                                .color(kit.c.text_base)
                                .wrap(),
                        );
                        let id = account.client_id.clone();
                        let chosen = state.settings.chatgpt_client.as_deref() == Some(&id);
                        let mut actions = row().gap(5.0);
                        if account.signed_in && account.plan {
                            let id = id.clone();
                            actions = actions.child(
                                Button::new(if chosen {
                                    "Selected · refresh"
                                } else {
                                    "Use account"
                                })
                                .pressed(chosen)
                                .on_press(move |s: &mut State| {
                                    s.start_auth(Action::Select(id.clone()))
                                })
                                .build(kit)
                                .key(format!("chatgpt-use-{i}")),
                            );
                        }
                        let reauth = id.clone();
                        actions = actions.child(
                            Button::new("Continue")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |s: &mut State| {
                                    s.start_auth(Action::SignIn(Some(reauth.clone())))
                                })
                                .build(kit)
                                .key(format!("chatgpt-reauth-{i}")),
                        );
                        if account.signed_in || account.reconciliation_required {
                            actions = actions.child(
                                Button::new("Sign out")
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(move |s: &mut State| {
                                        s.start_auth(Action::SignOut(id.clone()))
                                    })
                                    .build(kit)
                                    .key(format!("chatgpt-signout-{i}")),
                            );
                        }
                        entry = entry.child(actions);
                        fields = fields.child(entry);
                    }
                }
                if let Some(notice) = &state.auth_notice {
                    fields = fields.child(
                        text(notice)
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap(),
                    );
                }
                if !state.auth_models.is_empty() {
                    fields = fields.child(
                        text("Available models (select or enter exact ID below)")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap(),
                    );
                    // Model field accepts every catalog slug, even if the first six shortcuts are shown.
                    for (i, model) in state.auth_models.iter().take(6).enumerate() {
                        let slug = model.slug.clone();
                        fields = fields.child(
                            Button::new(format!("{} · {}", model.label, model.slug))
                                .pressed(state.settings.model.text == model.slug)
                                .on_press(move |s: &mut State| s.choose_chatgpt_model(&slug))
                                .build(kit)
                                .key(format!("chatgpt-model-{i}")),
                        );
                    }
                    fields = fields.child(
                        text(
                            state
                                .auth_models
                                .iter()
                                .map(|m| m.slug.as_str())
                                .collect::<Vec<_>>()
                                .join(", "),
                        )
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap(),
                    );
                }
            } else {
                fields=fields.child(text("Base URL").font(kit.ty.ui_medium).color(kit.c.text_base))
                    .child(TextInput::new(&state.settings.base_url).label("Provider base URL").width(None)
                        .on_edit(|state:&mut State|&mut state.settings.base_url).height(crate::theme::TOUCH_TARGET).build(kit).key("provider-url"))
                    .child(text("Live requests send the current conversation and its bot instructions to that provider. Set STILLROOM_API_KEY before launch. Custom endpoints require a matching STILLROOM_API_BASE_URL.").font(kit.ty.ui).color(kit.c.text_muted).w_full().wrap());
            }
            fields = fields
                .child(
                    text("Model ID")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    TextInput::new(&state.settings.model)
                        .label("Provider model ID")
                        .width(None)
                        .placeholder("Model name supplied by your provider")
                        .on_edit(|state: &mut State| &mut state.settings.model)
                        .height(crate::theme::TOUCH_TARGET)
                        .build(kit)
                        .key("provider-model"),
                );
            if let Some(error) = &state.settings_error {
                fields = fields.child(
                    text(error)
                        .role("alert")
                        .font(kit.ty.ui)
                        .color(kit.c.danger.fg)
                        .w_full()
                        .wrap(),
                );
            }
            KitDialog::new("provider-dialog", "Provider settings")
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(fields)
                .footer(
                    row().gap(8.0).justify_end().child(cancel()).child(
                        Button::new("Save settings")
                            .variant(ButtonVariant::Submit)
                            .press_on_return(true)
                            .on_press(State::save_settings)
                            .build(kit)
                            .key("save-settings"),
                    ),
                )
                .build(kit, &mut layer);
        }
        Dialog::Rename(_) => {
            KitDialog::new("rename-dialog", "Rename conversation")
                .open(true)
                .fit()
                .width(dialog_width)
                .on_close(State::close_dialog)
                .child(
                    TextInput::new(&state.rename)
                        .label("Conversation name")
                        .width(None)
                        .on_edit(|state: &mut State| &mut state.rename)
                        .on_submit(|state: &mut State, _| state.commit_rename())
                        .height(crate::theme::TOUCH_TARGET)
                        .build(kit)
                        .key("rename-input"),
                )
                .footer(
                    row().gap(8.0).justify_end().child(cancel()).child(
                        Button::new("Rename")
                            .variant(ButtonVariant::Submit)
                            .press_on_return(true)
                            .disabled(state.rename.text.trim().is_empty())
                            .on_press(State::commit_rename)
                            .build(kit)
                            .key("confirm-rename"),
                    ),
                )
                .build(kit, &mut layer);
        }
        Dialog::MessageActions(index) => {
            let Some(message) = state.current().messages.get(index) else {
                return body;
            };
            let content = message.body.clone();
            let reacted = message.reacted;
            let menu = col()
                .w(208.0)
                .padding(6.0)
                .gap(2.0)
                .child(
                    menu_row("Reply", &crate::widgets::REPLY, kit)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.reply_to_message(index);
                            tx.focus_when_shown("message-input", true);
                        })
                        .build(kit)
                        .key("message-reply")
                        .w_full()
                        .h(crate::theme::TOUCH_TARGET)
                        .justify_start(),
                )
                .child(
                    menu_row("Copy", kit.glyph.copy, kit)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            tx.copy(&content);
                            s.close_dialog();
                        })
                        .build(kit)
                        .key("message-copy")
                        .w_full()
                        .h(crate::theme::TOUCH_TARGET)
                        .justify_start(),
                )
                .child(
                    menu_row(
                        if reacted { "Remove reaction" } else { "React" },
                        &crate::widgets::SMILE,
                        kit,
                    )
                    .on_press(move |s: &mut State| {
                        s.toggle_message_reaction(index);
                        s.close_dialog();
                    })
                    .build(kit)
                    .key("message-react")
                    .w_full()
                    .h(crate::theme::TOUCH_TARGET)
                    .justify_start(),
                )
                .child(crate::widgets::horizontal_rule(kit))
                .child(
                    menu_row("Save to Collections", &crate::widgets::FOLDER, kit)
                        .on_press(move |s: &mut State| {
                            s.collect_message(index, crate::workspace::Section::Collections)
                        })
                        .build(kit)
                        .key("message-collect")
                        .w_full()
                        .h(crate::theme::TOUCH_TARGET)
                        .justify_start(),
                )
                .child(
                    menu_row("Create task", &crate::widgets::CHECK, kit)
                        .on_press(move |s: &mut State| {
                            s.collect_message(index, crate::workspace::Section::Tasks)
                        })
                        .build(kit)
                        .key("message-task")
                        .w_full()
                        .h(crate::theme::TOUCH_TARGET)
                        .justify_start(),
                );
            layer.push(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .on_press(State::close_dialog),
            );
            layer.push(rune_kit::popover::anchored(
                kit,
                rune_kit::popover::raised(kit, menu, 16.0),
                &format!("message-{index}-more"),
                rune_kit::Placement::BottomStart,
                5.0,
            ));
        }
        Dialog::Delete(_) => {
            KitDialog::new("delete-dialog", "Delete conversation?")
                .open(true).fit().width(dialog_width).on_close(State::close_dialog)
                .description("This permanently removes the conversation, messages, and draft from this workspace.")
                .footer(row().gap(8.0).justify_end()
                    .child(cancel())
                    .child(Button::new("Delete conversation").variant(ButtonVariant::Danger)
                        .press_on_return(true).on_press(State::confirm_delete)
                        .build(kit).key("confirm-delete")))
                .build(kit, &mut layer);
        }
    }
    root(body, layer)
}

pub fn profile_menu(state: &State, kit: &Kit) -> El {
    let mut controls = col()
        .w_full()
        .gap(4.0)
        .child(
            Button::new("Change avatar")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.open_avatar_studio();
                    tx.focus_when_shown("avatar-tab-0", true);
                })
                .build(kit)
                .key("avatar-change")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Edit name")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::edit_profile)
                .build(kit)
                .key("avatar-name")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Change voice")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(|s: &mut State| s.dialog = Dialog::VoicePreview)
                .build(kit)
                .key("avatar-voice")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new(if state.profile.pixels.is_some() {
                "Export avatar image"
            } else {
                "Export unavailable · save a preset or choose an image"
            })
            .disabled(state.profile.pixels.is_none())
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                if let Some(pixels) = s.profile.pixels.as_ref() {
                    if let Some((w, h, bytes)) = pixels.to_rgba() {
                        tx.save_file(
                            rune::file_dialog::FileDialogOptions {
                                title: "Export avatar image".into(),
                                file_name: Some("avatar.png".into()),
                                filters: vec![("PNG".into(), vec!["png".into()])],
                                ..Default::default()
                            },
                            move |s: &mut State, res, _| {
                                if let Ok(Some(path)) = res {
                                    if image::save_buffer_with_format(
                                        path,
                                        &bytes,
                                        w,
                                        h,
                                        image::ColorType::Rgba8,
                                        image::ImageFormat::Png,
                                    )
                                    .is_ok()
                                    {
                                        s.close_dialog();
                                    } else {
                                        s.settings_error =
                                            Some("Could not save avatar image.".into());
                                    }
                                }
                            },
                        );
                    }
                } else {
                    s.settings_error =
                        Some("Choose your own avatar image before exporting.".into());
                }
            })
            .build(kit)
            .key("avatar-share")
            .h(crate::theme::TOUCH_TARGET)
            .justify_start(),
        )
        .child(
            Button::new("Reset avatar")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::reset_avatar)
                .build(kit)
                .key("avatar-reset")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        );
    if let Some(err) = &state.settings_error {
        controls = controls.child(text(err).font(kit.ty.ui).color(kit.c.danger.fg).wrap());
    }
    controls
        .padding(10.0)
        .radius(18.0)
        .fill(kit.c.layer_02)
        .shadow(6.0, 18.0, kit.c.border_base)
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.close_dialog();
                    tx.focus_when_shown("edit-avatar", true);
                })
                .build(kit)
                .key("dialog-cancel")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .key("avatar-menu-dialog")
        .modal_tx(true, |s: &mut State, tx: &mut rune::Tx| {
            s.close_dialog();
            tx.focus_when_shown("edit-avatar", true);
        })
}

pub fn app_menu(state: &State, kit: &Kit) -> El {
    let menu = col()
        .gap(3.0)
        .padding(9.0)
        .radius(14.0)
        .fill(kit.c.layer_02)
        .shadow(5.0, 18.0, kit.c.border_base)
        .child(
            Button::new("Bots")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::open_bots)
                .build(kit)
                .key("menu-bots")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Library")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::open_library)
                .build(kit)
                .key("menu-library")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Spaces")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(|s: &mut State| {
                    s.close_dialog();
                    s.open_section(crate::workspace::Section::Spaces);
                })
                .build(kit)
                .key("menu-spaces")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Connectors")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::open_connectors)
                .build(kit)
                .key("menu-connectors")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Keyboard shortcuts")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::open_shortcuts)
                .build(kit)
                .key("menu-shortcuts")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new(format!("Appearance · {}", state.appearance.label()))
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::cycle_theme)
                .build(kit)
                .key("menu-appearance")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Settings")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(State::open_settings)
                .build(kit)
                .key("menu-settings")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        )
        .child(
            Button::new("Close")
                .variant(ButtonVariant::Ghost)
                .press_on_return(true)
                .on_press(|s: &mut State, tx: &mut rune::Tx| {
                    s.close_dialog();
                    tx.focus_when_shown("app-menu", true);
                })
                .build(kit)
                .key("menu-close")
                .h(crate::theme::TOUCH_TARGET)
                .justify_start(),
        );
    menu.key("app-menu-popover")
        .modal_tx(true, |s: &mut State, tx: &mut rune::Tx| {
            s.close_dialog();
            tx.focus_when_shown("app-menu", true);
        })
}

fn menu_row(label: &str, glyph: &'static rune::Icon, _kit: &Kit) -> Button {
    let name = label.to_owned();
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .label_with(move |style, ink| {
            row()
                .center_y()
                .gap(11.0)
                .child(rune::icon(glyph, 17.0).color(ink))
                .child(text(&name).font(style).color(ink))
        })
}
/// Honest unavailable row: visible, labelled, disabled. Never implies a
/// connected account, stored secret, device, or payment method exists.
fn honest_row(
    label: &str,
    detail: &str,
    value: &str,
    glyph: &'static rune::Icon,
    k: &Kit,
) -> Button {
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
                .child(rune::icon(glyph, 17.0).color(ink))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(text(&name).font(style).color(ink).wrap())
                        .child(
                            text(&detail)
                                .font(rune::TextStyle::new(12.5, 400.0))
                                .color(muted)
                                .wrap(),
                        ),
                )
                .child(
                    text(&value)
                        .font(rune::TextStyle::new(12.5, 500.0))
                        .color(muted),
                )
        })
}
fn setting_row(title: &str, detail: &str, k: &Kit) -> El {
    col()
        .w_full()
        .gap(3.0)
        .child(
            text(title)
                .font(rune::TextStyle::new(16.0, 500.0))
                .color(k.c.text_base),
        )
        .child(text(detail).font(k.ty.small).color(k.c.text_muted).wrap())
}
fn settings_page(state: &State, k: &Kit, width: f32) -> El {
    let settings = col()
        .w_full()
        .max_w(crate::theme::SETTINGS_COLUMN)
        .gap(24.0)
        .child(
            row()
                .w_full()
                .center_y()
                .child(
                    text("Settings")
                        .font(rune::TextStyle::new(30.0, 600.0))
                        .color(k.c.text_base)
                        .grow(1.0),
                )
                .child(
                    crate::widgets::icon_action(k.glyph.close, "Close settings")
                        .on_press(State::close_dialog)
                        .build(k)
                        .key("dialog-cancel")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("PROFILE").font(k.ty.small).color(k.c.text_muted))
                .child(
                    row()
                        .w_full()
                        .padding(16.0)
                        .radius(18.0)
                        .fill(k.c.layer_01)
                        .center_y()
                        .gap(12.0)
                        .child(crate::widgets::profile_avatar(state, 56.0, k))
                        .child(
                            setting_row(&state.profile.name, "Personalize your companion", k)
                                .grow(1.0),
                        )
                        .child(
                            Button::new("Edit")
                                .variant(ButtonVariant::Ghost)
                                .on_press(State::open_profile)
                                .build(k)
                                .key("settings-profile")
                                .h(crate::theme::TOUCH_TARGET)
                                .radius(22.0),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("APPEARANCE").font(k.ty.small).color(k.c.text_muted))
                .child(
                    row()
                        .w_full()
                        .padding(6.0)
                        .gap(5.0)
                        .radius(24.0)
                        .fill(k.c.layer_01)
                        .children(
                            [
                                crate::theme::Appearance::Light,
                                crate::theme::Appearance::Dark,
                                crate::theme::Appearance::System,
                            ]
                            .into_iter()
                            .map(|a| {
                                Button::new(a.label())
                                    .variant(ButtonVariant::Ghost)
                                    .pressed(state.appearance == a)
                                    .on_press(move |s: &mut State| {
                                        s.appearance = a;
                                        s.mark_dirty();
                                    })
                                    .build(k)
                                    .key(format!("appearance-{}", a.label().to_lowercase()))
                                    .grow(1.0)
                                    .h(crate::theme::TOUCH_TARGET)
                                    .radius(22.0)
                                    .fill(if state.appearance == a {
                                        k.c.layer_02
                                    } else {
                                        k.c.layer_01
                                    })
                            }),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(8.)
                .child(
                    text("PREFERENCES & ACCESS")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(
                    col()
                        .w_full()
                        .padding(8.)
                        .gap(2.)
                        .radius(18.)
                        .fill(k.c.layer_01)
                        .child(
                            menu_row("Appearance", &crate::widgets::SUN, k)
                                .on_press(State::open_appearance_settings)
                                .build(k)
                                .key("settings-appearance")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            menu_row("Connectors", &crate::widgets::SHAPES, k)
                                .on_press(State::open_connectors)
                                .build(k)
                                .key("settings-connectors")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            menu_row("Data controls", &crate::widgets::FOLDER, k)
                                .on_press(State::open_data_controls)
                                .build(k)
                                .key("settings-data-controls")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("WORKSPACE").font(k.ty.small).color(k.c.text_muted))
                .child(
                    col()
                        .w_full()
                        .padding(8.0)
                        .radius(18.0)
                        .fill(k.c.layer_01)
                        .child(
                            menu_row("Notes", &crate::widgets::NOTE, k)
                                .on_press(|s: &mut State| {
                                    s.close_dialog();
                                    s.open_section(crate::workspace::Section::Notes);
                                })
                                .build(k)
                                .key("open-notes")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            menu_row("Search", k.glyph.search, k)
                                .on_press(|s: &mut State| {
                                    s.close_dialog();
                                    s.open_section(crate::workspace::Section::Search);
                                })
                                .build(k)
                                .key("open-search")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            menu_row("Keyboard shortcuts", &crate::widgets::LIST, k)
                                .on_press(State::open_shortcuts)
                                .build(k)
                                .key("settings-shortcuts")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(8.)
                .child(
                    text("BROWSER & PERMISSIONS")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(
                    col()
                        .w_full()
                        .padding(8.)
                        .gap(2.)
                        .radius(20.)
                        .fill(k.c.layer_01)
                        .child(
                            menu_row("Browser permissions", &crate::widgets::SHAPES, k)
                                .on_press(|s: &mut State| s.open_computer())
                                .build(k)
                                .key("settings-browser-permissions")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Website permissions",
                                "Default deny. No websites granted.",
                                "None granted",
                                &crate::widgets::CHECK,
                                k,
                            )
                            .build(k)
                            .key("settings-website-permissions")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(8.)
                .child(
                    text("ACCOUNT & ACCESS")
                        .font(k.ty.small)
                        .color(k.c.text_muted),
                )
                .child(
                    col()
                        .w_full()
                        .padding(8.)
                        .gap(2.)
                        .radius(20.)
                        .fill(k.c.layer_01)
                        .child(
                            menu_row("Wallet & purchases", &crate::widgets::FOLDER, k)
                                .on_press(|s: &mut State| {
                                    s.dialog = crate::app::Dialog::WalletPreview
                                })
                                .build(k)
                                .key("settings-wallet")
                                .w_full()
                                .h(crate::theme::SETTINGS_ROW)
                                .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Secure store",
                                "No secret retrieval from Settings.",
                                "Unavailable",
                                &crate::widgets::CHECK,
                                k,
                            )
                            .build(k)
                            .key("settings-secure-store")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Messaging channels",
                                "No channel connected here.",
                                "Not connected",
                                &crate::widgets::NOTE,
                                k,
                            )
                            .build(k)
                            .key("settings-messaging-channels")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Devices",
                                "No device connected here.",
                                "None",
                                &crate::widgets::SHAPES,
                                k,
                            )
                            .build(k)
                            .key("settings-devices")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Notifications",
                                "No notification delivery configured.",
                                "Unavailable",
                                &crate::widgets::LIST,
                                k,
                            )
                            .build(k)
                            .key("settings-notifications")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(8.)
                .child(text("SUPPORT").font(k.ty.small).color(k.c.text_muted))
                .child(
                    col()
                        .w_full()
                        .padding(8.)
                        .gap(2.)
                        .radius(20.)
                        .fill(k.c.layer_01)
                        .child(
                            honest_row(
                                "Help",
                                "No help centre connected.",
                                "Unavailable",
                                &crate::widgets::NOTE,
                                k,
                            )
                            .build(k)
                            .key("settings-help")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        )
                        .child(
                            honest_row(
                                "Legal",
                                "No legal documents bundled.",
                                "Unavailable",
                                &crate::widgets::LIST,
                                k,
                            )
                            .build(k)
                            .key("settings-legal")
                            .w_full()
                            .h(crate::theme::SETTINGS_ROW)
                            .justify_start(),
                        ),
                ),
        )
        .child(
            col()
                .w_full()
                .gap(12.0)
                .child(text("ADVANCED").font(k.ty.small).color(k.c.text_muted))
                .child(
                    row()
                        .w_full()
                        .padding(14.0)
                        .radius(18.0)
                        .fill(k.c.layer_01)
                        .center_y()
                        .child(setting_row("AI provider", state.provider.label(), k).grow(1.0))
                        .child(
                            Button::new("Configure")
                                .variant(ButtonVariant::Ghost)
                                .on_press(State::open_provider_settings)
                                .build(k)
                                .key("provider-settings")
                                .h(crate::theme::TOUCH_TARGET)
                                .radius(22.0),
                        ),
                ),
        );
    col()
        .key("settings-page")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .child(settings.padding(if width < 600.0 { 18.0 } else { 36.0 }))
        .scroll_bar(k)
}
fn settings_subpage(title: &str, content: El, k: &Kit, width: f32) -> El {
    col()
        .w_full()
        .h_full()
        .fill(k.c.page)
        .items_center()
        .scroll(rune::ScrollSpec::default())
        .child(
            col()
                .w_full()
                .max_w(crate::theme::SETTINGS_COLUMN)
                .gap(18.)
                .padding(if width < 600. { 18. } else { 36. })
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(12.)
                        .child(
                            Button::new("Back")
                                .variant(ButtonVariant::Ghost)
                                .on_press(State::close_dialog)
                                .build(k)
                                .key("settings-subpage-back")
                                .h(crate::theme::TOUCH_TARGET),
                        )
                        .child(
                            text(title)
                                .font(rune::TextStyle::new(24., 600.))
                                .color(k.c.text_base)
                                .grow(1.)
                                .wrap(),
                        ),
                )
                .child(content),
        )
}
fn data_controls(state: &State, k: &Kit) -> El {
    let count = state
        .conversations
        .iter()
        .filter(|c| c.archived && c.bot_id == state.active_bot_id())
        .count();
    col().w_full().gap(14.)
        .child(text("Manage local conversation history for the selected agent.").font(k.ty.body).color(k.c.text_muted).wrap())
        .child(Button::new(format!("Archived conversations ({count})")).on_press(State::open_archived_chats).build(k).key("data-archived").w_full().h(crate::theme::SETTINGS_ROW).justify_start())
        .child(honest_row("Import memory", "No import performed from this surface.", "Unavailable", &crate::widgets::FOLDER, k).build(k).key("data-import-memory").w_full().h(crate::theme::SETTINGS_ROW).justify_start())
        .child(honest_row("Export information", "Use a document export menu where available.", "Unavailable here", &crate::widgets::NOTE, k).build(k).key("data-export-information").w_full().h(crate::theme::SETTINGS_ROW).justify_start())
        .child(honest_row("Reset agent", "Destructive. Confirmation required; not performed.", "Unavailable", &crate::widgets::LIST, k).build(k).key("data-reset-agent").w_full().h(crate::theme::SETTINGS_ROW).justify_start())
        .child(text("Archiving hides conversations from active history and search. It is not deletion, a memory revocation, or cancellation of approved work.").font(k.ty.small).color(k.c.text_muted).wrap())
        .child(text("Provider privacy and retention are governed by the selected provider. No local control can delete a request already transmitted.").font(k.ty.small).color(k.c.text_muted).wrap())
}
fn archived_chats(state: &State, k: &Kit) -> El {
    let mut body = col().w_full().gap(10.).child(
        text(format!("{} · Archived history", state.profile.name))
            .font(k.ty.ui_medium)
            .color(k.c.text_base),
    );
    let mut count = 0;
    for chat in state
        .conversations
        .iter()
        .rev()
        .filter(|c| c.archived && c.bot_id == state.active_bot_id())
    {
        count += 1;
        let id = chat.id;
        body = body.child(
            col()
                .w_full()
                .gap(8.)
                .padding(12.)
                .radius(12.)
                .fill(k.c.layer_01)
                .child(
                    text(&chat.title)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(
                    text(format!(
                        "{} messages · original draft retained",
                        chat.messages.len()
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_muted),
                )
                .child(
                    Button::new("Restore and open")
                        .on_press(move |s: &mut State| s.restore_archived(id))
                        .build(k)
                        .key(format!("restore-chat-{id}"))
                        .h(crate::theme::TOUCH_TARGET),
                ),
        );
    }
    if count == 0 {
        body = body.child(
            text("No archived conversations. Use a conversation's menu to archive it.")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap(),
        );
    }
    body
}

fn presentation_settings(state: &State, k: &Kit) -> El {
    use crate::theme::{AvatarBackdrop, AvatarScale, ChatPalette};
    let mut preview = col()
        .w_full()
        .max_w(300.)
        .border(1.0, k.c.border_base)
        .padding(14.)
        .gap(10.)
        .radius(18.)
        .fill(k.c.layer_01)
        .items_center()
        .child(crate::widgets::framed_profile_avatar(
            state,
            state.presentation.avatar_scale.header(),
            k,
        ))
        .child(
            text(&state.profile.name)
                .font(k.ty.small)
                .color(k.c.text_base),
        )
        .child(
            row().w_full().justify_end().child(
                col()
                    .padding(12.)
                    .radius(16.)
                    .fill(state.presentation.palette.bubble(k.dark))
                    .child(
                        text("Ready for the next task?")
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .wrap(),
                    ),
            ),
        )
        .child(
            row().w_full().justify_start().child(
                col()
                    .padding(12.)
                    .radius(16.)
                    .fill(crate::theme::ChatSurfaces::new(k).incoming)
                    .child(
                        text("Let's work through it.")
                            .font(k.ty.ui)
                            .color(k.c.text_base)
                            .wrap(),
                    ),
            ),
        );
    preview = preview.child(
        text(format!(
            "{} · {}",
            state.profile.render_type(),
            state
                .profile
                .avatar_id()
                .chars()
                .take(22)
                .collect::<String>()
        ))
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap(),
    );
    preview = preview.child(
        text("Appearance preview · no message sent")
            .font(k.ty.small)
            .color(k.c.text_muted),
    );
    let dark = k.dark;
    let mut colors = row().w_full().gap(5.);
    for palette in ChatPalette::ALL {
        colors = colors.child(
            Button::new(palette.label())
                .variant(ButtonVariant::Ghost)
                .pressed(state.presentation.palette == palette)
                .label_with(move |style, ink| {
                    col()
                        .items_center()
                        .gap(4.)
                        .child(el().size(22., 22.).radius(11.).fill(palette.bubble(dark)))
                        .child(text(palette.label()).font(style).color(ink))
                })
                .on_press(move |s: &mut State| {
                    s.presentation.palette = palette;
                    s.mark_dirty();
                })
                .build(k)
                .key(format!("palette-{}", palette.label().to_lowercase()))
                .grow(1.)
                .h(60.)
                .min_w(0.),
        );
    }
    col()
        .w_full()
        .gap(12.)
        .child(
            text("CHAT AND AVATAR")
                .font(k.ty.small)
                .color(k.c.text_muted),
        )
        .child(row().w_full().justify_center().child(preview))
        .child(text("Chat color").font(k.ty.ui_medium).color(k.c.text_base))
        .child(colors)
        .child(
            text("Avatar size")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            row()
                .w_full()
                .gap(5.)
                .children(AvatarScale::ALL.into_iter().map(|scale| {
                    Button::new(scale.label())
                        .pressed(state.presentation.avatar_scale == scale)
                        .on_press(move |s: &mut State| {
                            s.presentation.avatar_scale = scale;
                            s.mark_dirty();
                        })
                        .build(k)
                        .key(format!("avatar-scale-{}", scale.label().to_lowercase()))
                        .grow(1.)
                        .h(44.)
                })),
        )
        .child(
            text("Avatar background")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            row()
                .w_full()
                .gap(5.)
                .children(AvatarBackdrop::ALL.into_iter().map(|backdrop| {
                    Button::new(backdrop.label())
                        .pressed(state.presentation.avatar_backdrop == backdrop)
                        .on_press(move |s: &mut State| {
                            s.presentation.avatar_backdrop = backdrop;
                            s.mark_dirty();
                        })
                        .build(k)
                        .key(format!(
                            "avatar-backdrop-{}",
                            backdrop.label().to_lowercase()
                        ))
                        .grow(1.)
                        .h(44.)
                })),
        )
        .child(text("Mode").font(k.ty.ui_medium).color(k.c.text_base))
        .child(
            row().w_full().gap(5.).children(
                [
                    crate::theme::Appearance::System,
                    crate::theme::Appearance::Light,
                    crate::theme::Appearance::Dark,
                ]
                .into_iter()
                .map(|mode| {
                    Button::new(mode.label())
                        .pressed(state.appearance == mode)
                        .on_press(move |s: &mut State| {
                            s.appearance = mode;
                            s.mark_dirty();
                        })
                        .build(k)
                        .key(format!("appearance-mode-{}", mode.label().to_lowercase()))
                        .grow(1.)
                        .h(44.)
                }),
            ),
        )
        .child(
            Button::new("Reset chat and avatar appearance")
                .variant(ButtonVariant::Outline)
                .on_press(State::reset_presentation)
                .build(k)
                .key("presentation-reset")
                .h(44.),
        )
}

fn call_preview(state: &State, k: &Kit) -> El {
    col()
        .key("call-avatar-preview")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .items_center()
        .justify_center()
        .gap(20.)
        .padding(24.)
        .instant_changes()
        .child(crate::widgets::profile_avatar(state, 220., k))
        .child(
            text(&state.profile.name)
                .font(rune::TextStyle::new(28., 600.))
                .color(k.c.text_base),
        )
        .child(
            text("Call preview")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            text("No voice service is connected. No call has been placed.")
                .font(k.ty.body)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            Button::new("Close preview")
                .on_press(State::close_dialog)
                .build(k)
                .key("dialog-cancel")
                .h(44.)
                .radius(22.),
        )
}

fn avatar_studio(state: &State, k: &Kit, width: f32) -> El {
    let a = &state.avatar_studio;
    // Launcher focus returns to on Done/Cancel: the Bot settings button
    // when the studio was opened from Bot details, else Edit avatar.
    let launcher = if state.return_to_bot {
        "bot-more"
    } else {
        "edit-avatar"
    };
    let bot = state.active_bot_id();
    let mut card = col()
        .w_full()
        .max_w(580.0)
        .gap(16.0)
        .padding(16.0)
        .radius(24.0)
        .fill(k.c.layer_01)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(5.0)
                .role("tablist")
                .label("Avatar editor sections")
                .children(
                    ["Characters", "Variation", "Custom"]
                        .into_iter()
                        .enumerate()
                        .map(|(i, label)| {
                            Button::new(label)
                                .variant(ButtonVariant::Ghost)
                                .pressed(a.tab == i)
                                .on_press(move |s: &mut State| s.avatar_studio.tab = i)
                                .build(k)
                                .key(format!("avatar-tab-{i}"))
                                .role("tab")
                                .a11y_selected(a.tab == i)
                                .grow(1.0)
                                .h(44.0)
                                .radius(20.0)
                                .fill(if a.tab == i {
                                    k.c.layer_02
                                } else {
                                    k.c.layer_01
                                })
                        }),
                )
                .child(
                    Button::new("Reset")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| {
                            s.avatar_studio = crate::profile::AvatarStudio::default()
                        })
                        .build(k)
                        .key("studio-reset")
                        .h(44.0),
                ),
        );
    if a.tab == 0 {
        // 44pt touch targets: 8 across fits the wide card, narrow wraps
        // to two rows of four instead of shrinking targets below 44.
        let mut palette = col()
            .w_full()
            .gap(4.0)
            .role("radiogroup")
            .label("Character color");
        let per_row = if width < 500.0 { 4 } else { 8 };
        for chunk in (0..crate::profile::COLORS.len()).step_by(per_row) {
            let mut line = row().w_full().justify_between().gap(4.0);
            for i in chunk..(chunk + per_row).min(crate::profile::COLORS.len()) {
                let c = &crate::profile::COLORS[i];
                let size = if width < 500.0 { 29.0 } else { 42.0 };
                line = line.child(
                    el().size(44.0, 44.0)
                        .radius(22.0)
                        .center()
                        .key(format!("avatar-color-{i}"))
                        .role("radio")
                        .label(format!(
                            "{} color{}",
                            crate::profile::COLOR_NAMES[i],
                            if !a.custom && a.color == i {
                                ", selected"
                            } else {
                                ""
                            }
                        ))
                        .checked(!a.custom && a.color == i)
                        .focusable(true)
                        .border(
                            if !a.custom && a.color == i { 2.0 } else { 0.0 },
                            k.c.text_base,
                        )
                        .on_press(move |s: &mut State| s.avatar_studio.choose_color(i))
                        .on_key(
                            move |s: &mut State, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
                                if ev.key == rune::Key::Enter
                                    || ev.key == rune::Key::Text(" ".into())
                                {
                                    s.avatar_studio.choose_color(i);
                                    true
                                } else {
                                    false
                                }
                            },
                        )
                        .child(
                            el().size(size - 4.0, size - 4.0).radius(size / 2.0).fill(
                                rune::color::hex(&format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2]))
                                    .unwrap(),
                            ),
                        ),
                );
            }
            palette = palette.child(line);
        }
        card = card
            .child(crate::widgets::horizontal_rule(k))
            .child(palette)
            .child(crate::widgets::horizontal_rule(k));
        let mut grid = col()
            .gap(10.0)
            .role("radiogroup")
            .label("Character presets");
        for group in 0..2 {
            let mut line = row().w_full().gap(10.0);
            for &i in &crate::avatar3d::V1_PRESETS[group * 2..group * 2 + 2] {
                line = line.child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .padding(8.0)
                        .radius(18.0)
                        .fill(k.c.layer_02)
                        .items_center()
                        .key(format!("avatar-shape-{i}"))
                        .role("radio")
                        .label(format!(
                            "{} character preset{}",
                            crate::profile::SHAPES[i],
                            if !a.custom && a.shape == i {
                                ", selected"
                            } else {
                                ""
                            }
                        ))
                        .checked(!a.custom && a.shape == i)
                        .focusable(true)
                        .border(
                            if !a.custom && a.shape == i { 2.0 } else { 0.0 },
                            k.c.bg_accent,
                        )
                        .on_press(move |s: &mut State| s.avatar_studio.choose_shape(i))
                        .on_key(
                            move |s: &mut State, ev: &rune::KeyEvent, _tx: &mut rune::Tx| {
                                if ev.key == rune::Key::Enter
                                    || ev.key == rune::Key::Text(" ".into())
                                {
                                    s.avatar_studio.choose_shape(i);
                                    true
                                } else {
                                    false
                                }
                            },
                        )
                        .child(
                            el().size(
                                if width < 500.0 { 75.0 } else { 105.0 },
                                if width < 500.0 { 75.0 } else { 105.0 },
                            )
                            .pixels_fit(&crate::avatar3d::thumbnails()[i], rune::SurfaceFit::Fit),
                        )
                        .child(
                            text(crate::profile::SHAPES[i])
                                .font(k.ty.small)
                                .color(k.c.text_base),
                        )
                        .child(if !a.custom && a.shape == i {
                            text("Selected").font(k.ty.small).color(k.c.text_base)
                        } else {
                            text("").font(k.ty.small)
                        }),
                );
            }
            grid = grid.child(line);
        }
        if !a.custom && !crate::avatar3d::is_v1_preset(a.shape) {
            card = card.child(
                text(format!(
                    "Saved legacy character {} is kept until you choose a preset.",
                    crate::profile::SHAPES[a.shape.min(crate::profile::SHAPES.len() - 1)]
                ))
                .font(k.ty.body)
                .color(k.c.text_base)
                .wrap()
                .key("avatar-legacy-note")
                .role("status"),
            );
        }
        card = card
            .child(text("Characters").font(k.ty.ui_medium).color(k.c.text_base))
            .child(grid);
    } else if a.tab == 1 {
        card=card.child(text("Local variation").font(rune::TextStyle::new(18.0,600.0)).color(k.c.text_base))
            .child(text("Cycle through the bundled Cloud, Bean, Frog and Star presets and palette on this device. No AI generation, import or paid service.").font(k.ty.body).color(k.c.text_base).wrap())
            .child(Button::new("Next local variation").variant(ButtonVariant::Submit).on_press(|s:&mut State|s.avatar_studio.next_variation()).build(k).key("avatar-variation").w_full().h(44.0).radius(22.0));
    } else {
        card = card
            .child(
                text("Upload a custom image")
                    .font(rune::TextStyle::new(18.0, 600.0))
                    .color(k.c.text_base),
            )
            .child(
                text("PNG, JPEG or WebP. Your image is cropped locally and stays on this device.")
                    .font(k.ty.body)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(
                Button::new("Choose image")
                    .variant(ButtonVariant::Submit)
                    .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                        tx.open_file(
                            rune::file_dialog::FileDialogOptions {
                                title: "Choose avatar image".into(),
                                filters: vec![(
                                    "Images".into(),
                                    vec!["png".into(), "jpg".into(), "jpeg".into(), "webp".into()],
                                )],
                                ..Default::default()
                            },
                            move |s: &mut State, r, _| {
                                if s.active_bot_id() == bot
                                    && s.dialog == Dialog::AvatarStudio
                                    && let Ok(Some(path)) = r
                                {
                                    s.upload_avatar_studio(&path)
                                }
                            },
                        );
                    })
                    .build(k)
                    .key("avatar-upload")
                    .w_full()
                    .h(44.0)
                    .radius(22.0),
            );
    }
    if let Some(err) = &state.settings_error {
        card = card.child(text(err).font(k.ty.small).color(k.c.danger.fg).wrap());
    }
    col()
        .key("avatar-studio")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .child(
            row()
                .w_full()
                .padding(18.0)
                .center_y()
                .justify_between()
                .child(
                    crate::widgets::icon_action(k.glyph.close, "Cancel avatar editing")
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.close_dialog();
                            tx.focus_when_shown(launcher, true);
                        })
                        .build(k)
                        .key("avatar-studio-cancel")
                        .size(44.0, 44.0)
                        .radius(22.0)
                        .fill(k.c.layer_01),
                )
                .child(
                    text("Avatar")
                        .font(rune::TextStyle::new(21.0, 600.0))
                        .color(k.c.text_base),
                )
                .child(
                    Button::new("Done")
                        .variant(ButtonVariant::Submit)
                        .press_on_return(true)
                        .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                            s.save_avatar_studio();
                            tx.focus_when_shown(launcher, true);
                        })
                        .build(k)
                        .key("avatar-studio-done")
                        .h(44.0)
                        .radius(24.0),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec::default())
                .items_center()
                .child(
                    col()
                        .w_full()
                        .max_w(640.0)
                        .items_center()
                        .padding(20.0)
                        .gap(16.0)
                        .child(
                            el().size(
                                if width < 500.0 { 170.0 } else { 200.0 },
                                if width < 500.0 { 170.0 } else { 200.0 },
                            )
                            .pixels_fit(
                                if !a.custom && a.animate {
                                    state.live_avatar(a.selection()).unwrap_or(&a.pixels)
                                } else {
                                    &a.pixels
                                },
                                rune::SurfaceFit::Fit,
                            )
                            .key("avatar-live-viewport")
                            .role("img")
                            .label(if a.custom {
                                "Custom avatar image preview".to_string()
                            } else {
                                format!(
                                    "{} character avatar preview, {} pose{}",
                                    crate::profile::SHAPES[a.shape.min(8)],
                                    a.pose.name(),
                                    if state.reduced_motion.get() || !a.animate {
                                        ", held still"
                                    } else {
                                        ""
                                    }
                                )
                            }),
                        )
                        .child(
                            text(&state.profile.name)
                                .font(rune::TextStyle::new(25.0, 600.0))
                                .color(k.c.text_base),
                        )
                        .child(if !a.custom {
                            col()
                                .w_full()
                                .max_w(580.)
                                .gap(6.)
                                .items_center()
                                .child(
                                    text("Live 3D · GLB animation preview")
                                        .font(k.ty.small)
                                        .color(k.c.text_base),
                                )
                                .child(
                                    row()
                                        .w_full()
                                        .gap(4.)
                                        .role("radiogroup")
                                        .label("Preview pose")
                                        .children(crate::avatar3d::Pose::ALL.into_iter().map(
                                            |pose| {
                                                Button::new(pose.name())
                                                    .pressed(a.pose == pose)
                                                    .variant(ButtonVariant::Ghost)
                                                    .on_press(move |s: &mut State| {
                                                        s.avatar_studio.pose = pose
                                                    })
                                                    .build(k)
                                                    .key(format!("avatar-pose-{}", pose.name()))
                                                    .role("radio")
                                                    .label(format!(
                                                        "{} pose{}",
                                                        pose.name(),
                                                        if a.pose == pose {
                                                            ", selected"
                                                        } else {
                                                            ""
                                                        }
                                                    ))
                                                    .checked(a.pose == pose)
                                                    .a11y_selected(a.pose == pose)
                                                    .grow(1.)
                                                    .h(44.)
                                            },
                                        )),
                                )
                                .child(if state.reduced_motion.get() {
                                    text("Reduced motion is on: preview is held still.")
                                        .font(k.ty.small)
                                        .color(k.c.text_base)
                                        .role("status")
                                } else {
                                    text("").font(k.ty.small)
                                })
                                .child(
                                    Button::new(if a.animate {
                                        "Pause preview"
                                    } else {
                                        "Resume preview"
                                    })
                                    .variant(ButtonVariant::Ghost)
                                    .on_press(|s: &mut State| {
                                        s.avatar_studio.animate = !s.avatar_studio.animate
                                    })
                                    .pressed(!a.animate)
                                    .build(k)
                                    .key("avatar-motion")
                                    .h(44.0)
                                    .a11y_selected(!a.animate),
                                )
                                .child(
                                    text("Three.js · WebGPU first, labelled WebGL/2D fallback")
                                        .font(k.ty.small)
                                        .color(k.c.text_base),
                                )
                                .child(
                                    Button::new("Open 3D avatar (Three.js)")
                                        .variant(ButtonVariant::Submit)
                                        .on_press(|s: &mut State| {
                                            let character = crate::avatar3d::NAMES[s
                                                .avatar_studio
                                                .shape
                                                .min(crate::avatar3d::NAMES.len() - 1)]
                                            .to_lowercase();
                                            match crate::avatar_web::open(
                                                &character,
                                                s.avatar_studio.pose.name(),
                                            ) {
                                                Ok(()) => s.settings_error = None,
                                                Err(error) => s.settings_error = Some(error),
                                            }
                                        })
                                        .build(k)
                                        .key("avatar-threejs-open")
                                        .h(44.0)
                                        .radius(22.0),
                                )
                        } else {
                            col().child(
                                text("Custom image · Static 2D")
                                    .font(k.ty.small)
                                    .color(k.c.text_base),
                            )
                        })
                        .child(card)
                        .child(
                            text("How your companion looks everywhere")
                                .font(k.ty.small)
                                .color(k.c.text_base),
                        ),
                ),
        )
}

fn shortcut_panel(k: &Kit, width: f32) -> El {
    let mod_key = if cfg!(target_os = "macos") {
        "⌘"
    } else {
        "Ctrl"
    };
    let keycap = |label: &str| {
        el().min_w(30.0)
            .h(30.0)
            .px(9.0)
            .radius(8.0)
            .fill(k.c.layer_02)
            .border(1.0, k.c.border_base)
            .center()
            .child(
                text(label)
                    .font(rune::TextStyle::new(12.0, 550.0))
                    .color(k.c.text_base),
            )
    };
    let mut panel = col()
        .key("shortcuts-panel")
        .role("main")
        .w(width)
        .padding(18.0)
        .gap(12.0)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(
                    text("Keyboard shortcuts")
                        .font(rune::TextStyle::new(19.0, 600.0))
                        .color(k.c.text_base)
                        .grow(1.0),
                )
                .child(
                    crate::widgets::icon_action(k.glyph.close, "Close shortcuts")
                        .on_press(State::close_dialog)
                        .build(k)
                        .key("shortcuts-close")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                        .radius(22.0),
                ),
        )
        .child(
            text("Get around faster.")
                .font(k.ty.ui)
                .color(k.c.text_muted),
        )
        .child(crate::widgets::horizontal_rule(k));
    for (group, entries) in [
        (
            "NAVIGATION",
            vec![
                ("New conversation", vec![mod_key, "N"]),
                ("Search", vec![mod_key, "F"]),
                ("Search (quick open)", vec![mod_key, "K"]),
                ("Settings", vec![mod_key, ","]),
                ("Keyboard shortcuts", vec![mod_key, "/"]),
            ],
        ),
        (
            "CHAT",
            vec![
                ("Send message", vec!["Enter"]),
                ("Dismiss menu or reply", vec!["Esc"]),
            ],
        ),
    ] {
        panel = panel.child(
            text(group)
                .font(rune::TextStyle::new(11.0, 600.0))
                .color(k.c.text_muted),
        );
        for (label, keys) in entries {
            panel = panel.child(
                row()
                    .w_full()
                    .center_y()
                    .gap(10.0)
                    .min_h(crate::theme::TOUCH_TARGET)
                    .child(
                        text(label)
                            .font(rune::TextStyle::new(14.0, 450.0))
                            .color(k.c.text_base)
                            .wrap()
                            .grow(1.0),
                    )
                    .child(row().gap(5.0).children(keys.into_iter().map(keycap))),
            );
        }
    }
    panel.radius(24.0).fill(k.c.layer_01)
}

#[cfg(test)]
mod app_menu_keyboard_regression {
    use crate::app::{Dialog, State};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    #[test]
    fn menu_keyboard_focus_trap_and_restore() {
        for width in [390.0, 1024.0, 1440.0] {
            let mut r = Box::new(Runtime::new(
                State::default(),
                crate::view::view,
                (width, 900.0),
                Env::new(false, 1.0),
            ));
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            fn focused(r: &Runtime<State>, k: &str) -> bool {
                r.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some(k) && e.focused && !e.exiting)
            }
            fn key(r: &mut Runtime<State>, key: Key) {
                r.key(KeyEvent {
                    key,
                    mods: Mods::default(),
                });
                r.frame(0.0);
            }
            for _ in 0..100 {
                if focused(&r, "app-menu") {
                    break;
                }
                key(&mut r, Key::Tab);
            }
            assert!(focused(&r, "app-menu"), "launcher focus at {width}");
            key(&mut r, Key::Enter);
            assert!(r.state.dialog == Dialog::AppMenu, "menu open at {width}");
            assert!(focused(&r, "menu-bots"), "initial menu focus at {width}");
            let keys = [
                "menu-bots",
                "menu-library",
                "menu-spaces",
                "menu-connectors",
                "menu-shortcuts",
                "menu-appearance",
                "menu-settings",
                "menu-close",
            ];
            for _ in 0..8 {
                key(&mut r, Key::Tab);
                assert!(
                    keys.iter().any(|k| focused(&r, k)),
                    "Tab escaped menu at {width}"
                );
            }
            for _ in 0..8 {
                if focused(&r, "menu-close") {
                    break;
                }
                key(&mut r, Key::Tab);
            }
            assert!(focused(&r, "menu-close"), "Close not reachable at {width}");
            key(&mut r, Key::Enter);
            assert!(r.state.dialog == Dialog::None, "Enter close at {width}");
            assert!(focused(&r, "app-menu"), "Enter restore at {width}");
            key(&mut r, Key::Enter);
            assert!(r.state.dialog == Dialog::AppMenu);
            key(&mut r, Key::Escape);
            assert!(r.state.dialog == Dialog::None, "Escape close at {width}");
            assert!(focused(&r, "app-menu"), "Escape restore at {width}");
        }
    }
}

#[cfg(test)]
mod mail_folder_tests {
    use super::mail_folder_copy;
    #[test]
    fn mail_folders_are_honest_about_missing_backend() {
        assert!(mail_folder_copy(0).1.contains("Connect an email service"));
        assert!(mail_folder_copy(1).1.contains("Nothing has been sent"));
        assert!(mail_folder_copy(2).1.contains("never sent"));
        assert!(mail_folder_copy(3).1.contains("cannot be sent"));
        assert_eq!(mail_folder_copy(99).0, "Inbox");
    }
}
