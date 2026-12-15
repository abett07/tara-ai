use crate::{
    app::{MobilePane, State},
    services::ACTIVITY,
    theme::ShellLayout,
    widgets::{self, icon_action},
};
use rune::{El, ScrollSpec, TextStyle, col, el, icon, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextInput};

pub(crate) fn timeline_toggle(current: Option<i64>, run_id: i64) -> Option<i64> {
    if current == Some(run_id) {
        None
    } else {
        Some(run_id)
    }
}

/// Safe drilldown metadata only: never payload, result, error, or context content.
pub(crate) fn timeline_detail_lines(run: &crate::runs::Run) -> Vec<String> {
    let mut lines = vec![
        format!(
            "Summary: {} \u{b7} {}",
            run.operation.label(),
            run.status.label()
        ),
        "Started: not recorded in this run receipt".to_owned(),
        if run.status == crate::runs::Status::Completed {
            "Completed: recorded as completed \u{b7} completion time not recorded".to_owned()
        } else {
            format!("Completed: not completed \u{b7} {}", run.status.label())
        },
        format!("Step receipt: run #{} \u{b7} chat #{}", run.id, run.chat),
        format!("Target: {}", run.operation.target()),
        if run.operation.external() {
            "External handoff".to_owned()
        } else {
            "Local operation".to_owned()
        },
        if run.result.is_some() {
            "Result recorded".to_owned()
        } else {
            "No result recorded".to_owned()
        },
    ];
    if run.error.is_some() {
        lines.push("Error recorded".to_owned());
    }
    if run.context.is_some() {
        lines.push("Reasoning context recorded (content hidden)".to_owned());
    }
    lines
}

/// Human countdown for a scheduled proposal (F31). Raw epoch seconds
/// alone do not read as a countdown in the Activity summary.
pub(crate) fn countdown_label(due: u64, now: u64) -> String {
    let span = |secs: u64| {
        if secs >= 86_400 {
            format!("{}d {}h", secs / 86_400, (secs % 86_400) / 3_600)
        } else if secs >= 3_600 {
            format!("{}h {}m", secs / 3_600, (secs % 3_600) / 60)
        } else if secs >= 60 {
            format!("{}m {}s", secs / 60, secs % 60)
        } else {
            format!("{secs}s")
        }
    };
    if due > now {
        format!("in {}", span(due - now))
    } else if due == now {
        "due now".to_owned()
    } else {
        format!("overdue by {}", span(now - due))
    }
}

pub(crate) fn recurrence_label(interval: Option<u64>) -> String {
    match interval {
        Some(secs) => format!("Repeats every {}", countdown_label(secs, 0).trim_start_matches("in ")),
        None => "One-time".to_owned(),
    }
}

/// Empty-state copy per Activity tab (0 timeline, 1 approvals, 3 inbox).
pub(crate) fn activity_empty_copy(tab: u8) -> &'static str {
    match tab {
        1 => {
            "No recorded approvals. In chat, use /note, /checklist, /reason, /read-library, /open-web, /read-web, /open-app, /mcp-list, /mcp-call or /delegate. Review every proposed action here."
        }
        3 => "No active deadline records.",
        _ => "No recorded runs for this agent.",
    }
}

/// Calm, consistent empty/loading card: status role so assistive tech
/// announces it, stable key for QA, never a bare muted line.
pub(crate) fn activity_state_card(key: &'static str, copy: &str, kit: &Kit) -> El {
    col()
        .key(key)
        .w_full()
        .padding(crate::theme::SPACE_MD)
        .gap(crate::theme::SPACE_XS)
        .radius(crate::theme::RADIUS_MD)
        .fill(kit.c.layer_01)
        .child(
            text(copy)
                .role("status")
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap_anywhere(),
        )
}

