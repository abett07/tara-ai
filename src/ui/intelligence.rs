//! Soul, memory and request trace on existing Identity/Bot routes.
use crate::{app::State, widgets::icon_action};
use rune::{El, ScrollSpec, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextArea, TextInput};
fn frame(title: &str, body: El, k: &Kit) -> El {
    col()
        .key("intelligence-page")
        .w_full()
        .h_full()
        .fill(k.c.page)
        .items_center()
        .child(
            row()
                .w_full()
                .padding(12.0)
                .gap(12.0)
                .center_y()
                .child(
                    icon_action(k.glyph.close, "Back")
                        .on_press(State::close_dialog)
                        .build(k)
                        .key("intelligence-back")
                        .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET),
                )
                .child(
                    text(title)
                        .font(k.ty.body_medium)
                        .color(k.c.text_base)
                        .grow(1.0),
                ),
        )
        .child(
            col()
                .key("intelligence-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .items_center()
                .child(
                    col()
                        .w_full()
                        .max_w(700.0)
                        .padding(20.0)
                        .gap(12.0)
                        .child(body),
                )
                .scroll_bar(k),
        )
}
fn button(label: &str) -> Button {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .press_on_return(true)
}
fn error(s: &State, k: &Kit) -> El {
    text(s.intelligence.error.as_deref().unwrap_or(""))
        .role("status")
        .font(k.ty.ui)
        .color(k.c.text_muted)
        .w_full()
        .wrap()
}
/// Editor-toolbar insert: appends a Markdown snippet to the
/// Behavioral instructions draft field (index 6). Draft only;
/// saving still goes through the reviewed Soul save path.
fn soul_insert(s: &mut State, snippet: &str) {
    if let Some(field) = s.intelligence.fields.get_mut(6) {
        let next = format!("{}{snippet}", field.text);
        field.replace_text(next);
    }
}
pub fn soul(s: &State, k: &Kit) -> El {
    let mut body = col()
        .w_full()
        .gap(10.0)
        .child(
            text(format!(
                "Agent #{} · revision {}",
                s.active_bot_id(),
                s.intelligence.soul.as_ref().map_or(0, |s| s.revision)
            ))
            .font(k.ty.ui)
            .color(k.c.text_muted),
        )
        .child(
            text("Local identity document · review changes before saving.")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        )
        .child(
            row()
                .key("soul-toolbar")
                .w_full()
                .gap(8.0)
                .child(button("Heading").on_press(|s: &mut State| soul_insert(s, "\n## Heading\n")).build(k).key("soul-tool-heading").h(44.0))
                .child(button("Bullet").on_press(|s: &mut State| soul_insert(s, "\n- Item")).build(k).key("soul-tool-bullet").h(44.0))
                .child(button("Bold").on_press(|s: &mut State| soul_insert(s, " **bold**")).build(k).key("soul-tool-bold").h(44.0)),
        )
        .child(
            text("Toolbar inserts Markdown into Behavioral instructions.")
                .font(k.ty.small)
                .color(k.c.text_muted)
                .wrap(),
        );
    for (i, label) in [
        "Name",
        "Role",
        "Purpose",
        "Personality",
        "Communication style",
        "Values",
        "Behavioral instructions",
    ]
    .into_iter()
    .enumerate()
    {
        if let Some(field) = s.intelligence.fields.get(i) {
            body = body
                .child(text(label).font(k.ty.ui_medium).color(k.c.text_base))
                .child(
                    if i == 6 {
                        TextArea::new(field)
                            .label(label)
                            .width(None)
                            .on_edit(move |s: &mut State| &mut s.intelligence.fields[i])
                            .build(k)
                            .h(96.0)
                    } else {
                        TextInput::new(field)
                            .label(label)
                            .width(None)
                            .height(44.0)
                            .on_edit(move |s: &mut State| &mut s.intelligence.fields[i])
                            .build(k)
                    }
                    .key(format!("soul-field-{i}")),
                );
        }
    }
    body = body.child(error(s, k)).child(
        row()
            .w_full()
            .equal_columns(2)
            .gap(8.0)
            .child(
                button("Preview")
                    .pressed(s.intelligence.preview)
                    .on_press(|s: &mut State| s.intelligence.preview = !s.intelligence.preview)
                    .build(k)
                    .key("soul-preview")
                    .h(44.0),
            )
            .child(
                button("Reset draft")
                    .on_press(State::reset_soul_draft)
                    .build(k)
                    .key("soul-reset")
                    .h(44.0),
            )
            .child(
                button("Cancel")
                    .on_press(State::close_dialog)
                    .build(k)
                    .key("soul-cancel")
                    .h(44.0),
            )
            .child(
                Button::new("Save Soul")
                    .variant(ButtonVariant::Submit)
                    .on_press(State::save_soul_draft)
                    .build(k)
                    .key("soul-save")
                    .h(44.0),
            ),
    );
    if s.intelligence.preview
        && let Some(d) = s.draft_soul()
    {
        let title = if d.name.trim().is_empty() {
            "Soul"
        } else {
            d.name.trim()
        };
        let mut document = col()
            .w_full()
            .gap(8.0)
            .padding(16.0)
            .radius(12.0)
            .fill(k.c.layer_01)
            .child(
                text(title)
                    .font(k.ty.body_medium)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap_anywhere()
                    .key("soul-preview-title"),
            );
        for (index, (label, value)) in [
            ("Role", &d.role),
            ("Purpose", &d.purpose),
            ("Personality", &d.personality),
            ("Communication style", &d.style),
            ("Values", &d.values),
            ("Behavioral instructions", &d.instructions),
        ]
        .into_iter()
        .enumerate()
        {
            let empty = value.trim().is_empty();
            document = document
                .child(
                    text(label)
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .w_full()
                        .key(format!("soul-preview-heading-{index}")),
                )
                .child(
                    text(if empty { "Not set." } else { value.trim() })
                        .font(k.ty.ui)
                        .color(if empty { k.c.text_muted } else { k.c.text_base })
                        .w_full()
                        .wrap_anywhere()
                        .key(format!("soul-preview-body-{index}")),
                );
        }
        let snapshot = d.clone();
        document = document.child(
            button("Export Markdown")
                .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                    let snapshot = snapshot.clone();
                    tx.save_file(
                        rune::file_dialog::FileDialogOptions {
                            title: "Export Soul Markdown".into(),
                            file_name: Some(format!(
                                "tara-soul-{}-r{}.md",
                                snapshot.bot, snapshot.revision
                            )),
                            ..Default::default()
                        },
                        move |s: &mut State, result, _| {
                            if let Ok(Some(path)) = result {
                                s.export_soul_markdown(&snapshot, &path);
                            }
                        },
                    );
                })
                .build(k)
                .key("soul-export")
                .h(44.0),
        );
        body = body.child(document.key("soul-preview-text"));
    }
    frame("Soul", body, k)
}
pub fn memories(s: &State, k: &Kit) -> El {
    let mut body=col().w_full().gap(12.0).child(text("User management. Personal records are private until explicitly shared with the selected agent. AI suggestions are excluded until accepted and remain inferences.").font(k.ty.ui).color(k.c.text_muted).w_full().wrap())
        .child(row().gap(8.0).child(button("Agent private").pressed(!s.intelligence.personal).on_press(|s:&mut State|{s.intelligence.personal=false;s.clear_memory_draft();s.refresh_memories();}).build(k).key("memory-scope-agent").h(44.0))
            .child(button("Personal private").pressed(s.intelligence.personal).on_press(|s:&mut State|{s.intelligence.personal=true;s.clear_memory_draft();s.refresh_memories();}).build(k).key("memory-scope-user").h(44.0)))
        .child(TextInput::new(&s.intelligence.query).label("Search memories").placeholder("Search memories").width(None).height(44.0).on_edit(|s:&mut State|&mut s.intelligence.query).on_change(|s:&mut State,_|s.refresh_memories()).build(k).key("memory-search").h(44.0))
        .child(TextInput::new(&s.intelligence.topic).label("Memory topic").placeholder("Topic, e.g. garden").width(None).height(44.0).on_edit(|s:&mut State|&mut s.intelligence.topic).build(k).key("memory-topic").h(44.0))
        .child(TextInput::new(&s.intelligence.body).label("Memory content").placeholder("Remember a fact — never a secret").width(None).height(60.0).on_edit(|s:&mut State|&mut s.intelligence.body).build(k).key("memory-body"))
        .child(row().gap(8.0).child(button(if s.intelligence.learning_source.is_some(){"Save pending learning suggestion"}else if s.intelligence.selected.is_some(){"Save correction"}else{"Remember"}).on_press(State::save_memory).build(k).key("memory-save").h(44.0))
            .child(button("Cancel edit").on_press(State::clear_memory_draft).build(k).key("memory-cancel").h(44.0)))
        .child(row().gap(8.0).child(button("Suggest from this chat").on_press(State::extract_memory_suggestions).build(k).key("memory-extract").h(44.0))
            .child(button("Stop extraction").on_press(State::stop_extraction).build(k).key("memory-extract-stop").h(44.0)))
        .child(error(s,k));
    body = body.child(
        button("Inspect explicit context-grant inventory")
            .on_press(State::inspect_context_grants)
            .build(k)
            .key("context-grant-inventory")
            .h(44.0),
    );
    if s.intelligence.grant_inventory_scope
        == Some((s.active_bot_id(), s.current().id, s.memory_owner()))
    {
        use crate::context_access::{self, GrantState, Owner};
        body=body.child(text(if s.memory_owner()==Owner::User{"Personal outgoing grants: memories, goals and preferences."}else{"Selected agent: outgoing memory grants and incoming explicit context grants."}).font(k.ty.small).wrap_anywhere())
            .child(text("Metadata only. Active means eligible for future exact-revision retrieval, not included in a model request. Implicit owner access, removed grant rows and historical context copies are not shown.").font(k.ty.small).wrap_anywhere());
        match s.store.as_ref().map(|store| {
            context_access::inventory(
                store.connection(),
                s.active_bot_id(),
                s.current().id,
                s.memory_owner(),
                crate::runs::unix_now(),
            )
        }) {
            Some(Ok(rows)) => {
                let active = rows
                    .iter()
                    .filter(|r| r.state == GrantState::Active)
                    .count();
                let expired = rows
                    .iter()
                    .filter(|r| r.state == GrantState::Expired)
                    .count();
                body = body.child(
                    text(format!(
                        "{} explicit grant records · {} active · {} expired · {} unavailable",
                        rows.len(),
                        active,
                        expired,
                        rows.len() - active - expired
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
                for r in rows.iter().take(50) {
                    let owner = match r.owner {
                        Some(Owner::User) => "Personal".into(),
                        Some(Owner::Agent(id)) => format!("Agent #{id}"),
                        None => "Owner unavailable".into(),
                    };
                    body=body.child(text(format!("Grant #{} · {} #{} r{} · current r{:?} · {} → agent #{} · {} · expiry {}",r.id,r.kind.key(),r.resource,r.revision,r.current_revision,owner,r.recipient,r.state.label(),r.expires.map(|v|format!("UTC epoch {v}")).unwrap_or_else(||"none recorded".into()))).font(k.ty.small).wrap_anywhere());
                }
                if rows.len() > 50 {
                    body = body.child(
                        text(format!(
                            "{} further grant records not displayed.",
                            rows.len() - 50
                        ))
                        .font(k.ty.small),
                    );
                }
            }
            _ => {
                body = body.child(
                    text("Grant inventory unavailable or invalid; no access inferred.")
                        .font(k.ty.small)
                        .wrap_anywhere(),
                )
            }
        }
        body = body.child(
            button("Close grant inventory")
                .on_press(|s: &mut State| s.intelligence.grant_inventory_scope = None)
                .build(k)
                .key("context-grant-close")
                .h(44.0),
        );
    }
    if let Some(run) = s
        .intelligence
        .learning_source
        .as_ref()
        .filter(|r| r.bot == s.active_bot_id())
    {
        body = body.child(
            text(format!(
                "Learning source: approved run #{} · untrusted output, select exact excerpt:",
                run.id
            ))
            .font(k.ty.small)
            .wrap_anywhere(),
        );
        if let Some(source) = run.result.as_ref().filter(|v| v.len() <= 8192) {
            body = body.child(text(source).font(k.ty.small).wrap_anywhere());
        } else {
            body = body.child(text("Source is too large for bounded learning.").font(k.ty.small));
        }
    }
    if s.intelligence.memories.is_empty() {
        body = body.child(
            col()
                .w_full()
                .padding(16.0)
                .radius(12.0)
                .fill(k.c.layer_01)
                .gap(6.0)
                .child(
                    text(if s.intelligence.query.text.trim().is_empty() {
                        "No memories yet in this scope."
                    } else {
                        "No memories match this search."
                    })
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .key("memory-empty"),
                )
                .child(
                    text("Remember a fact above, or suggest one from this chat for review.")
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .wrap(),
                ),
        );
    }
    for m in &s.intelligence.memories {
        let (id, rev) = (m.id, m.revision);
        let mut actions = col()
            .gap(6.0)
            .child(
                button("Edit")
                    .on_press(move |s: &mut State| s.edit_memory(id))
                    .build(k)
                    .h(44.0)
                    .key(format!("memory-{id}-edit")),
            )
            .child(
                button("Review withdrawal")
                    .on_press(move |s: &mut State| s.review_memory_withdrawal(id, rev))
                    .build(k)
                    .h(44.0)
                    .key(format!("memory-{id}-forget")),
            );
        {
            let snap = m.clone();
            let previewing = s.intelligence.memory_preview.as_ref() == Some(m);
            actions = actions.child(
                button("Preview Markdown")
                    .pressed(previewing)
                    .on_press(move |s: &mut State| s.toggle_memory_preview(&snap))
                    .build(k)
                    .key(format!("memory-{id}-preview"))
                    .h(44.0),
            );
            if previewing {
                let owner = match m.owner {
                    crate::context_access::Owner::User => "Personal".to_string(),
                    crate::context_access::Owner::Agent(agent) => format!("Agent #{agent}"),
                };
                let topic = m.topic.split_whitespace().collect::<Vec<_>>().join(" ");
                let title = if topic.is_empty() {
                    format!("Memory #{id}")
                } else {
                    topic
                };
                let snapshot = m.clone();
                let document = col()
                    .w_full()
                    .gap(8.0)
                    .padding(16.0)
                    .radius(12.0)
                    .fill(k.c.layer_01)
                    .child(
                        text(title)
                            .font(k.ty.body_medium)
                            .color(k.c.text_base)
                            .w_full()
                            .wrap_anywhere()
                            .key(format!("memory-{id}-preview-title")),
                    )
                    .child(
                        text(format!(
                            "Memory #{id} · revision {rev} · {owner} · {} · {} · confidence {} · updated {}",
                            m.status, m.origin, m.confidence, m.updated
                        ))
                        .font(k.ty.small)
                        .color(k.c.text_muted)
                        .w_full()
                        .wrap_anywhere()
                        .key(format!("memory-{id}-preview-meta")),
                    )
                    .child(
                        text("Memory")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .w_full()
                            .key(format!("memory-{id}-preview-heading")),
                    )
                    .child(
                        text(if m.body.trim().is_empty() {
                            "Not set."
                        } else {
                            m.body.trim()
                        })
                        .font(k.ty.ui)
                        .color(k.c.text_base)
                        .w_full()
                        .wrap_anywhere()
                        .key(format!("memory-{id}-preview-body")),
                    )
                    .child(
                        button("Export Markdown")
                            .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                                let snapshot = snapshot.clone();
                                tx.save_file(
                                    rune::file_dialog::FileDialogOptions {
                                        title: "Export memory Markdown".into(),
                                        file_name: Some(format!(
                                            "tara-memory-{}-r{}.md",
                                            snapshot.id, snapshot.revision
                                        )),
                                        ..Default::default()
                                    },
                                    move |s: &mut State, result, _| {
                                        if let Ok(Some(path)) = result {
                                            s.export_memory_markdown(&snapshot, &path);
                                        }
                                    },
                                );
                            })
                            .build(k)
                            .key(format!("memory-{id}-export"))
                            .h(44.0),
                    )
                    .child(
                        text("Document menu")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .w_full()
                            .key(format!("memory-{id}-menu")),
                    )
                    .child(
                        button(if s.intelligence.memory_source { "Hide source" } else { "View source" })
                            .pressed(s.intelligence.memory_source)
                            .on_press(|s: &mut State| s.intelligence.memory_source = !s.intelligence.memory_source)
                            .build(k)
                            .key(format!("memory-{id}-source"))
                            .h(44.0),
                    );
                let document = if s.intelligence.memory_source {
                    document.child(
                        text(m.markdown())
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .w_full()
                            .wrap_anywhere()
                            .key(format!("memory-{id}-source-text")),
                    )
                } else {
                    document
                };
                let copy_text = m.markdown();
                let document = document
                    .child(
                        button("Copy Markdown")
                            .on_press(move |_: &mut State, tx: &mut rune::Tx| tx.copy(&copy_text))
                            .build(k)
                            .key(format!("memory-{id}-copy"))
                            .h(44.0),
                    )
                    .child(
                        button("Download PDF")
                            .on_press(|s: &mut State| s.memory_export_unavailable("pdf"))
                            .build(k)
                            .key(format!("memory-{id}-pdf"))
                            .h(44.0),
                    )
                    .child(
                        button("Print")
                            .on_press(|s: &mut State| s.memory_export_unavailable("print"))
                            .build(k)
                            .key(format!("memory-{id}-print"))
                            .h(44.0),
                    )
                    .child(
                        text("Delete uses Review withdrawal below; it clears stored bodies and revokes grants.")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    );
                actions = actions.child(document.key(format!("memory-{id}-preview-text")));
            }
        }
        if m.status == "accepted" {
            actions = actions.child(
                button("Inspect version history")
                    .on_press(move |s: &mut State| s.inspect_memory_history(id, rev))
                    .build(k)
                    .h(44.0)
                    .key(format!("memory-{id}-history")),
            );
        }
        if let Some(ui) = s
            .visible_memory_history()
            .filter(|ui| ui.snapshot.as_ref().is_some_and(|h| h.current == *m))
        {
            let h = ui.snapshot.as_ref().unwrap();
            actions = actions.child(text("Selected owned memory history · local only · at most 100 validated revisions. Unknown legacy acceptance cannot be restored. Withdrawal removes history. Restoration creates a new revision and revokes grants; no sharing or review bypass.").font(k.ty.small).wrap_anywhere());
            for v in &h.versions {
                actions = actions.child(
                    text(format!(
                        "Revision {} · {} · {} · {}\nProvenance {}\n{}\n{}\nSHA-256 {}",
                        v.revision,
                        v.status,
                        v.event,
                        v.created,
                        v.provenance,
                        v.topic,
                        v.body,
                        v.digest
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
                if let Some(source) = v.restored_from {
                    actions=actions.child(text(format!("Reviewed restoration from accepted revision {source}; grants were not restored.")).font(k.ty.small).wrap_anywhere());
                }
                if v.status == "accepted"
                    && v.revision < m.revision
                    && (v.topic != m.topic || v.body != m.body)
                {
                    let revision = v.revision;
                    actions = actions.child(
                        button("Review restoration of this revision")
                            .on_press(move |s: &mut State| s.review_memory_restore(revision))
                            .build(k)
                            .h(44.0)
                            .key(format!("memory-{id}-restore-{revision}")),
                    );
                }
            }
            if let Some(r) = &ui.review {
                let token = r.token().to_owned();
                actions=actions.child(text(format!("Review exact before → after for memory #{}\nCurrent r{}: {}\n{}\nHistorical accepted r{}: {}\n{}\nCurrent source {}\nHistorical source {}\nCreates r{}. Five-minute one-use review; previous grants remain revoked.",id,m.revision,m.topic,m.body,r.source.revision,r.source.topic,r.source.body,h.versions.last().map(|v|v.digest.as_str()).unwrap_or("Unavailable"),r.source.digest,m.revision+1)).font(k.ty.small).wrap_anywhere())
                    .child(button("Confirm reviewed restoration").on_press(move|s:&mut State|s.confirm_memory_restore(&token)).build(k).key("memory-restore-confirm").h(44.0));
            }
            actions = actions.child(
                button("Close history")
                    .on_press(|s: &mut State| s.intelligence.memory_history = None)
                    .build(k)
                    .h(44.0)
                    .key("memory-history-close"),
            );
        }
        if let Some((bot, chat, r, _)) =
            s.intelligence
                .withdrawal_review
                .as_ref()
                .filter(|(b, c, r, _)| {
                    *b == s.active_bot_id() && *c == s.current().id && r.memory == *m
                })
        {
            let _ = (bot, chat);
            actions=actions.child(text(format!("Withdraw exact memory #{} r{}? {} version records, {} grants, {} derived skills, {} dependent runs ({} awaiting/approved). Clear stored memory bodies, revoke grants and cancel/revoke dependent queued runs. Historical run payloads, source chats, backups and already-dispatched effects remain. No physical erasure.",m.id,m.revision,r.revisions,r.grants.len(),r.skills.len(),r.runs.len(),r.runs.iter().filter(|(_,s)|matches!(s.as_str(),"awaiting"|"approved")).count())).font(k.ty.small).wrap_anywhere())
                .child(button("Confirm reviewed withdrawal").on_press(State::confirm_memory_withdrawal).build(k).key("memory-withdraw-confirm").h(44.0))
                .child(button("Keep memory").on_press(|s:&mut State|s.intelligence.withdrawal_review=None).build(k).key("memory-withdraw-keep").h(44.0));
        }
        if !s.intelligence.personal
            && m.owner == crate::context_access::Owner::Agent(s.active_bot_id())
            && m.status == "accepted"
        {
            let snap = m.clone();
            actions = actions.child(
                button("Prepare skill from this memory")
                    .on_press(move |s: &mut State| s.begin_memory_skill(&snap))
                    .build(k)
                    .h(44.0)
                    .key(format!("memory-{id}-skill")),
            );
        }
        if s.intelligence.skill_source.as_ref() == Some(m)
            && !s.intelligence.personal
            && m.owner == crate::context_access::Owner::Agent(s.active_bot_id())
        {
            actions=actions.child(text("Candidate only · author general reusable instructions (1–12 lines), no private facts. Source correction or forgetting blocks future use.").font(k.ty.small).wrap_anywhere())
            .child(TextInput::new(&s.intelligence.skill_name).label("Skill name").width(None).height(44.).on_edit(|s:&mut State|{s.intelligence.skill_review=None;&mut s.intelligence.skill_name}).build(k).key("memory-skill-name").h(44.0))
            .child(TextInput::new(&s.intelligence.skill_body).label("Reviewed instructions").height(90.).width(None).on_edit(|s:&mut State|{s.intelligence.skill_review=None;&mut s.intelligence.skill_body}).build(k).key("memory-skill-body"))
            .child(button("Preview exact skill candidate").on_press(State::preview_memory_skill).build(k).key("memory-skill-preview").h(44.0))
            .child(button("Discard candidate").on_press(State::clear_memory_skill).build(k).key("memory-skill-discard").h(44.0));
            if let Some(r) = s
                .intelligence
                .skill_review
                .as_ref()
                .filter(|r| r.memory == *m)
            {
                actions = actions
                    .child(
                        text(format!(
                            "Source memory #{} r{} · {}
{}
Five-minute review. Local save only; controlled live benchmark required before reuse.",
                            r.memory.id, r.memory.revision, r.name, r.body
                        ))
                        .font(k.ty.small)
                        .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Save exact skill candidate")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_memory_skill)
                            .build(k)
                            .h(44.0)
                            .key("memory-skill-save"),
                    );
            }
        }
        if m.status == "pending" {
            actions = actions
                .child(
                    button("Accept inference")
                        .on_press(move |s: &mut State| s.review_memory(id, rev, true))
                        .build(k)
                        .h(44.0)
                        .key(format!("memory-{id}-accept")),
                )
                .child(
                    button("Reject")
                        .on_press(move |s: &mut State| s.review_memory(id, rev, false))
                        .build(k)
                        .h(44.0)
                        .key(format!("memory-{id}-reject")),
                );
        }
        if m.status == "accepted" {
            let snap = m.clone();
            actions = actions.child(
                button("Select for reviewed memory sharing")
                    .on_press(move |s: &mut State| s.select_memory_share(&snap))
                    .build(k)
                    .h(44.0)
                    .key(format!("memory-{id}-share")),
            );
            if s.intelligence.memory_share_source.as_ref() == Some(m) {
                actions=actions.child(text("Choose an exact recipient agent. Read grant applies to that agent's eligible future context across its conversations; no transfer of ownership or tool permissions.").font(k.ty.small).wrap_anywhere());
                for b in s.bots.iter().filter(|b| {
                    !matches!(m.owner,crate::context_access::Owner::Agent(id) if id==b.id)
                        && !s
                            .intelligence
                            .memory_grants
                            .iter()
                            .any(|g| g.memory == m.id && g.recipient == b.id)
                }) {
                    let recipient = b.id;
                    actions = actions.child(
                        button(&format!(
                            "Review share to {} #{}",
                            b.profile.name, recipient
                        ))
                        .on_press(move |s: &mut State| s.review_memory_share(recipient))
                        .build(k)
                        .h(44.0)
                        .key(format!("memory-share-target-{recipient}")),
                    );
                }
                if let Some((r, _)) = s
                    .intelligence
                    .memory_share_review
                    .as_ref()
                    .filter(|(r, _)| r.memory == *m)
                {
                    let name = s
                        .bots
                        .iter()
                        .find(|b| b.id == r.recipient)
                        .map(|b| b.profile.name.as_str())
                        .unwrap_or("Unknown agent");
                    actions=actions.child(text(format!("Grant {name} #{} explicit read access to memory #{} r{} (no expiry until separately limited/revoked). Exact topic: {}\nExact content: {}\nSHA-256 {}",r.recipient,m.id,m.revision,m.topic,m.body,r.digest)).font(k.ty.small).wrap_anywhere())
                        .child(button("Confirm reviewed memory share").on_press(State::confirm_memory_share).build(k).key("memory-share-confirm").h(44.0));
                }
                actions = actions.child(
                    button("Discard share review")
                        .on_press(|s: &mut State| {
                            s.intelligence.memory_share_source = None;
                            s.intelligence.memory_share_review = None;
                        })
                        .build(k)
                        .key("memory-share-discard")
                        .h(44.0),
                );
            }
        }
        if m.status == "accepted" {
            let grants = s
                .intelligence
                .memory_grants
                .iter()
                .filter(|g| g.memory == id && g.revision == rev)
                .collect::<Vec<_>>();
            actions = actions.child(
                text(if grants.is_empty() {
                    "No explicit recipient grants"
                } else {
                    "Explicit recipient grants"
                })
                .font(k.ty.small),
            );
            for grant in grants {
                let snap = grant.clone();
                let limit = grant.clone();
                let name = s
                    .bots
                    .iter()
                    .find(|b| b.id == grant.recipient)
                    .map(|b| b.profile.name.as_str())
                    .unwrap_or("Unknown agent");
                actions = actions.child(
                    text(format!(
                        "{name} · grant #{} · memory r{}",
                        grant.id, grant.revision
                    ))
                    .font(k.ty.small)
                    .wrap_anywhere(),
                );
                if let Some(deadline) = grant.expires_at {
                    actions = actions.child(
                        text(format!(
                            "{} · UTC expiry epoch {}",
                            if crate::runs::unix_now() >= deadline {
                                "Expired; no future retrieval"
                            } else {
                                "Time-limited"
                            },
                            deadline
                        ))
                        .font(k.ty.small),
                    );
                } else {
                    actions = actions.child(
                        button("Review 24-hour grant limit")
                            .on_press(move |s: &mut State| s.review_memory_grant_limit(&limit))
                            .build(k)
                            .h(44.0)
                            .key(format!("memory-grant-limit-{}", grant.id)),
                    );
                }
                if let Some((_, _, g, deadline, _)) = s
                    .intelligence
                    .memory_limit_review
                    .as_ref()
                    .filter(|(_, _, g, _, _)| g == grant)
                {
                    actions=actions.child(text(format!("Replace grant #{} with a new identity expiring at UTC epoch {}. No extension or automatic renewal. Earlier context approvals no longer match.",g.id,deadline)).font(k.ty.small).wrap_anywhere())
                        .child(button("Confirm time limit").on_press(State::confirm_memory_grant_limit).build(k).key("memory-grant-limit-confirm").h(44.0))
                        .child(button("Discard limit").on_press(|s:&mut State|s.intelligence.memory_limit_review=None).build(k).key("memory-grant-limit-discard").h(44.0));
                }
                if s.intelligence
                    .memory_grant_review
                    .as_ref()
                    .is_some_and(|(_, _, g, _)| g == grant)
                {
                    actions=actions.child(text("Revoke this exact recipient grant. Future retrieval and claims are fenced; already sent context cannot be recalled.").font(k.ty.small).wrap_anywhere())
                        .child(button("Confirm revocation").on_press(State::confirm_memory_grant_revoke).build(k).key("memory-grant-confirm").h(44.0))
                        .child(button("Keep grant").on_press(|s:&mut State|s.intelligence.memory_grant_review=None).build(k).key("memory-grant-keep").h(44.0));
                } else {
                    actions = actions.child(
                        button("Review revoke grant")
                            .on_press(move |s: &mut State| s.review_memory_grant_revoke(&snap))
                            .build(k)
                            .h(44.0)
                            .key(format!("memory-grant-revoke-{}", grant.id)),
                    );
                }
            }
        }
        body = body.child(
            col()
                .w_full()
                .padding(12.0)
                .radius(12.0)
                .fill(k.c.layer_01)
                .gap(8.0)
                .child(
                    text(format!(
                        "{} · #{} r{} · {} · {} ({}%)",
                        m.topic, id, rev, m.status, m.origin, m.confidence
                    ))
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .w_full()
                    .wrap(),
                )
                .child(
                    text(&m.body)
                        .font(k.ty.body)
                        .color(k.c.text_base)
                        .w_full()
                        .wrap(),
                )
                .child(
                    text(format!(
                        "Source chat {:?} · created {} · updated {}",
                        m.source_chat, m.created, m.updated
                    ))
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .w_full()
                    .wrap(),
                )
                .child(actions),
        );
    }
    frame("Memory", body, k)
}
pub fn trace(s: &State, k: &Kit) -> El {
    let mut body=col().w_full().gap(12.).child(text("Current request context and exact revision/provenance. Previously sent data cannot be recalled.").font(k.ty.ui).wrap()).child(text(&s.intelligence.trace).key("context-trace-text").font(k.ty.ui).w_full().wrap()).child(error(s,k));
    for r in s
        .intelligence
        .preparations
        .iter()
        .filter(|r| r.bot == s.active_bot_id() && r.chat == s.current().id)
    {
        let snap = r.clone();
        body = body
            .child(
                text(format!(
                    "Preparation #{} · {} UTC\n{}",
                    r.id, r.created, r.trace
                ))
                .font(k.ty.small)
                .wrap_anywhere(),
            )
            .child(
                button("Review removal of metadata")
                    .on_press(move |s: &mut State| s.review_preparation_removal(&snap))
                    .build(k)
                    .h(44.0)
                    .key(format!("preparation-remove-{}", r.id)),
            );
        if s.intelligence
            .preparation_review
            .as_ref()
            .is_some_and(|(v, _)| v == r)
        {
            body=body.child(text("Remove this exact local preparation metadata only. Source memories, messages, actual run and approval history remain.").font(k.ty.small).wrap()).child(button("Confirm metadata removal").on_press(State::confirm_preparation_removal).build(k).key("preparation-remove-confirm").h(44.0)).child(button("Keep metadata").on_press(|s:&mut State|s.intelligence.preparation_review=None).build(k).key("preparation-keep").h(44.0));
        }
    }
    frame(
        "Context trace",
        body.child(
            button("Back to identity")
                .on_press(State::close_dialog)
                .build(k)
                .h(44.0),
        ),
        k,
    )
}