pub fn panel(state: &State, kit: &Kit, layout: &ShellLayout) -> El {
    let handheld = layout.handheld;
    let close = icon_action(kit.glyph.close, "Close details")
        .on_press(move |s: &mut State| {
            s.local_routines.clear_replacement();
            s.calendar_events.clear();
            s.clear_dispatch_review();
            s.clear_share_withdrawal();
            s.schedule_lifecycle = Default::default();
            if handheld {
                s.mobile_pane = MobilePane::Chat;
            } else {
                s.show_activity = false;
            }
        })
        .build(kit)
        .key("hide-activity")
        .size(44.0, 44.0)
        .pin(None, Some(8.0), Some(8.0), None);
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
                        .on_press(|s: &mut State, tx: &mut rune::Tx| {
                            s.settings_error = None;
                            s.dialog = crate::app::Dialog::AvatarMenu;
                            tx.focus_when_shown("avatar-change", true);
                        })
                        .build(kit)
                        .key("edit-avatar")
                        .size(44.0, 44.0)
                        .radius(22.0)
                        .fill(kit.c.layer_02)
                        .absolute(avatar_size - 44., avatar_size - 44.),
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
        .h(52.0)
        .padding(4.0)
        .radius(26.0)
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
                .pressed(state.activity_tab == i)
                .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                    s.local_routines.clear_replacement();
                    s.clear_dispatch_review();
                    s.clear_share_withdrawal();
                    s.clear_fixture_stop();
                    s.clear_deadline_review();
                    s.clear_desktop_alert_review();
                    if i == 3 {
                        s.refresh_deadline_inbox();
                    }
                    if i == 4 {
                        s.open_computer();
                        s.computer_from_activity_tab = true;
                        tx.focus_when_shown("bot-back", true);
                    } else {
                        s.schedule_inspection = None;
                        s.schedule_lifecycle = Default::default();
                        s.calendar_events.clear();
                        s.activity_tab = i
                    }
                })
                .build(kit)
                .key(format!("activity-tab-{i}"))
                .grow(1.0)
                .h(44.0)
                .radius(22.0)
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
                    text(if state.is_demo() {
                        "Today · preview"
                    } else {
                        "Recorded activity"
                    })
                    .font(TextStyle::new(16.0, 500.0))
                    .color(kit.c.text_base)
                    .grow(1.0),
                )
                .child(
                    icon_action(kit.glyph.chevron_down, "Toggle activity group")
                        .on_press(|s: &mut State| s.activity_collapsed = !s.activity_collapsed)
                        .build(kit)
                        .key("activity-collapse")
                        .size(44.0, 44.0),
                ),
        );
        if !state.activity_collapsed && !state.is_demo() {
            let mut count = 0;
            for run in state
                .runs
                .iter()
                .rev()
                .filter(|r| r.bot == state.active_bot_id())
                .take(24)
            {
                count += 1;
                let run_id = run.id;
                let expanded = state.activity_expanded_run == Some(run_id);
                let mut card = col()
                    .w_full()
                    .padding(crate::theme::SPACE_MD)
                    .gap(crate::theme::SPACE_XS)
                    .radius(crate::theme::RADIUS_MD)
                    .fill(kit.c.layer_01)
                    .child(
                        text(format!("{} #{}", run.operation.label(), run.id))
                            .font(kit.ty.ui_medium)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(
                        text(format!("{} · chat #{}", run.status.label(), run.chat))
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap_anywhere(),
                    )
                    .child(
                        Button::new(if expanded {
                            "Hide run details"
                        } else {
                            "Show run details"
                        })
                        .variant(ButtonVariant::Outline)
                        .pressed(expanded)
                        .press_on_return(true)
                        .on_press(move |s: &mut State| {
                            s.activity_expanded_run =
                                timeline_toggle(s.activity_expanded_run, run_id);
                        })
                        .build(kit)
                        .key(format!("timeline-run-{run_id}-toggle"))
                        .h(44.0),
                    );
                if expanded {
                    let handoff = state
                        .coordinator_handoffs
                        .iter()
                        .find(|h| h.parent == run_id || h.child == run_id);
                    card = card.child(
                        text(match handoff {
                            Some(h) if h.parent == run_id => format!(
                                "Subagent timeline: parent run #{} \u{2192} child proposal #{} \u{b7} {}",
                                h.parent,
                                h.child,
                                h.status.label()
                            ),
                            Some(h) => format!(
                                "Subagent timeline: child proposal #{} of parent run #{} \u{b7} {}",
                                h.child,
                                h.parent,
                                h.status.label()
                            ),
                            None => {
                                "Subagent timeline: no subagent handoff recorded for this run."
                                    .to_owned()
                            }
                        })
                        .key(format!("timeline-run-{run_id}-subagent"))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap_anywhere(),
                    );
                    for line in timeline_detail_lines(run) {
                        card = card.child(
                            text(line)
                                .font(kit.ty.small)
                                .color(kit.c.text_muted)
                                .wrap_anywhere(),
                        );
                    }
                }
                entries = entries.child(card.key(format!("timeline-run-{run_id}")));
            }
            if state.busy() {
                entries = entries.child(activity_state_card(
                    "activity-loading",
                    "Working\u{2026} the latest run is still in progress; this list updates when it finishes.",
                    kit,
                ));
            }
            if count == 0 {
                entries = entries.child(activity_state_card(
                    "activity-timeline-empty",
                    activity_empty_copy(0),
                    kit,
                ));
            }
            entries = entries.child(
                Button::new("Inspect recorded approvals and results")
                    .variant(ButtonVariant::Outline)
                    .press_on_return(true)
                    .on_press(|s: &mut State| s.activity_tab = 1)
                    .build(kit)
                    .key("timeline-inspect-approvals")
                    .h(44.0),
            );
            let now = crate::runs::unix_now();
            let next = state
                .schedules
                .iter()
                .filter(|x| x.bot == state.active_bot_id() && x.status == "pending")
                .min_by_key(|x| x.due);
            if let Some(schedule) = next {
                entries = entries.child(
                    col()
                        .w_full()
                        .padding(crate::theme::SPACE_MD)
                        .gap(6.)
                        .radius(crate::theme::RADIUS_MD)
                        .fill(kit.c.layer_01)
                        .child(
                            text("Next scheduled proposal")
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base),
                        )
                        .child(
                            text(format!(
                                "{} \u{b7} {} \u{b7} {}",
                                schedule.timing_label(now),
                                countdown_label(schedule.due, now),
                                recurrence_label(schedule.interval)
                            ))
                            .key("timeline-next-schedule-countdown")
                            .role("status")
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                        )
                        .child(
                            Button::new("See all scheduled tasks")
                                .variant(ButtonVariant::Outline)
                                .press_on_return(true)
                                .on_press(|s: &mut State| s.activity_tab = 1)
                                .build(kit)
                                .key("timeline-review-schedules")
                                .h(44.0),
                        ),
                );
            }
        }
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
                                    .wrap_anywhere(),
                            )
                            .child(
                                text(detail)
                                    .font(TextStyle::new(13.0, 400.0).lh(18.0))
                                    .color(kit.c.text_muted)
                                    .w_full()
                                    .wrap_anywhere(),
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
        {
            let count_status = |status: crate::runs::Status| {
                state
                    .runs
                    .iter()
                    .filter(|r| r.bot == state.active_bot_id() && r.status == status)
                    .count()
            };
            entries = entries.child(
                text(format!(
                    "{} awaiting approval \u{b7} {} approved \u{b7} {} denied \u{b7} {} completed \u{b7} {} unknown",
                    count_status(crate::runs::Status::AwaitingApproval),
                    count_status(crate::runs::Status::Approved),
                    count_status(crate::runs::Status::Denied),
                    count_status(crate::runs::Status::Completed),
                    count_status(crate::runs::Status::OutcomeUnknown),
                ))
                .key("approvals-summary")
                .role("status")
                .font(kit.ty.small)
                .color(kit.c.text_muted)
                .wrap_anywhere(),
            );
        }
        if state.live_allowed() {
            let worker_status = state.scheduler_presence.map_or_else(
                || "No headless worker heartbeat recorded.".to_owned(),
                |p| {
                    format!(
                        "Headless proposal worker: {} · last successful poll UTC epoch {}",
                        if state.scheduler_recent {
                            "recent heartbeat"
                        } else {
                            "stale heartbeat / status unknown"
                        },
                        p.last_poll
                    )
                },
            );
            entries=entries.child(text(worker_status).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                .child(text("Supervisor status: systemctl --user status tara-proposal-worker.service. Stop or start the installed local proposal service with systemctl --user. No external operations execute headlessly.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            entries = entries.child(crate::agent_stop::card(state, kit));
            entries=entries.child(text("Workspace dispatch control · applies to local reviewed runs, scheduled proposals and this app's streams. Already dispatched external effects cannot be guaranteed cancelled.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            entries = entries.child(
                Button::new(if state.dispatch_pause.is_some_and(|p| p.paused) {
                    "Review workspace dispatch resume"
                } else {
                    "Pause workspace dispatch"
                })
                .variant(ButtonVariant::Outline)
                .disabled(state.dispatch_pause.is_none())
                .on_press(State::toggle_dispatch_pause)
                .build(kit)
                .key("workspace-dispatch-pause"),
            );
            if let Some(r) = state.dispatch_resume_review.as_ref().filter(|r| {
                r.bot == state.active_bot_id()
                    && r.chat == state.current().id
                    && !state.current().archived
                    && state.dispatch_pause == Some(r.expected)
            }) {
                entries=entries.child(text(format!("Resume review · paused revision {}. Workspace-wide bounded inventory of eight local queue/policy families; not all external work. Existing approvals and claim checks still apply. No new permissions or automatic replay. Five-minute review.",r.expected.revision)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                for i in &r.inventory {
                    entries = entries.child(
                        text(format!("{} · {} · SHA-256 {}", i.family, i.count, i.digest))
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    );
                }
                let nonce = r.nonce.clone();
                entries = entries
                    .child(
                        Button::new("Confirm reviewed workspace resume")
                            .variant(ButtonVariant::Submit)
                            .disabled(r.expired())
                            .on_press(move |s: &mut State| s.confirm_dispatch_resume(&nonce))
                            .build(kit)
                            .key("workspace-dispatch-resume-confirm"),
                    )
                    .child(
                        Button::new("Discard resume review")
                            .on_press(State::clear_dispatch_review)
                            .build(kit),
                    );
            }
            entries = entries.child(
                Button::new("Inspect workspace pause receipts")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::inspect_dispatch_history)
                    .build(kit)
                    .key("workspace-pause-history"),
            );
            if let Some(rows) = &state.dispatch_history {
                entries=entries.child(text("Newest 32 recorded transitions. Earlier or emergency transitions without a receipt remain unknown. Local metadata only; not proof of external cancellation.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                for r in rows {
                    entries = entries.child(
                        text(format!(
                            "r{} → r{} · {} · UTC {} · {} queue/policy families reviewed",
                            r.previous.revision,
                            r.current.revision,
                            if r.current.paused {
                                "Paused"
                            } else {
                                "Resumed"
                            },
                            r.recorded,
                            r.inventory.len()
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    );
                }
                entries = entries.child(
                    Button::new("Close pause history")
                        .on_press(State::clear_dispatch_review)
                        .build(kit),
                );
            }
        }
        if !state.worker_quarantines.is_empty() {
            entries=entries.child(text("Unknown worker outcomes · capacity held").font(kit.ty.ui_medium).color(kit.c.text_base))
                .child(text("Do not reconcile until you have verified the worker has stopped. This releases capacity only; it does not mark the action successful or authorize another attempt.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            for q in state
                .worker_quarantines
                .iter()
                .filter(|q| q.owner == state.active_bot_id())
            {
                let snap = q.clone();
                entries = entries
                    .child(
                        text(format!(
                            "Run #{} · last recorded UTC epoch {}",
                            q.run, q.last_at
                        ))
                        .font(kit.ty.small),
                    )
                    .child(
                        Button::new("Review worker stop evidence")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.review_worker_reconciliation(&snap))
                            .build(kit)
                            .key(format!("worker-review-{}", q.run)),
                    );
                if state.worker_reconcile_review.as_ref() == Some(q) {
                    entries = entries
                        .child(
                            TextInput::new(&state.worker_stop_evidence)
                                .label("How you verified the worker stopped")
                                .width(None)
                                .height(70.)
                                .on_edit(|s: &mut State| &mut s.worker_stop_evidence)
                                .build(kit)
                                .key("worker-stop-evidence"),
                        )
                        .child(
                            Button::new("I verified stop — release capacity only")
                                .variant(ButtonVariant::Outline)
                                .disabled(state.worker_stop_evidence.text.trim().is_empty())
                                .on_press(State::confirm_worker_stopped)
                                .build(kit),
                        )
                        .child(
                            Button::new("Keep quarantined")
                                .variant(ButtonVariant::Ghost)
                                .on_press(|s: &mut State| s.worker_reconcile_review = None)
                                .build(kit),
                        );
                }
            }
        }
        if let Some(error) = &state.run_error {
            entries = entries.child(
                col()
                    .key("activity-run-error")
                    .w_full()
                    .padding(crate::theme::SPACE_MD)
                    .gap(crate::theme::SPACE_XS)
                    .radius(crate::theme::RADIUS_MD)
                    .fill(kit.c.layer_01)
                    .child(
                        text(error)
                            .role("alert")
                            .font(kit.ty.small)
                            .color(kit.c.danger.fg)
                            .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Dismiss")
                            .variant(ButtonVariant::Outline)
                            .press_on_return(true)
                            .on_press(|s: &mut State| s.run_error = None)
                            .build(kit)
                            .key("activity-run-error-dismiss")
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            );
        }
        if state.unreadable_runs > 0 {
            entries=entries.child(text(format!("{} unreadable run record(s) isolated. Existing chats remain available; records retained for repair.",state.unreadable_runs)).role("alert").color(kit.c.danger.fg).wrap_anywhere());
        }
        if !state.unreadable_schedules.is_empty() {
            entries=entries.child(text(format!("{} unreadable schedule record(s) isolated. Existing chats and healthy schedules remain available; records retained for inspection.",state.unreadable_schedules.len())).role("alert").color(kit.c.danger.fg).wrap_anywhere());
        }
        if state.live_allowed() {
            entries = entries.child(crate::local_routine::card(state, kit));
            entries = entries.child(crate::native_calendar_event::card(state, kit));
            entries = entries.child(crate::synthetic_event_ingress::card(state, kit));
            entries=entries.child(text("Calendar scheduling").font(kit.ty.ui_medium).color(kit.c.text_base))
                .child(text("Explicit dates, finite batches or indefinite daily/weekly reviewed tasks or latest-only local briefings in named IANA zones. Choose DST fold/gap policies; no external calendar connection. Each task date creates a fresh approval proposal; briefings are local-only.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                .child(TextInput::new(&state.calendar_dates).label("Dates YYYY-MM-DD HH:MM; optional second line daily 10, weekly 10, daily forever or weekly forever").width(None).height(95.).on_edit(|s:&mut State|&mut s.calendar_dates).build(kit).key("calendar-dates"))
                .child(TextInput::new(&state.calendar_offset).label("UTC offset minutes or America/Chicago;earlier;skip").width(None).on_edit(|s:&mut State|&mut s.calendar_offset).height(crate::theme::TOUCH_TARGET).build(kit).key("calendar-offset"))
                .child(Button::new(if state.calendar_briefing{"Mode: local briefing"}else{"Mode: reviewed task"}).variant(ButtonVariant::Outline).on_press(|s:&mut State|{s.calendar_briefing=!s.calendar_briefing;s.calendar_preview=None;}).build(kit).key("calendar-mode"));
            if !state.calendar_briefing {
                entries = entries.child(
                    TextInput::new(&state.calendar_task)
                        .label("note: text / checklist: text / reason: instruction")
                        .width(None)
                        .height(75.)
                        .on_edit(|s: &mut State| &mut s.calendar_task)
                        .build(kit)
                        .key("calendar-task"),
                );
            }
            entries = entries.child(
                Button::new("Preview calendar dates")
                    .variant(ButtonVariant::Outline)
                    .on_press(State::preview_calendar)
                    .build(kit)
                    .key("calendar-preview"),
            );
            if let Some(p) = &state.calendar_preview {
                if let Some(rule) = &p.rule {
                    entries=entries.child(text(format!("Indefinite: every {} day(s), {}. {} Coalesces missed occurrences.",rule.days,rule.zone,if p.briefing{"Latest-only local briefing replaces the previous snapshot; pause/resume or cancel in Inbox."}else{"Fresh task approval each time; pause/cancel in Approvals."})).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                }
                for (i, d) in p.due.iter().enumerate() {
                    entries = entries.child(
                        text(p.named_labels.get(i).map_or_else(
                            || crate::calendar_plan::label(*d, p.offsets[i]),
                            |v| format!("{v} · UTC epoch {d}"),
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    );
                }
                for skip in &p.skipped {
                    entries = entries.child(
                        text(skip)
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    );
                }
                entries = entries
                    .child(
                        text(if p.briefing {
                            "Local project briefing at each selected date".into()
                        } else {
                            p.task.clone()
                        })
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Save reviewed calendar dates")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_calendar)
                            .build(kit)
                            .key("calendar-save"),
                    )
                    .child(
                        Button::new("Discard calendar preview")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.calendar_preview = None)
                            .build(kit),
                    );
            }
            if let Some(note) = &state.calendar_notice {
                entries = entries.child(
                    text(note)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
        }
        for schedule in state
            .schedules
            .iter()
            .filter(|s| s.bot == state.active_bot_id())
        {
            let id = schedule.id;
            let mut card = col()
                .w_full()
                .gap(6.)
                .padding(12.)
                .radius(12.)
                .fill(kit.c.layer_01)
                .child(
                    text(format!("Scheduled proposal #{id} · {}", schedule.status))
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    text(format!(
                    "{} \u{b7} {} \u{b7} {}",
                    schedule.timing_label(crate::runs::unix_now()),
                    countdown_label(schedule.due, crate::runs::unix_now()),
                    recurrence_label(schedule.interval)
                ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    text(&schedule.payload)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            if let Some((_, label)) = state
                .schedule_cron_labels
                .iter()
                .find(|(schedule_id, _)| *schedule_id == id)
            {
                card = card.child(
                    text(format!("Cron · {label}"))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
            let inspect = schedule.clone();
            card = card.child(
                Button::new("Inspect recorded occurrences")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.inspect_schedule_occurrences(&inspect))
                    .build(kit)
                    .key(format!("schedule-inspect-{id}")),
            );
            if let Some(v) = state
                .schedule_inspection
                .as_ref()
                .filter(|v| v.schedule == *schedule && v.viewing_chat == state.current().id)
            {
                card=card.child(text(format!("Read-only snapshot at UTC epoch {} · originating chat #{} · {} recorded links ({} shown, newest first).",v.inspected_at,v.schedule.chat,v.total,v.occurrences.len())).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                    .child(text(&v.next).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                for r in &v.occurrences {
                    card = card.child(
                        text(format!(
                            "Due UTC epoch {} · run #{} · {} · stored status: {} · {}",
                            r.due,
                            r.run,
                            r.operation.label(),
                            r.status.label(),
                            r.approval
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    );
                }
                card=card.child(text("Only committed links shown. Missing slots may have coalesced; no generation, delivery or retry inferred. Inspect again for updated status.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                    .child(Button::new("Close occurrence inspection").on_press(|s:&mut State|s.schedule_inspection=None).build(kit));
            }
            if let Some(run) = schedule.run {
                card = card.child(
                    text(format!("Latest review: #{run} · retained in Activity"))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
            if let Some(interval) = schedule.interval
                && matches!(schedule.status.as_str(), "pending" | "paused")
            {
                card = card.child(
                    text(format!(
                        "Every {interval} seconds · missed intervals coalesced"
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                );
            }
            if matches!(schedule.status.as_str(), "pending" | "paused") {
                let snapshot = schedule.clone();
                card = card.child(
                    Button::new("Edit future schedule")
                        .variant(ButtonVariant::Outline)
                        .disabled(
                            !state.live_allowed()
                                || state.calendar_labels.iter().any(|(sid, label)| {
                                    *sid == id && label.starts_with("Indefinite named routine")
                                }),
                        )
                        .on_press(move |s: &mut State| s.start_schedule_edit(&snapshot))
                        .build(kit)
                        .key(format!("schedule-{id}-edit")),
                );
                if state
                    .schedule_edit
                    .as_ref()
                    .is_some_and(|e| e.id == id && e.bot == schedule.bot)
                {
                    if state.cron_edit_raw.is_some() {
                        card = card
                            .child(
                                TextInput::new(&state.schedule_edit_text)
                                    .label(
                                        "Cron expression | IANA zone | fold | operation: payload",
                                    )
                                    .width(None)
                                    .on_edit(|s: &mut State| &mut s.schedule_edit_text)
                                    .height(crate::theme::TOUCH_TARGET)
                                    .build(kit)
                                    .key(format!("schedule-{id}-edit-text")),
                            )
                            .child(
                                Button::new("Review exact named cron edit")
                                    .variant(ButtonVariant::Outline)
                                    .disabled(
                                        !state.live_allowed()
                                            || state.current().id != schedule.chat,
                                    )
                                    .on_press(State::review_cron_edit)
                                    .build(kit)
                                    .key(format!("schedule-{id}-cron-review")),
                            );
                        if let Some(r) = state
                            .cron_edit_review
                            .as_ref()
                            .filter(|r| r.raw == state.schedule_edit_text.text)
                        {
                            card=card.child(text(format!("Reviewed rule: {} | {} | {}\nNext: {} · UTC {}\nExact payload: {}. Existing occurrences unchanged; new work still requires approval.",r.rule.expression,r.rule.zone,r.rule.fold.label(),r.label,r.due,r.payload)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                                .child(Button::new("Save reviewed named cron").variant(ButtonVariant::Submit).press_on_return(true).on_press(State::save_schedule_edit).build(kit).key(format!("schedule-{id}-edit-save")));
                        }
                        card = card.child(
                            Button::new("Discard edit")
                                .variant(ButtonVariant::Outline)
                                .on_press(State::discard_schedule_edit)
                                .build(kit)
                                .key(format!("schedule-{id}-edit-discard")),
                        );
                    } else {
                        let preview = crate::schedule::preview(
                            &state.schedule_edit_text.text,
                            crate::runs::unix_now(),
                            state.schedule_edit_recurring,
                        );
                        let label=match &preview{
                        Ok(p)=>format!("Dry run only: {} in {} seconds after save. {}. No task or approval created. Payload: {}",p.operation.label(),p.due.saturating_sub(crate::runs::unix_now()),p.interval.map_or_else(||"One time".into(),|n|format!("Repeat every {n} seconds")),p.payload),
                        Err(_)=>"Use seconds followed by note:, checklist: or reason:. Recurring minimum 60 seconds.".into()
                    };
                        let unchanged = state.schedule_edit.as_ref() == Some(schedule);
                        card = card
                            .child(
                                TextInput::new(&state.schedule_edit_text)
                                    .label("Delay and proposal text")
                                    .width(None)
                                    .on_edit(|s: &mut State| &mut s.schedule_edit_text)
                                    .height(crate::theme::TOUCH_TARGET)
                                    .build(kit)
                                    .key(format!("schedule-{id}-edit-text")),
                            )
                            .child(
                                Button::new(if state.schedule_edit_recurring {
                                    "Recurring · change to one time"
                                } else {
                                    "One time · change to recurring"
                                })
                                .variant(ButtonVariant::Outline)
                                .on_press(|s: &mut State| {
                                    s.schedule_edit_recurring = !s.schedule_edit_recurring
                                })
                                .build(kit)
                                .key(format!("schedule-{id}-edit-repeat")),
                            )
                            .child(
                                text(label)
                                    .font(kit.ty.small)
                                    .color(kit.c.text_base)
                                    .wrap_anywhere(),
                            )
                            .child(
                                Button::new("Save future schedule")
                                    .variant(ButtonVariant::Submit)
                                    .disabled(
                                        preview.is_err() || !unchanged || !state.live_allowed(),
                                    )
                                    .on_press(State::save_schedule_edit)
                                    .build(kit)
                                    .key(format!("schedule-{id}-edit-save")),
                            )
                            .child(
                                Button::new("Discard edit")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(State::discard_schedule_edit)
                                    .build(kit)
                                    .key(format!("schedule-{id}-edit-discard")),
                            );
                    }
                }
            }
            if schedule.chat == state.current().id && !state.current().archived {
                let snap = schedule.clone();
                card = card
                    .child(
                        Button::new("Inspect schedule lifecycle history")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.inspect_schedule_lifecycle(&snap))
                            .build(kit)
                            .key(format!("schedule-lifecycle-history-{id}")),
                    )
                    .child(crate::schedule::lifecycle_card(
                        kit,
                        schedule,
                        &state.schedule_lifecycle,
                        State::review_schedule_lifecycle,
                        State::confirm_schedule_lifecycle,
                        State::discard_schedule_lifecycle,
                    ));
            }
            if let Some((_, label)) = state
                .calendar_labels
                .iter()
                .find(|(id, _)| *id == schedule.id)
            {
                card = card.child(
                    text(label)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
            entries = entries.child(card.key(format!("schedule-{id}")));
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
                    .wrap_anywhere(),
                )
                .child(
                    text(format!("Destination: {}", run.operation.target()))
                        .key(format!("run-{}-destination", run.id))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted)
                        .wrap_anywhere(),
                )
                .child(
                    text(run.status.label())
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                );
            if let Some((mode, query)) = crate::search::approved_query(run) {
                card=card.child(text("Public search · search_public").font(kit.ty.ui_medium).color(kit.c.text_base).wrap_anywhere())
                    .child(text(format!("Local MCP transport: {}",crate::search::ENDPOINT)).font(kit.ty.small).color(kit.c.text_base).w_full().wrap_anywhere())
                    .child(text(format!("Mode: {mode} · exact query ({} bytes)",query.len())).font(kit.ty.small).color(kit.c.text_muted).wrap_anywhere())
                    .child(text(&query).font(kit.ty.ui).color(kit.c.text_base).w_full().wrap_anywhere())
                    .child(text("Search engines may receive this query after approval. No private profile or memory is attached.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            }
            if let Some(refresh) = crate::search::cache_policy(run) {
                card=card.child(text(if refresh{"Refresh policy: always request a new public search."}else{"Cache policy: reuse this agent’s exact completed search for under six hours; otherwise request a new public search."}).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                if let Some(label) = crate::search::cache_label(run) {
                    card = card.child(
                        text(label)
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    );
                }
            }
            if crate::search::approved_query(run).is_some() {
                let exact = run.payload.clone();
                card = card
                    .child(
                        Button::new("Copy exact search approval payload")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                                tx.copy(exact.clone())
                            })
                            .build(kit)
                            .key(format!("run-{}-copy-payload", run.id))
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        text("Exact serialized payload and pinned tool definition:")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap_anywhere(),
                    );
            }
            card = card.child(
                text(&run.payload)
                    .font(kit.ty.ui)
                    .color(kit.c.text_base)
                    .w_full()
                    .wrap_anywhere(),
            );
            if run.operation.external() {
                card=card.child(text("This action may interact with an external application or local MCP server. Approve only a trusted destination and the exact arguments above. A launcher receipt does not prove a website or app outcome.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            }
            if let Some(context) = &run.context {
                if let Some(source) = &context.resume_data {
                    card=card.child(text("Resume extraction · approving sends the exact extracted text below to your selected ChatGPT plan. No original binary, chat history, memory or candidate profile is sent. The exact text snapshot is retained in local Activity even if denied; a completed result is retained too. Removing the Library original does not erase this history.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                        .child(text(crate::resume_review::user_prompt(source)).font(kit.ty.ui).w_full().wrap_anywhere());
                    if run.status == crate::runs::Status::Completed {
                        let snapshot = run.clone();
                        card = card.child(
                            Button::new("Review extracted candidate facts")
                                .variant(ButtonVariant::Outline)
                                .disabled(!state.live_allowed())
                                .on_press(move |s: &mut State| {
                                    s.review_resume_extraction(&snapshot)
                                })
                                .build(kit)
                                .key(format!("run-{}-review-resume", run.id))
                                .h(crate::theme::TOUCH_TARGET),
                        );
                    }
                }
                if !context.memory_data.is_empty() {
                    card = card.child(
                        text(format!(
                            "Exact memory context: {}\nTrace: {}",
                            context.memory_data, context.memory_trace
                        ))
                        .font(kit.ty.ui)
                        .w_full()
                        .wrap_anywhere(),
                    );
                }
                if !context.personal_data.is_empty() {
                    card = card
                        .child(
                            text("Exact approved personal context:")
                                .font(kit.ty.small)
                                .color(kit.c.text_muted)
                                .wrap_anywhere(),
                        )
                        .child(
                            text(&context.personal_data)
                                .font(kit.ty.ui)
                                .color(kit.c.text_base)
                                .wrap_anywhere(),
                        );
                }
                card = card
                    .child(
                        text(context.destination())
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .w_full()
                            .wrap_anywhere(),
                    )
                    .child(
                        text("Exact bot instructions sent with this prompt:")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap_anywhere(),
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
                        .wrap_anywhere(),
                    );
            }
            if let Some(error) = &run.error {
                card = card.child(
                    text(error)
                        .font(kit.ty.small)
                        .color(kit.c.danger.fg)
                        .wrap_anywhere(),
                );
            }
            if state.can_stop_run(run.id) {
                let id = run.id;
                card = card.child(
                    Button::new("Stop run")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.stop_run(id))
                        .build(kit)
                        .key(format!("run-{id}-stop"))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            if run.operation == crate::runs::Operation::McpList
                && run.status == crate::runs::Status::Completed
                && run.chat == state.current().id
            {
                let command = format!("/suggest-mcp {} * ", run.id);
                card=card.child(Button::new("Suggest MCP actions").disabled(!state.live_allowed()).variant(ButtonVariant::Outline)
                    .on_press(move|s:&mut State|s.prepare_tool(&command)).build(kit).key(format!("run-{}-suggest-mcp",run.id)).h(crate::theme::TOUCH_TARGET))
                    .child(text("Append a task, or replace * with comma-separated tool names for a smaller catalog. Sending prepares a reasoning review, not a tool call.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            }
            if let Some(link) = state
                .coordinator_handoffs
                .iter()
                .find(|h| h.parent == run.id)
            {
                card=card.child(text(format!("Specialist handoff · agent #{} · conversation #{} · recipient proposal #{} · {}",link.recipient,link.chat,link.child,link.status.label())).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                    .child(text("Source completion means the task was handed off, not that the recipient finished it. Private recipient output is not automatically transferred.").font(kit.ty.small).color(kit.c.text_muted).wrap_anywhere());
            }
            if let Some(request) = state.coordinator_requests.iter().find(|q| q.run == run.id) {
                card = card.child(
                    text(format!(
                        "Reviewed planning request · goal #{}{}",
                        request.goal,
                        request.predecessor.map_or_else(String::new, |id| format!(
                            " · revises blocked plan #{id}"
                        ))
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                );
                if run.status == crate::runs::Status::Completed && run.chat == state.current().id {
                    let open = run.clone();
                    let discard = run.clone();
                    card=card.child(text("Suggestions are inert. Review or edit the ordered steps before creating a plan. Each step still requires separate approval.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                        .child(Button::new("Review proposed plan").variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.begin_coordinator_review(&open)).build(kit).key(format!("run-{}-review-plan",run.id)).h(crate::theme::TOUCH_TARGET))
                        .child(Button::new("Dismiss suggestion").variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.dismiss_coordinator_plan(&discard)).build(kit).key(format!("run-{}-dismiss-plan",run.id)).h(crate::theme::TOUCH_TARGET));
                    if state.coordinator_edit.as_ref() == Some(run) {
                        card = card
                            .child(
                                TextInput::new(&state.coordinator_text)
                                    .label("Ordered steps: note:, checklist:, reason:")
                                    .width(None)
                                    .height(140.)
                                    .on_edit(|s: &mut State| &mut s.coordinator_text)
                                    .build(kit)
                                    .key("coordinator-steps"),
                            )
                            .child(
                                text(&state.coordinator_text.text)
                                    .font(kit.ty.small)
                                    .color(kit.c.text_base)
                                    .wrap_anywhere(),
                            )
                            .child(
                                Button::new("Create reviewed plan")
                                    .variant(ButtonVariant::Submit)
                                    .on_press(State::save_coordinator_plan)
                                    .build(kit)
                                    .key("coordinator-save")
                                    .h(crate::theme::TOUCH_TARGET),
                            )
                            .child(
                                Button::new("Discard edit")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(State::discard_coordinator_edit)
                                    .build(kit)
                                    .key("coordinator-discard")
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                    }
                }
            }
            if let Some(req) = state.team_assists.iter().find(|q| q.run == run.id) {
                card = card.child(
                    text("Reviewed AI assistance · output is inert")
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
                if run.status == crate::runs::Status::Completed && run.chat == state.current().id {
                    let snapshot = run.clone();
                    match req.input {
                        crate::team_ai::Input::AgentTemplate { .. } => {
                            card = card.child(
                                Button::new("Open AI agent draft")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.review_ai_agent_template(&snapshot)
                                    })
                                    .build(kit)
                                    .key(format!("assist-agent-template-{}", run.id))
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                        }
                        crate::team_ai::Input::Select { .. } => {
                            card = card.child(
                                Button::new("Prepare recommended handoff")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.review_specialist_ai(&snapshot)
                                    })
                                    .build(kit)
                                    .key(format!("assist-select-{}", run.id))
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                        }
                        crate::team_ai::Input::ExtractSkill { .. } => {
                            card = card.child(
                                Button::new("Review extracted skill draft")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.review_extracted_skill(&snapshot)
                                    })
                                    .build(kit)
                                    .key(format!("assist-skill-{}", run.id))
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                        }
                        crate::team_ai::Input::Plan { .. } => {
                            card = card.child(
                                Button::new("Review proposed team plan")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| s.review_team_plan(&snapshot))
                                    .build(kit)
                                    .key(format!("assist-team-plan-{}", run.id))
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                            if state.team_plan_edit.as_ref() == Some(run) {
                                card = card.child(
                                    TextInput::new(&state.team_plan_text)
                                        .label("Editable team tasks (JSON)")
                                        .width(None)
                                        .height(160.)
                                        .on_edit(|s: &mut State| &mut s.team_plan_text)
                                        .build(kit)
                                        .key("team-plan-review-text"),
                                );
                                if let Ok(tasks) =
                                    crate::team_batches::parse(&state.team_plan_text.text)
                                {
                                    for t in tasks {
                                        card=card.child(text(format!("Task {} · agent #{}/chat #{} · depends on {:?} · {}",t.id,t.bot,t.chat,t.dependencies,t.task)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                                    }
                                }
                                card = card
                                    .child(
                                        Button::new("Save reviewed team plan")
                                            .variant(ButtonVariant::Submit)
                                            .disabled(
                                                crate::team_batches::parse(
                                                    &state.team_plan_text.text,
                                                )
                                                .is_err()
                                                    || !state.live_allowed(),
                                            )
                                            .on_press(State::save_team_plan)
                                            .build(kit)
                                            .key("team-plan-review-save")
                                            .h(crate::theme::TOUCH_TARGET),
                                    )
                                    .child(
                                        Button::new("Discard team draft")
                                            .variant(ButtonVariant::Outline)
                                            .on_press(State::discard_team_plan)
                                            .build(kit)
                                            .key("team-plan-review-discard")
                                            .h(crate::theme::TOUCH_TARGET),
                                    );
                            }
                        }
                        crate::team_ai::Input::Synthesize
                        | crate::team_ai::Input::SynthesizeBatch { .. }
                        | crate::team_ai::Input::GroupReply { .. } => {}
                    }
                }
            }
            if run.operation == crate::runs::Operation::Reason
                && run.status == crate::runs::Status::Completed
                && run.chat == state.current().id
                && !state.is_memory_skill_run(run.id)
            {
                let learn = run.clone();
                card = card.child(
                    Button::new("Review learning excerpt")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_run_learning(&learn))
                        .build(kit)
                        .key(format!("learn-run-{}", run.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
                let source = run.id;
                card = card.child(
                    Button::new("Prepare AI skill extraction")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.request_team_assist(crate::team_ai::Input::ExtractSkill { source })
                        })
                        .build(kit)
                        .key(format!("extract-skill-{}", run.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
                let snapshot = run.clone();
                card = card.child(
                    Button::new("Draft reusable skill from experience")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.begin_skill(&snapshot))
                        .build(kit)
                        .key(format!("skill-draft-{}", run.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
                if state.skill_edit.as_ref() == Some(run) {
                    card = card
                        .child(
                            TextInput::new(&state.skill_name)
                                .label("Skill name")
                                .width(None)
                                .on_edit(|s: &mut State| &mut s.skill_name)
                                .height(crate::theme::TOUCH_TARGET)
                                .build(kit),
                        )
                        .child(
                            TextInput::new(&state.skill_text)
                                .label("Reviewed instruction lines")
                                .width(None)
                                .height(100.)
                                .on_edit(|s: &mut State| &mut s.skill_text)
                                .build(kit),
                        )
                        .child(
                            Button::new("Save local skill")
                                .variant(ButtonVariant::Submit)
                                .on_press(State::save_skill)
                                .build(kit)
                                .h(crate::theme::TOUCH_TARGET),
                        );
                }
                if state.coordinator_handoffs.iter().any(|h| h.child == run.id)
                    && run.result.is_some()
                {
                    if run.chat == state.current().id && !state.current().archived {
                        if let Some(h) = state
                            .coordinator_handoffs
                            .iter()
                            .find(|h| h.child == run.id)
                        {
                            let bot = run.bot;
                            let chat = run.chat;
                            let parent = h.parent;
                            card = card.child(
                                Button::new("Inspect shared excerpt / withdrawal receipt")
                                    .variant(ButtonVariant::Outline)
                                    .on_press(move |s: &mut State| {
                                        s.inspect_share_withdrawal(bot, chat, parent)
                                    })
                                    .build(kit)
                                    .key(format!("handoff-withdraw-inspect-{parent}"))
                                    .h(crate::theme::TOUCH_TARGET),
                            );
                            if let Some(shared) = state
                                .share_withdrawable
                                .iter()
                                .find(|v| v.parent == parent && v.child == run.id)
                            {
                                let snap = shared.clone();
                                card = card
                                    .child(
                                        text(&shared.body)
                                            .font(kit.ty.small)
                                            .color(kit.c.text_base)
                                            .wrap_anywhere(),
                                    )
                                    .child(
                                        Button::new("Review withdrawal of exact excerpt")
                                            .on_press(move |s: &mut State| {
                                                s.review_share_withdrawal(bot, chat, &snap)
                                            })
                                            .build(kit)
                                            .key(format!("handoff-withdraw-review-{parent}"))
                                            .h(crate::theme::TOUCH_TARGET),
                                    );
                            }
                            if let Some((shared, r, _)) = &state.share_withdrawal {
                                if r.parent == parent
                                    && r.source_bot == bot
                                    && r.source_chat == chat
                                {
                                    let nonce = r.nonce.clone();
                                    card=card.child(text(crate::team_registry::WITHDRAWAL_SCOPE).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(text(&shared.body).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(text(format!("Parent run #{} · recipient agent #{} · SHA-256 {} · five-minute review",r.parent,r.lead_bot,r.digest)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(Button::new("Confirm excerpt withdrawal").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_share_withdrawal(&nonce)).build(kit).key(format!("handoff-withdraw-confirm-{parent}")).h(crate::theme::TOUCH_TARGET)).child(Button::new("Discard withdrawal review").on_press(State::clear_share_withdrawal).build(kit).h(crate::theme::TOUCH_TARGET));
                                }
                            }
                            if let Some(r) = state.share_withdrawal_receipt.as_ref().filter(|r| {
                                r.review.parent == parent
                                    && r.review.source_bot == bot
                                    && r.review.source_chat == chat
                            }) {
                                card = card
                                    .child(
                                        text(format!(
                                            "Excerpt withdrawn UTC {} · SHA-256 {}",
                                            r.withdrawn_at, r.review.digest
                                        ))
                                        .font(kit.ty.small)
                                        .color(kit.c.text_base)
                                        .wrap_anywhere(),
                                    )
                                    .child(
                                        text(crate::team_registry::WITHDRAWAL_SCOPE)
                                            .font(kit.ty.small)
                                            .color(kit.c.text_base)
                                            .wrap_anywhere(),
                                    );
                            }
                        }
                    }
                    let snapshot = run.clone();
                    card = card.child(
                        Button::new("Review exact excerpt to share")
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.begin_handoff_share(&snapshot))
                            .build(kit)
                            .key(format!("share-handoff-{}", run.id))
                            .h(crate::theme::TOUCH_TARGET),
                    );
                    if state.share_edit.as_ref() == Some(run) {
                        card=card.child(text("Only this exact selected text will be copied to the originating coordinator. Paste a contiguous excerpt from the result above (up to 2000 UTF-8 bytes).").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                            .child(TextInput::new(&state.share_text).label("Exact shared excerpt").width(None).height(110.).on_edit(|s:&mut State|&mut s.share_text).build(kit).key("handoff-share-text"))
                            .child(text(&state.share_text.text).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                            .child(Button::new("Share reviewed excerpt").variant(ButtonVariant::Submit).disabled(state.share_text.text.trim().is_empty()||state.share_text.text.len()>2000).on_press(State::save_handoff_share).build(kit).key("handoff-share-save").h(crate::theme::TOUCH_TARGET))
                            .child(Button::new("Discard share").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.share_edit=None).build(kit).h(crate::theme::TOUCH_TARGET));
                    }
                }
            }
            if run.status == crate::runs::Status::Completed
                && state.pending_suggestions.contains(&run.id)
            {
                let snapshot = run.clone();
                card=card.child(text("Model-suggested actions are untrusted. Create separate review proposals only; each requires your approval.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                    .child(Button::new("Review suggested actions").disabled(!state.live_allowed()).variant(ButtonVariant::Outline)
                        .on_press(move|s:&mut State|s.review_suggestions(&snapshot)).build(kit).key(format!("run-{}-review-suggestions",run.id)).h(crate::theme::TOUCH_TARGET));
            }
            if run.operation == crate::runs::Operation::FetchWebsite
                && run.status == crate::runs::Status::Completed
                && crate::records::Source::from_url(&run.payload).is_some()
            {
                if state.saved_sources.contains(&run.id) {
                    card = card.child(
                        text("Saved source observations · Library")
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    );
                } else {
                    let snapshot = run.clone();
                    card=card.child(text("Save the returned public job listings as local agent-owned records. No submission or account action.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                        .child(Button::new("Save job records").disabled(!state.live_allowed()).variant(ButtonVariant::Outline).press_on_return(true)
                            .on_press(move|s:&mut State|s.save_source_records(&snapshot)).build(kit).key(format!("run-{}-save-records",run.id)).h(44.));
                }
            }
            if run.status == crate::runs::Status::Completed && run.result.is_some() {
                let snapshot = run.clone();
                card = card.child(
                    Button::new("Export result")
                        .variant(ButtonVariant::Outline)
                        .disabled(!state.live_allowed())
                        .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                            let snapshot = snapshot.clone();
                            tx.save_file(
                                rune::file_dialog::FileDialogOptions {
                                    title: "Export reviewed result as a new file".into(),
                                    file_name: Some(format!("tara-result-{}.txt", snapshot.id)),
                                    ..Default::default()
                                },
                                move |s: &mut State, result, _| match result {
                                    Ok(Some(path)) => s.export_run_result(&snapshot, &path),
                                    Ok(None) => {}
                                    Err(_) => {
                                        s.run_error = Some(
                                            "The save dialog could not open. No file written."
                                                .into(),
                                        )
                                    }
                                },
                            );
                        })
                        .build(kit)
                        .key(format!("run-{}-export", run.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            if let Some(repo) = crate::github_public::summary(run) {
                card = card
                    .child(
                        text(format!(
                            "Public repository snapshot (historical, untrusted metadata) · {}",
                            repo.full_name
                        ))
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    )
                    .child(
                        text(repo.url)
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(
                        text(format!(
                            "Default branch: {} · language: {} · stars: {} · archived: {}",
                            repo.branch,
                            repo.language.as_deref().unwrap_or("Not supplied"),
                            repo.stars,
                            repo.archived
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    )
                    .child(
                        text(
                            repo.description
                                .as_deref()
                                .unwrap_or("No supplied description"),
                        )
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    );
            }
            if let Some(hits) = crate::search::results(run) {
                card = card.child(
                    text(format!(
                        "{} public search snapshots · unverified results",
                        hits.len()
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .wrap_anywhere(),
                );
                for (i, hit) in hits.into_iter().enumerate() {
                    let mut item = col()
                        .gap(5.)
                        .padding(8.)
                        .radius(8.)
                        .fill(kit.c.layer_02)
                        .child(
                            text(&hit.title)
                                .font(kit.ty.ui_medium)
                                .color(kit.c.text_base)
                                .wrap_anywhere(),
                        )
                        .child(
                            text(&hit.url)
                                .font(kit.ty.small)
                                .color(kit.c.text_muted)
                                .wrap_anywhere(),
                        )
                        .child(
                            text(&hit.snippet)
                                .font(kit.ty.small)
                                .color(kit.c.text_base)
                                .wrap_anywhere(),
                        );
                    if let Some(command) = hit.board {
                        item = item.child(
                            Button::new("Prepare reviewed board retrieval")
                                .variant(ButtonVariant::Outline)
                                .disabled(!state.live_allowed() || run.chat != state.current().id)
                                .on_press(move |s: &mut State| s.prepare_tool(&command))
                                .build(kit)
                                .key(format!("search-board-{}-{i}", run.id))
                                .h(crate::theme::TOUCH_TARGET),
                        );
                    }
                    card = card.child(item.key(format!("search-result-{}-{i}", run.id)));
                }
            } else if let Some(result) = &run.result {
                card = card.child(
                    text(result)
                        .font(kit.ty.ui)
                        .color(kit.c.text_base)
                        .w_full()
                        .wrap_anywhere(),
                );
            }
            if run.status == crate::runs::Status::AwaitingApproval
                && run.operation.is_tool()
                && state
                    .preflight_policy
                    .is_some_and(|p| p.bot == run.bot && p.required)
            {
                let snap = run.clone();
                card=card.child(text("Required local preflight: exact registered payload shape, current owner/chat, restrictions and pause state. Does not verify external destination or substitute for approval. Valid for five minutes; run again if expired.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                    .child(Button::new("Run local security preflight").disabled(run.chat!=state.current().id||!state.live_allowed()).variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.check_tool_preflight(&snap)).build(kit).key(format!("run-{}-preflight",run.id)).h(crate::theme::TOUCH_TARGET));
            }
            if matches!(
                run.status,
                crate::runs::Status::Denied
                    | crate::runs::Status::Revoked
                    | crate::runs::Status::Cancelled
                    | crate::runs::Status::Failed
                    | crate::runs::Status::OutcomeUnknown
            ) {
                card = card.child(
                    text(format!(
                        "Decision outcome: {} \u{b7} no further approval action is available for this receipt.",
                        run.status.label()
                    ))
                    .key(format!("run-{}-outcome", run.id))
                    .role("status")
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .wrap_anywhere(),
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
                        .h(crate::theme::TOUCH_TARGET)
                        .key(format!("run-{}-{}", run.id, label.to_lowercase()))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            entries = entries.child(card);
        }
        if count == 0 && !state.is_demo() {
            entries = entries.child(activity_state_card(
                "activity-approvals-empty",
                activity_empty_copy(1),
                kit,
            ));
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
                                    .wrap_anywhere(),
                            )
                            .child(
                                text(detail)
                                    .font(kit.ty.ui)
                                    .color(kit.c.text_muted)
                                    .wrap_anywhere(),
                            )
                            .child(
                                text("Local preview · no external approval recorded")
                                    .font(kit.ty.small)
                                    .color(kit.c.text_muted)
                                    .wrap_anywhere(),
                            ),
                    ),
            );
        }
    } else if state.activity_tab == 2 {
        entries = entries
            .child(
                col()
                    .w_full()
                    .padding(crate::theme::SPACE_MD)
                    .gap(crate::theme::SPACE_XS)
                    .radius(crate::theme::RADIUS_MD)
                    .fill(kit.c.layer_01)
                    .key("identity-card")
                    .child(
                        text(&state.profile.name)
                            .font(kit.ty.body_medium)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(
                        text("Identity, Soul and Memory for this agent.")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap(),
                    ),
            )
            .child(
                text("VIBE")
                    .font(kit.ty.small)
                    .color(kit.c.text_muted)
                    .key("identity-vibe-label"),
            )
            .child(
                text({
                    let vibe = state
                        .bots
                        .iter()
                        .find(|b| b.id == state.active_bot_id())
                        .map(|b| b.instructions.trim().to_owned())
                        .unwrap_or_default();
                    if vibe.is_empty() {
                        "No vibe set yet. Edit Soul to describe how this agent should sound.".to_owned()
                    } else {
                        vibe.chars().take(280).collect::<String>()
                    }
                })
                .font(kit.ty.ui)
                .color(kit.c.text_base)
                .wrap_anywhere()
                .key("identity-vibe"),
            )
            .child(
                Button::new("Edit")
                    .variant(ButtonVariant::Outline)
                    .press_on_return(true)
                    .on_press(State::open_soul)
                    .build(kit)
                    .key("identity-edit")
                    .h(44.0)
                    .radius(22.0),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        col()
                            .key("identity-soul-card")
                            .grow(1.0)
                            .min_w(0.0)
                            .h(132.0)
                            .padding(12.0)
                            .gap(4.0)
                            .radius(16.0)
                            .fill(rune::color::hex("#5b4232").unwrap())
                            .child(text("SOUL").font(kit.ty.ui_medium).color(rune::Color::WHITE))
                            .child(text("ACCESS WITH CARE").font(kit.ty.small).color(rune::Color::WHITE.alpha(0.8)))
                            .child(text(format!("Revision {}", state.intelligence.soul.as_ref().map_or(0, |s| s.revision))).font(kit.ty.small).color(rune::Color::WHITE.alpha(0.8)))
                            .child(
                                Button::new("Open Soul")
                                    .variant(ButtonVariant::Ghost)
                                    .press_on_return(true)
                                    .on_press(State::open_soul)
                                    .build(kit)
                                    .key("identity-soul")
                                    .h(44.0),
                            ),
                    )
                    .child(
                        col()
                            .key("identity-memory-card")
                            .grow(1.0)
                            .min_w(0.0)
                            .h(132.0)
                            .padding(12.0)
                            .gap(4.0)
                            .radius(16.0)
                            .fill(rune::color::hex("#4b2a6b").unwrap())
                            .child(text("MEMORY").font(kit.ty.ui_medium).color(rune::Color::WHITE))
                            .child(text("ACCESS WITH CARE").font(kit.ty.small).color(rune::Color::WHITE.alpha(0.8)))
                            .child(text(if state.intelligence.memories.is_empty() { "Review remembered facts".to_owned() } else { format!("{} in current scope", state.intelligence.memories.len()) }).font(kit.ty.small).color(rune::Color::WHITE.alpha(0.8)).wrap())
                            .child(
                                Button::new("Open Memory")
                                    .variant(ButtonVariant::Ghost)
                                    .press_on_return(true)
                                    .on_press(State::open_memories)
                                    .build(kit)
                                    .key("identity-memory")
                                    .h(44.0),
                            ),
                    ),
            )
            .child(
                Button::new("Inspect request context")
                    .on_press(State::preview_context)
                    .build(kit)
                    .key("identity-context")
                    .h(44.0),
            );
    } else if state.live_allowed() {
        entries=entries.child(text("Local deadline inbox").font(kit.ty.ui_medium).color(kit.c.text_base))
            .child(text("Recorded overdue project, milestone and responsibility snapshots. Monitoring is optional and agent-specific. Generic desktop alerts are separately enabled; no email or external delivery.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
            .child(Button::new("Scan local deadlines now").variant(ButtonVariant::Outline).on_press(State::scan_deadlines).build(kit).key("scan-deadlines").h(crate::theme::TOUCH_TARGET))
            .child(Button::new(if state.deadline_monitor.is_some_and(|m|m.bot==state.active_bot_id()&&m.enabled){"Disable persistent deadline monitoring"}else{"Enable persistent deadline monitoring"}).variant(ButtonVariant::Outline).on_press(State::toggle_deadline_monitor).build(kit).key("monitor-deadlines").h(crate::theme::TOUCH_TARGET));
        if let Some(m) = state
            .deadline_monitor
            .filter(|m| m.bot == state.active_bot_id())
        {
            entries = entries.child(
                text(format!(
                    "Persistent monitor: {} · {}",
                    if m.enabled { "enabled" } else { "disabled" },
                    if m.at_capacity {
                        "Active or retained capacity reached; monitoring stopped"
                    } else {
                        "local inbox only"
                    }
                ))
                .font(kit.ty.small)
                .color(kit.c.text_base)
                .wrap_anywhere(),
            );
        }
        entries=entries.child(Button::new(if state.desktop_alert_policy.is_some_and(|p|p.enabled&&p.owner==state.active_bot_id()){"Disable generic desktop alerts"}else{"Review enable generic desktop alerts for future deadlines"}).variant(ButtonVariant::Outline).on_press(State::toggle_desktop_deadline_alert).build(kit).key("desktop-alert-toggle").h(crate::theme::TOUCH_TARGET))
        .child(text(format!("Desktop notification requests accepted: {} · unknown: {}. Generic message only; acceptance is not proof of display.",state.desktop_alert_counts.0,state.desktop_alert_counts.1)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
        if let Some((r, until)) = state.desktop_alert_review.as_ref().filter(|(r, _)| {
            r.evidence.owner == state.active_bot_id() && r.evidence.chat == state.current().id
        }) {
            let nonce = r.nonce.clone();
            entries=entries.child(text("Exact future-only generic desktop alert policy. No private text or remote delivery.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(text(serde_json::to_string_pretty(&r.evidence).unwrap_or_default()).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(Button::new("Confirm reviewed local desktop alert enable").disabled(std::time::Instant::now()>=*until).on_press(move|s:&mut State|s.confirm_desktop_alert_enable(&nonce)).build(kit).h(crate::theme::TOUCH_TARGET)).child(Button::new("Discard alert review").on_press(State::clear_desktop_alert_review).build(kit).h(crate::theme::TOUCH_TARGET));
        }
        entries = entries.child(
            Button::new("Inspect desktop alert policy and delivery history")
                .on_press(State::inspect_desktop_alert_history)
                .build(kit)
                .key("desktop-alert-history")
                .h(crate::theme::TOUCH_TARGET),
        );
        if let Some((owner, chat, h)) = state
            .desktop_alert_history
            .as_ref()
            .filter(|(b, c, _)| *b == state.active_bot_id() && *c == state.current().id)
        {
            let _ = (owner, chat);
            entries=entries.child(text(format!("{} policy receipts; newest {} of {} claims. Missing transition revisions are legacy or supplementary history unavailable. Accepted means local request accepted, never proof of human receipt.",h.policy.len(),h.deliveries.len(),h.delivery_count)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            for r in &h.policy {
                entries = entries
                    .child(
                        text(format!(
                            "Policy r{} · {} · UTC {} · SHA-256 {}",
                            r.evidence.after.revision, r.evidence.action, r.at, r.digest
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    )
                    .child(
                        text(serde_json::to_string_pretty(&r.evidence).unwrap_or_default())
                            .font(kit.ty.small)
                            .color(kit.c.text_base)
                            .wrap_anywhere(),
                    );
            }
            for d in &h.deliveries {
                entries=entries.child(text(format!("Deadline #{} · {} · policy r{} pause r{} · monitor {:?} · UTC {} · source digest {}",d.item,d.status,d.policy_revision,d.pause_revision,d.monitor_revision,d.claimed_at,d.digest.as_deref().unwrap_or("legacy unknown"))).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            }
            entries = entries.child(
                Button::new("Close desktop alert history")
                    .on_press(State::clear_desktop_alert_review)
                    .build(kit)
                    .h(crate::theme::TOUCH_TARGET),
            );
        }
        if let Some(note) = &state.deadline_notice {
            entries = entries.child(
                text(note)
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
            );
        }
        entries=entries.child(text("Scheduled local briefings").font(kit.ty.ui_medium).color(kit.c.text_base)).child(text("Set dates in Approvals. Due briefings generate while the app is open or the supervised proposal worker is running, unless dispatch is paused. Recurring policies retain only their latest snapshot and up to twelve new delivery receipts (metadata only).").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
        if let Some(note) = &state.calendar_notice {
            entries = entries.child(
                text(note)
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
            );
        }
        for b in state
            .scheduled_briefings
            .iter()
            .filter(|b| b.bot == state.active_bot_id())
            .rev()
            .take(20)
        {
            let mut card = col()
                .w_full()
                .gap(5.)
                .padding(10.)
                .radius(9.)
                .fill(kit.c.layer_01)
                .child(
                    text(format!(
                        "{} · {}",
                        b.status,
                        if b.named_label.is_empty() {
                            crate::calendar_plan::label(b.due, b.offset)
                        } else {
                            b.named_label.clone()
                        }
                    ))
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                );
            if let Some(body) = &b.body {
                card = card.child(
                    text(body)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
            if b.status == "pending" {
                let snap = b.clone();
                card = card.child(
                    Button::new("Cancel scheduled briefing")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.cancel_briefing(&snap))
                        .build(kit)
                        .key(format!("briefing-cancel-{}", b.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            entries = entries.child(card.key(format!("scheduled-briefing-{}", b.id)));
        }
        for b in state
            .recurring_briefings
            .iter()
            .filter(|b| b.bot == state.active_bot_id())
            .take(32)
        {
            let mut card = col()
                .w_full()
                .gap(5.)
                .padding(10.)
                .radius(9.)
                .fill(kit.c.layer_01)
                .child(
                    text(format!(
                        "Recurring briefing #{} · {} · {} deliveries",
                        b.id, b.status, b.deliveries
                    ))
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                )
                .child(
                    text(format!(
                        "{} · latest-only content",
                        if b.status == "active" {
                            format!("Next reviewed date: {}", b.named_label)
                        } else {
                            "No active next date".into()
                        }
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                );
            if let Some(body) = &b.body {
                card = card.child(
                    text(body)
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            }
            if b.deliveries > 0 {
                card=card.child(text(format!("{} recent receipt(s) retained; {} older deliveries without retained receipts. Receipt is local generation, not notification display.",b.receipts.len(),b.deliveries.saturating_sub(b.receipts.len() as i64))).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
                for r in &b.receipts {
                    card = card.child(
                        text(format!(
                            "#{} · due UTC {} · generated UTC {} · SHA-256 {}",
                            r.ordinal, r.due, r.generated, r.digest
                        ))
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                    );
                }
            }
            if b.status != "cancelled" && b.chat == state.current().id {
                let snap = b.clone();
                card = card.child(
                    Button::new(if b.status == "active" {
                        "Review pause"
                    } else {
                        "Review resume"
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_briefing_policy(&snap))
                    .build(kit)
                    .key(format!("briefing-policy-{}", b.id))
                    .h(crate::theme::TOUCH_TARGET),
                );
                if let Some(r) = state
                    .briefing_policy_review
                    .as_ref()
                    .filter(|r| r.briefing == *b)
                {
                    card=card.child(text(match &r.resume{Some(o)=>format!("Resume exact policy r{} at {}. Skip missed dates; no external action.",b.revision,o.label),None=>format!("Pause exact policy r{}; retain latest content and receipts.",b.revision)}).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere())
                        .child(Button::new("Confirm briefing policy change").variant(ButtonVariant::Submit).on_press(State::apply_briefing_policy).build(kit).key("briefing-policy-confirm").h(crate::theme::TOUCH_TARGET))
                        .child(Button::new("Discard policy review").on_press(|s:&mut State|s.briefing_policy_review=None).build(kit).h(crate::theme::TOUCH_TARGET));
                }
            }
            if b.status != "cancelled" {
                let snap = b.clone();
                card = card.child(
                    Button::new("Cancel recurring briefing")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.cancel_recurring_briefing(&snap))
                        .build(kit)
                        .key(format!("recurring-briefing-cancel-{}", b.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            entries = entries.child(card.key(format!("recurring-briefing-{}", b.id)));
        }
        entries=entries.child(text("200 active records; dismissed rows retain exact occurrence identity and desktop evidence. 4096 retained per agent, 65536 globally; no automatic pruning or reissue. Restart monitoring explicitly after active capacity recovery.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(Button::new("Inspect reviewed inbox history").on_press(State::inspect_deadline_history).build(kit).key("deadline-history").h(crate::theme::TOUCH_TARGET));
        if let Some((bot, chat, rows)) = state
            .deadline_history
            .as_ref()
            .filter(|(b, c, _)| *b == state.active_bot_id() && *c == state.current().id)
        {
            let _ = (bot, chat);
            entries=entries.child(text("Newest 200 reviewed transitions; older or legacy read/dismissal evidence may be unavailable. Local state is not display proof.").font(kit.ty.small).color(kit.c.text_base).wrap_anywhere());
            for r in rows {
                entries = entries.child(
                    text(format!(
                        "Item #{} · {} · UTC {} · source {} #{} r{} · SHA-256 {}",
                        r.evidence.item,
                        r.evidence.action,
                        r.at,
                        r.evidence.kind,
                        r.evidence.source,
                        r.evidence.revision,
                        r.digest
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                );
            }
            entries = entries.child(
                Button::new("Close inbox history")
                    .on_press(State::clear_deadline_review)
                    .build(kit)
                    .h(crate::theme::TOUCH_TARGET),
            );
        }
        let visible = state
            .deadline_inbox
            .iter()
            .filter(|i| i.bot == state.active_bot_id() && !i.dismissed);
        if visible.clone().count() == 0 {
            entries = entries.child(activity_state_card(
                "activity-inbox-empty",
                activity_empty_copy(3),
                kit,
            ));
        }
        for item in visible.take(50) {
            let read = item.clone();
            let dismiss = item.clone();
            let mut card = col()
                .w_full()
                .gap(5.)
                .padding(10.)
                .radius(9.)
                .fill(kit.c.layer_01)
                .child(
                    text(format!(
                        "{} · {}",
                        if item.read { "Read" } else { "Unread" },
                        item.title
                    ))
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                )
                .child(
                    text(format!(
                        "{} #{} v{} · due UTC epoch {} · recorded {}",
                        item.kind, item.source, item.revision, item.due, item.recorded
                    ))
                    .font(kit.ty.small)
                    .color(kit.c.text_base)
                    .wrap_anywhere(),
                )
                .child(
                    text("Historical deadline snapshot; current source may have changed.")
                        .font(kit.ty.small)
                        .color(kit.c.text_base)
                        .wrap_anywhere(),
                );
            if !item.read {
                card = card.child(
                    Button::new("Review mark read")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.change_deadline(&read, false))
                        .build(kit)
                        .key(format!("deadline-read-{}", item.id))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
            card = card.child(
                Button::new("Review dismiss")
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.change_deadline(&dismiss, true))
                    .build(kit)
                    .key(format!("deadline-dismiss-{}", item.id))
                    .h(crate::theme::TOUCH_TARGET),
            );
            if let Some((r, until)) = state
                .deadline_review
                .as_ref()
                .filter(|(r, _)| r.item == *item && r.evidence.chat == state.current().id)
            {
                let nonce = r.nonce.clone();
                card=card.child(text(format!("Exact local {} for item #{} · source r{} · UTC due {}. No delivery or recall claim.",r.evidence.action,item.id,item.revision,item.due)).font(kit.ty.small).color(kit.c.text_base).wrap_anywhere()).child(Button::new("Confirm reviewed inbox change").disabled(std::time::Instant::now()>=*until).on_press(move|s:&mut State|s.confirm_deadline_change(&nonce)).build(kit).h(crate::theme::TOUCH_TARGET)).child(Button::new("Discard review").on_press(State::clear_deadline_review).build(kit).h(crate::theme::TOUCH_TARGET));
            }
            entries = entries.child(card.key(format!("deadline-{}", item.id)));
        }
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
                            .wrap_anywhere(),
                    )
                    .child(
                        text(format!(
                            "{} doesn't have an email address yet",
                            state.profile.name
                        ))
                        .font(kit.ty.ui)
                        .color(kit.c.text_muted)
                        .wrap_anywhere(),
                    )
                    .child(
                        text("Email needs a connected mail service first. Until then, deadline reminders stay in the local inbox above and nothing is sent anywhere.")
                            .role("status")
                            .font(kit.ty.small)
                            .color(kit.c.text_muted)
                            .wrap_anywhere(),
                    )
                    .child(
                        row()
                            .gap(8.0)
                            .center_y()
                            .child(
                                Button::new("Open Connectors")
                                    .variant(ButtonVariant::Submit)
                                    .on_press(|s: &mut State| {
                                        s.open_section(crate::workspace::Section::Connectors)
                                    })
                                    .build(kit)
                                    .key("mail-open-connectors")
                                    .h(crate::theme::TOUCH_TARGET)
                                    .radius(22.0),
                            )
                            .child(
                                Button::new("Create an email")
                                    .on_press(|s: &mut State| {
                                        s.dialog = crate::app::Dialog::EmailPreview
                                    })
                                    .build(kit)
                                    .key("create-email")
                                    .h(crate::theme::TOUCH_TARGET)
                                    .radius(22.0),
                            ),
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

#[cfg(test)]
mod timeline_drilldown_tests {
    use super::{timeline_detail_lines, timeline_toggle};
    use crate::runs::{Operation, Run, Status};

    fn run() -> Run {
        Run {
            id: 7,
            bot: 1,
            chat: 3,
            operation: Operation::Delegate,
            payload: "SECRET-PAYLOAD".into(),
            status: Status::Completed,
            result: Some("SECRET-RESULT".into()),
            context: None,
            error: Some("SECRET-ERROR".into()),
            lease_until: None,
        }
    }

    #[test]
    fn toggle_expands_one_run_and_collapses_it() {
        assert_eq!(timeline_toggle(None, 7), Some(7));
        assert_eq!(timeline_toggle(Some(7), 7), None);
        assert_eq!(timeline_toggle(Some(7), 9), Some(9));
    }

    #[test]
    fn detail_lines_are_safe_metadata_only() {
        let joined = timeline_detail_lines(&run()).join("\n");
        assert!(joined.contains("separately reviewed recipient proposal"));
        assert!(joined.contains("Summary:"));
        assert!(joined.contains("Started: not recorded"));
        assert!(joined.contains("Completed: recorded as completed"));
        assert!(joined.contains("Step receipt: run #7"));
        assert!(joined.contains("Result recorded"));
        assert!(joined.contains("Error recorded"));
        assert!(!joined.contains("SECRET"));
    }
}

#[cfg(test)]
mod tests {
    use super::{activity_empty_copy, countdown_label, recurrence_label};

    #[test]
    fn countdown_and_recurrence_read_as_human_time() {
        assert_eq!(countdown_label(3_720, 0), "in 1h 2m");
        assert_eq!(countdown_label(90, 0), "in 1m 30s");
        assert_eq!(countdown_label(10, 10), "due now");
        assert_eq!(countdown_label(0, 3_600), "overdue by 1h 0m");
        assert_eq!(recurrence_label(Some(86_400)), "Repeats every 1d 0h");
        assert_eq!(recurrence_label(None), "One-time");
    }

    #[test]
    fn empty_copy_covers_each_tab() {
        assert!(activity_empty_copy(0).contains("No recorded runs"));
        assert!(activity_empty_copy(1).contains("No recorded approvals"));
        assert!(activity_empty_copy(3).contains("No active deadline"));
        // Unknown tabs fall back to the timeline copy, never blank.
        assert_eq!(activity_empty_copy(9), activity_empty_copy(0));
    }
}
