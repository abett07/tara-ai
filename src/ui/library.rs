use crate::{app::State, workspace::Section};
use rune::{El, ScrollSpec, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

fn heading(title: &str, k: &Kit) -> El {
    text(title)
        .font(rune::TextStyle::new(26., 600.))
        .color(k.c.text_base)
        .wrap()
}
fn detail(value: &str, k: &Kit) -> El {
    text(value)
        .font(k.ty.small)
        .color(if k.dark {
            k.c.text_muted
        } else {
            rune::color::hex("#454545").unwrap()
        })
        .wrap()
}
fn frame(key: &str, body: El, k: &Kit) -> El {
    col()
        .key(key)
        .w_full()
        .grow(1.)
        .min_h(0.)
        .min_w(0.)
        .fill(k.c.page)
        .scroll(ScrollSpec::default())
        .child(
            col()
                .w_full()
                .items_center()
                .padding(18.)
                .child(body.w_full().max_w(700.)),
        )
}
pub fn file_options(media: bool) -> rune::file_dialog::FileDialogOptions {
    rune::file_dialog::FileDialogOptions {
        title: if media {
            "Import a local image"
        } else {
            "Import text or extract PDF/DOCX"
        }
        .into(),
        filters: if media {
            vec![(
                "Images".into(),
                vec!["png".into(), "jpeg".into(), "jpg".into(), "webp".into()],
            )]
        } else {
            vec![(
                "Text or document".into(),
                vec![
                    "txt".into(),
                    "md".into(),
                    "csv".into(),
                    "json".into(),
                    "log".into(),
                    "pdf".into(),
                    "docx".into(),
                ],
            )]
        },
        ..Default::default()
    }
}
/// Library empty-state copy: workspace gate first, then search, then media.
pub(crate) fn library_empty_copy(live: bool, query: &str, media: bool) -> &'static str {
    if !live {
        "Open a saved workspace to import files."
    } else if !query.is_empty() {
        "No matching files."
    } else if media {
        "No images yet. Import a PNG, JPEG or WebP preview."
    } else {
        "No files yet. Import a text document."
    }
}

/// Featured connectors shown first on the Available tab (gap: no Featured).
pub(crate) const FEATURED_CONNECTORS: [(&str, &str); 4] = [
    ("Gmail", "gmail"),
    ("Google Calendar", "google calendar"),
    ("GitHub", "github"),
    ("Local MCP", "mcp"),
];
/// Connector category chips; pressing one filters via the search query.
pub(crate) const CONNECTOR_CATEGORIES: [&str; 3] =
    ["Productivity", "Computer and web", "Communication"];
/// Library media kinds with honest empty states (gap: podcasts/videos absent).
pub(crate) fn library_media_empty_copy(kind: &str) -> &'static str {
    match kind {
        "podcasts" => "No podcasts yet. Audio import and playback are not available yet; Media import currently accepts images only.",
        "videos" => "No videos yet. Video import and playback are not available yet; Media import currently accepts images only.",
        _ => "Nothing here yet.",
    }
}

pub fn clamp_split_width(w: f32) -> f32 { w.clamp(380., 760.) }
pub fn page(s: &State, k: &Kit, wide: bool) -> El {
    let bot = s.active_bot_id();
    let media = s.library_media;
    let query = s.library_query.text.to_lowercase();
    let mut body = col()
        .gap(14.)
        .child(
            row()
                .w_full()
                .center_y()
                .gap(10.)
                .child(heading("Library", k).grow(1.))
                .child(
                    Button::new("Import")
                        .disabled(!s.live_allowed())
                        .on_press(move |_: &mut State, tx: &mut rune::Tx| {
                            tx.open_file(file_options(media), move |s: &mut State, result, _| {
                                match result {
                                    Ok(Some(path)) => s.import_library(bot, &path, media),
                                    Ok(None) => {}
                                    Err(_) => {
                                        if s.active_bot_id() == bot
                                            && s.section == Some(Section::Library)
                                        {
                                            s.library_error = Some(
                                                "The file chooser could not open. Try again."
                                                    .into(),
                                            );
                                        }
                                    }
                                }
                            });
                        })
                        .build(k)
                        .key("library-import")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        )
        .child(detail(&format!("{} · Local files only", s.profile.name), k))
        .child(if wide {
            Button::new(if s.library_split {
                "Return to Library only"
            } else {
                "Show chat beside Library on wide screens"
            })
            .variant(ButtonVariant::Outline)
            .press_on_return(true)
            .on_press(|s: &mut State| {
                if s.section == Some(Section::Library) {
                    s.library_split = !s.library_split;
                }
            })
            .build(k)
            .key("library-split-toggle")
            .h(crate::theme::TOUCH_TARGET)
        } else {
            col()
        })
        .child(if wide && s.library_split {
            row()
                .w_full()
                .center_y()
                .gap(8.)
                .key("library-split-resize")
                .child(detail(&format!("Split width {}px", clamp_split_width(s.library_split_width) as i32), k).grow(1.))
                .child(Button::new("Narrower").variant(ButtonVariant::Outline).press_on_return(true).disabled(s.library_split_width <= 380.).on_press(|s: &mut State| s.library_split_width = clamp_split_width(s.library_split_width - 40.)).build(k).key("library-split-narrower").h(crate::theme::TOUCH_TARGET))
                .child(Button::new("Wider").variant(ButtonVariant::Outline).press_on_return(true).disabled(s.library_split_width >= 760.).on_press(|s: &mut State| s.library_split_width = clamp_split_width(s.library_split_width + 40.)).build(k).key("library-split-wider").h(crate::theme::TOUCH_TARGET))
                .child(Button::new("Reset").variant(ButtonVariant::Ghost).press_on_return(true).on_press(|s: &mut State| s.library_split_width = 540.).build(k).key("library-split-reset").h(crate::theme::TOUCH_TARGET))
                .child(Button::new("Swap sides").variant(ButtonVariant::Ghost).press_on_return(true).pressed(s.library_split_swapped).on_press(|s: &mut State| s.library_split_swapped = !s.library_split_swapped).build(k).key("library-split-swap").h(crate::theme::TOUCH_TARGET))
        } else {
            col()
        })
        .child(
            row()
                .w_full()
                .gap(5.)
                .padding(5.)
                .radius(22.)
                .fill(k.c.layer_01)
                .children([false, true].into_iter().map(|media| {
                    Button::new(if media { "Media" } else { "Files" })
                        .pressed(s.library_media == media)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut State| {
                            s.library_media = media;
                            s.job_cancel_confirm = None;
                            s.job_cancel_history = None;
                            s.job_shortlist.tracker_review = None;
                            s.job_shortlist.tracker_inventory.clear();
                            s.job_visibility_review = None;
                            s.job_visibility_history = None;
                            s.file_export = Default::default();
                            s.library_selected = None;
                            s.library_remove_confirm = None;
                            s.library_removal_history = None;
                            s.library_read_policy_review = None;
                            s.file_export = Default::default();
                        })
                        .build(k)
                        .key(if media {
                            "library-media"
                        } else {
                            "library-files"
                        })
                        .h(crate::theme::TOUCH_TARGET)
                        .grow(1.)
                        .radius(18.)
                })),
        )
        .child(
            TextInput::new(&s.library_query)
                .label("Search library")
                .placeholder("Search files")
                .leading_icon(k.glyph.search)
                .width(None)
                .on_edit(|s: &mut State| &mut s.library_query)
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key("library-search")
                .h(crate::theme::TOUCH_TARGET),
        );
    if media {
        for (kind, title) in [("podcasts", "Podcasts"), ("videos", "Videos")] {
            body = body.child(
                col()
                    .key(format!("library-{kind}-empty"))
                    .w_full()
                    .gap(4.)
                    .padding(14.)
                    .radius(14.)
                    .fill(k.c.layer_01)
                    .child(text(title).font(k.ty.ui_medium).color(k.c.text_base))
                    .child(
                        text(library_media_empty_copy(kind))
                            .role("status")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(
                        Button::new(if kind == "podcasts" { "Create a podcast" } else { "Add a video" })
                            .variant(ButtonVariant::Outline)
                            .press_on_return(true)
                            .on_press(move |s: &mut State| {
                                s.library_error = Some(if kind == "podcasts" {
                                    "Podcast creation is not available yet. No audio is recorded, generated or stored.".into()
                                } else {
                                    "Video import is not available yet. Media import currently accepts images only.".into()
                                });
                            })
                            .build(k)
                            .key(format!("library-{kind}-create"))
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            );
        }
    }
    if let Some(error) = &s.library_error {
        body = body.child(
            col()
                .key("library-error")
                .w_full()
                .gap(8.)
                .padding(12.)
                .radius(14.)
                .fill(k.c.layer_01)
                .child(text(error).role("alert").color(k.c.danger.fg).wrap())
                .child(
                    Button::new("Dismiss")
                        .variant(ButtonVariant::Outline)
                        .press_on_return(true)
                        .on_press(|s: &mut State| s.library_error = None)
                        .build(k)
                        .key("library-error-dismiss")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        );
    }
    if media {
        let image_count = s
            .library_entries
            .iter()
            .filter(|e| e.bot == bot && e.pixels.is_some())
            .count();
        body = body
            .child(heading("Images", k))
            .child(
                detail(
                    &format!("{image_count} local image previews \u{b7} PNG, JPEG or WebP, resized to 384 pixels maximum"),
                    k,
                )
                .key("library-images-count"),
            );
    }
    let mut count = 0;
    for entry in s.library_entries.iter().filter(|e| {
        e.bot == bot && e.pixels.is_some() == media && e.name.to_lowercase().contains(&query)
    }) {
        count += 1;
        let id = entry.id;
        let open = s.library_selected == Some(id);
        let mut card = col()
            .w_full()
            .gap(8.)
            .padding(12.)
            .radius(14.)
            .fill(k.c.layer_01);
        if let Some(pixels) = &entry.pixels {
            card = card.child(
                el().w_full()
                    .h(if open { 250. } else { 140. })
                    .radius(10.)
                    .pixels_fit(pixels, rune::SurfaceFit::Fit)
                    .a11y_hidden(),
            );
        }
        card = card.child(
            Button::new(&entry.name)
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    s.library_selected = if s.library_selected == Some(id) {
                        None
                    } else {
                        Some(id)
                    };
                    s.library_remove_confirm = None;
                    s.library_removal_history = None;
                })
                .build(k)
                .key(format!("library-item-{id}"))
                .justify_start()
                .h(crate::theme::TOUCH_TARGET),
        );
        if open {
            let old = entry.name.clone();
            card = card.child(
                Button::new("Rename local copy")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.begin_library_rename(bot, id, &old))
                    .build(k)
                    .key(format!("library-rename-{id}"))
                    .h(crate::theme::TOUCH_TARGET),
            );
            if s.library_rename
                .as_ref()
                .is_some_and(|(owner, item, _)| *owner == bot && *item == id)
            {
                card = card
                    .child(
                        TextInput::new(&s.library_rename_text)
                            .label("Local display name")
                            .width(None)
                            .on_edit(|s: &mut State| &mut s.library_rename_text)
                            .height(crate::theme::TOUCH_TARGET)
                            .build(k)
                            .key("library-rename-text")
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Save name")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_library_rename)
                            .build(k)
                            .key("library-rename-save")
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Discard rename")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.library_rename = None)
                            .build(k)
                            .h(crate::theme::TOUCH_TARGET),
                    );
            }

            use crate::reviewed_file_export::{self, Format};
            if let Some(original) = &entry.original {
                card = card.child(detail(
                    &format!(
                        "Original retained locally: {} · {} bytes · SHA-256 {}",
                        original.name, original.size, original.sha256
                    ),
                    k,
                ));
                if let Some(source) =
                    reviewed_file_export::source_for_entry(entry, Format::Original)
                {
                    card = card.child(reviewed_file_export::button(source, k));
                }
            }
            if let Some(source) = reviewed_file_export::source_for_entry(entry, Format::Text) {
                card = card
                    .child(detail(
                        &format!(
                            "Text snapshot: {} bytes · SHA-256 {}",
                            source.size, source.sha256
                        ),
                        k,
                    ))
                    .child(reviewed_file_export::button(source, k));
            }
            if let Some(r) =
                s.file_export.review.as_ref().filter(|r| {
                    r.source.bot == bot && r.source.id == id && r.chat == s.current().id
                })
            {
                card=card.child(detail(&format!("Review exact local export: {} · {} bytes · SHA-256 {} → {}. New private file only; no overwrite, no upload, no source modification.",r.source.name,r.source.size,r.source.sha256,r.destination.path.display()),k))
                    .child(Button::new("Confirm exact export").variant(ButtonVariant::Submit).on_press(State::confirm_reviewed_file_export).build(k).key("library-export-confirm").h(crate::theme::TOUCH_TARGET))
                    .child(Button::new("Discard export review").on_press(|s:&mut State|s.file_export=Default::default()).build(k).h(crate::theme::TOUCH_TARGET));
            }
            if let Some(value) = &entry.text {
                let policy = s.store.as_ref().and_then(|store| {
                    crate::connector_policy::library_policy(store.connection(), bot, id).ok()
                });
                if let Some(p) = policy {
                    card = card
                        .child(detail(
                            if p.blocked {
                                "Registered text-read proposals restricted for this file."
                            } else {
                                "No extra registered text-read restriction for this file."
                            },
                            k,
                        ))
                        .child(
                            Button::new(if p.blocked {
                                "Review restoring text-read eligibility"
                            } else {
                                "Review restricting text-read proposals"
                            })
                            .on_press(move |s: &mut State| s.review_library_read_policy(id))
                            .build(k)
                            .key(format!("library-policy-{id}"))
                            .h(crate::theme::TOUCH_TARGET),
                        );
                    if let Some((chat, r, until)) = &s.library_read_policy_review {
                        if *chat == s.current().id && *r == p {
                            let token = *until;
                            card=card.child(detail(&format!("Exact file #{} · {} · SHA-256 {} · policy r{}. Both changes invalidate queued registered reads; manual attachment, export, and already completed results are unaffected.",p.id,p.name,p.sha256,p.revision),k))
                                .child(Button::new("Confirm reviewed text-read restriction change").on_press(move|s:&mut State|s.confirm_library_read_policy(token)).build(k).key("library-policy-confirm").h(crate::theme::TOUCH_TARGET))
                                .child(Button::new("Discard restriction review").on_press(|s:&mut State|s.library_read_policy_review=None).build(k).h(crate::theme::TOUCH_TARGET));
                        }
                    }
                }
                let preview = value.chars().take(1800).collect::<String>();
                card = card
                    .child(detail(&preview, k))
                    .child(
                        Button::new("Add text to draft")
                            .on_press(move |s: &mut State| s.attach_library(id))
                            .build(k)
                            .key(format!("library-attach-{id}"))
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Prepare approved read")
                            .disabled(s.store.as_ref().is_none_or(|store| {
                                crate::connector_policy::library_policy(store.connection(), bot, id)
                                    .map_or(true, |p| p.blocked)
                            }))
                            .variant(ButtonVariant::Outline)
                            .on_press(move |s: &mut State| s.prepare_library_read(id))
                            .build(k)
                            .key(format!("library-read-{id}"))
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new(if entry.original.is_some() {
                            "Use as resume"
                        } else {
                            "Use as text resume"
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.select_job_resume(bot, id))
                        .build(k)
                        .key(format!("job-resume-{id}"))
                        .h(crate::theme::TOUCH_TARGET),
                    );
            } else {
                card=card.child(detail("Local image preview (resized to 384 pixels maximum). Image sending is not implemented.",k));
            }
            if let Some(r) = s.library_remove_confirm.as_ref().filter(|r| {
                r.impact.id == id
                    && r.impact.bot == bot
                    && r.impact.chat == s.current().id
                    && !s.current().archived
            }) {
                let i = &r.impact;
                card=card.child(detail(&format!("Review exact local copy #{}: {} · {} · {} bytes · SHA-256 {}. Original: {:?} ({} bytes, SHA-256 {:?}). {} retained resume selections and {} directly pinned drafts; those records remain but bytes may become unavailable. {} queued Library reads cancelled/revoked. No recall of earlier messages, exports or provider data; not secure erasure. Review expires in five minutes.",id,r.name,i.kind,i.size,i.content_digest,r.original_name,i.original_size.unwrap_or(0),i.original_digest,i.resume_versions,i.pinned_drafts,i.queued.len()),k));
                for q in &i.queued {
                    card = card.child(detail(
                        &format!(
                            "Run #{} · chat #{} · {} · evidence SHA-256 {}",
                            q.id, q.chat, q.status, q.digest
                        ),
                        k,
                    ));
                }
                let nonce = r.nonce.clone();
                card = card
                    .child(
                        Button::new("Confirm reviewed removal")
                            .disabled(r.expired())
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_library_removal(id, &nonce))
                            .build(k)
                            .key(format!("library-confirm-{id}"))
                            .h(crate::theme::TOUCH_TARGET),
                    )
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.library_remove_confirm = None)
                            .build(k)
                            .key("library-cancel-remove")
                            .h(crate::theme::TOUCH_TARGET),
                    );
            } else {
                let chat = s.current().id;
                card = card.child(
                    Button::new("Remove copy")
                        .variant(ButtonVariant::Ghost)
                        .disabled(!s.live_allowed() || s.current().archived)
                        .on_press(move |s: &mut State| s.review_library_removal(bot, chat, id))
                        .build(k)
                        .key(format!("library-remove-{id}"))
                        .h(crate::theme::TOUCH_TARGET),
                );
            }
        }
        body = body.child(card);
    }
    body = body.child(
        Button::new("Inspect local copy removal receipts")
            .variant(ButtonVariant::Outline)
            .disabled(!s.live_allowed() || s.current().archived)
            .on_press(State::inspect_library_removal_history)
            .build(k)
            .key("library-removal-history")
            .h(crate::theme::TOUCH_TARGET),
    );
    if let Some((bot, chat, rows)) = &s.library_removal_history {
        if *bot == s.active_bot_id() && *chat == s.current().id && !s.current().archived {
            body = body.child(detail(
                "Newest 32 local removal receipts; no retained original names or file bytes.",
                k,
            ));
            for r in rows {
                let i = &r.impact;
                body=body.child(detail(&format!("Removed copy #{} · {} · {} bytes · {} resume references · {} pinned drafts · {} queued reads · UTC {} · receipt SHA-256 {}",i.id,i.kind,i.size,i.resume_versions,i.pinned_drafts,i.queued.len(),r.at,r.digest),k));
            }
            body = body.child(
                Button::new("Close removal history")
                    .on_press(|s: &mut State| s.library_removal_history = None)
                    .build(k)
                    .h(crate::theme::TOUCH_TARGET),
            );
        }
    }
    if count == 0 {
        let mut card = col()
            .key("library-empty")
            .w_full()
            .padding(22.)
            .gap(8.)
            .radius(16.)
            .fill(k.c.layer_01)
            .items_center()
            .child(rune::icon(&crate::widgets::FOLDER, 32.).color(k.c.icon_muted))
            .child(
                text(library_empty_copy(s.live_allowed(), &query, media))
                    .role("status")
                    .font(k.ty.small)
                    .color(k.c.text_muted)
                    .wrap(),
            );
        if s.live_allowed() && !query.is_empty() {
            card = card.child(
                Button::new("Clear search")
                    .variant(ButtonVariant::Outline)
                    .press_on_return(true)
                    .on_press(|s: &mut State| s.library_query = Default::default())
                    .build(k)
                    .key("library-clear-search")
                    .h(crate::theme::TOUCH_TARGET),
            );
        }
        body = body.child(card);
    }
    if !media && s.live_allowed() {
        body = body
            .child(job_panel(s, k))
            .child(crate::local_ats_native::card(s, k));
        for h in s.local_ats_history.iter().take(10) {
            let (id, status, name) = (&h.id, &h.status, &h.name);
            body = body.child(detail(
                &format!(
                    "Local ATS fixture transfer #{id} · {name} · {status}{}{}",
                    h.link
                        .as_ref()
                        .map(|l| format!(" · draft #{} fields r{}", l.draft, l.field_revision))
                        .unwrap_or(" · unlinked".into()),
                    if matches!(
                        status.as_str(),
                        "unknown" | "review_claimed" | "submit_claimed"
                    ) {
                        " · held; never automatically replay"
                    } else {
                        ""
                    }
                ),
                k,
            ));
        }

        let location = s.job_location_filter.text.trim().to_lowercase();
        body = body
            .child(
                TextInput::new(&s.job_location_filter)
                    .label("Job location filter")
                    .placeholder("City, region or Remote")
                    .width(None)
                    .on_edit(|s: &mut State| &mut s.job_location_filter)
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key("job-location-filter"),
            )
            .child(
                Button::new(if s.matching_jobs_only {
                    "Show all skill overlaps"
                } else {
                    "Only listings with matching listing skills"
                })
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    s.job_visibility_review = None;
                    s.job_visibility_history = None;
                    s.matching_jobs_only = !s.matching_jobs_only;
                    s.record_offset = 0;
                })
                .build(k)
                .key("job-skill-filter"),
            )
            .child(
                Button::new(if s.show_unsaved_jobs {
                    "Hide unsaved listings"
                } else {
                    "Include unsaved listings"
                })
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    s.job_visibility_review = None;
                    s.job_visibility_history = None;
                    s.show_unsaved_jobs = !s.show_unsaved_jobs;
                    s.record_offset = 0;
                })
                .build(k)
                .key("job-unsaved-filter"),
            );
        let records: Vec<_> = s
            .source_records
            .iter()
            .filter(|r| {
                r.bot == bot
                    && (s.show_unsaved_jobs
                        || !s.job_visibility.get(&r.id).is_some_and(|v| v.hidden))
                    && (location.is_empty() || r.location.to_lowercase().contains(&location))
                    && (!s.matching_jobs_only
                        || s.job_data
                            .candidate
                            .as_ref()
                            .and_then(|c| {
                                if let Some(d) = &r.description {
                                    crate::job_match::overlap(&r.title, Some(d), &c.facts[2])
                                } else {
                                    crate::job_match::title_overlap(&r.title, &c.facts[2])
                                }
                            })
                            .is_some_and(|m| !m.matched.is_empty()))
                    && (query.is_empty()
                        || format!("{} {} {} {}", r.title, r.location, r.adapter, r.board)
                            .to_lowercase()
                            .contains(&query))
            })
            .collect();
        let offset = s
            .record_offset
            .min(records.len().saturating_sub(1) / 20 * 20);
        body=body.child(heading("Saved source records",k)).child(detail(&format!("{} matching public job listings · source snapshots, not verified availability",records.len()),k))
            .child(detail("In chat use /jobs search QUERY to discover boards, or /jobs greenhouse BOARD, /jobs lever BOARD, /jobs lever-eu BOARD, /jobs workable BOARD or /jobs ashby BOARD. Approve the read, then save the returned listings in Activity.",k));
        body=body.child(detail(&format!("Reviewed shortlist: {} / 8 saved jobs selected. Exact current candidate skills used for lexical comparison only; matched terms copied into local report.",s.job_shortlist.selected.len()),k));
        for v in &s.job_shortlist.selected {
            body = body.child(detail(
                &format!(
                    "#{} · {} · source run #{}",
                    v.record.id, v.record.title, v.record.run
                ),
                k,
            ));
        }
        body = body
            .child(
                Button::new("Review shortlist comparison")
                    .disabled(s.job_shortlist.selected.len() < 2)
                    .on_press(State::review_shortlist)
                    .build(k)
                    .key("job-shortlist-review"),
            )
            .child(
                Button::new("Clear shortlist")
                    .on_press(|s: &mut State| s.job_shortlist = Default::default())
                    .build(k),
            );
        if let Some((r, _)) = &s.job_shortlist.review {
            body = body.child(detail(&r.content.encode(), k)).child(
                Button::new("Save reviewed shortlist in Spaces")
                    .variant(ButtonVariant::Submit)
                    .on_press(State::save_shortlist)
                    .build(k)
                    .key("job-shortlist-save"),
            );
        }
        for r in records.iter().skip(offset).take(20) {
            let record = (*r).clone();
            let visibility = s.job_visibility.get(&r.id).copied().unwrap_or_default();
            let visibility_record = record.clone();
            let shortlist_record = record.clone();
            let match_record = record.clone();
            let candidate_id = s.job_data.candidate.as_ref().map(|c| c.id);
            let overlap = s.job_data.candidate.as_ref().and_then(|c| {
                if let Some(d) = &r.description {
                    crate::job_match::overlap(&r.title, Some(d), &c.facts[2])
                } else {
                    crate::job_match::title_overlap(&r.title, &c.facts[2])
                }
            });
            let basis = match (&r.description, r.description_excerpt) {
                (Some(_), true) => "Title + stored description excerpt",
                (Some(_), false) => "Title + supplied plain-text description",
                _ => "Title only; description unavailable",
            };
            let match_text=overlap.map_or_else(||format!("{basis} · add comma-separated candidate skills."),|m|format!("{basis}: {}/{} listed skills{} · lexical overlap, not qualification, eligibility or hiring probability",m.matched.len(),m.total,if m.matched.is_empty(){String::new()}else{format!(" ({})",m.matched.join(", "))}));
            let versions = s.job_data.candidate.as_ref().map(|c| c.id).zip(
                s.job_data
                    .resume
                    .as_ref()
                    .filter(|r| r.available && r.bot == bot)
                    .map(|r| r.id),
            );
            let exists = s
                .job_data
                .drafts
                .iter()
                .any(|d| d.bot == bot && d.record_id == r.id);
            body = body.child(
                col()
                    .key(format!("source-record-{}", r.id))
                    .w_full()
                    .gap(6.)
                    .padding(12.)
                    .radius(12.)
                    .fill(k.c.layer_01)
                    .child(
                        text(&r.title)
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base)
                            .wrap(),
                    )
                    .child(detail(
                        &format!(
                            "{} · {} / {}",
                            if r.location.is_empty() {
                                "Location not supplied"
                            } else {
                                &r.location
                            },
                            r.adapter,
                            r.board
                        ),
                        k,
                    ))
                    .child(detail(
                        &format!(
                            "Listing: {}\nSource: {}\nSource run #{} · fetched {} UTC · saved {} UTC",
                            r.url, r.source, r.run, r.fetched_at, r.saved_at
                        ),
                        k,
                    ))
                    .child(detail(&match_text,k))
                    .child(Button::new("Inspect exact saved-job match evidence").disabled(visibility.hidden||candidate_id.is_none()||s.current().archived).on_press(move|s:&mut State|{if let Some(id)=candidate_id{s.inspect_job_match(&match_record,id)}}).build(k).key(format!("job-match-inspect-{}",r.id)))
                    .child(if let Some(e)=s.job_match_inspection.as_ref().filter(|e|e.record==r.id&&e.bot==bot&&e.chat==s.current().id){
                        let valid=s.store.as_ref().is_some_and(|store|crate::job_match::inspect(store.connection(),bot,e.chat,r,e.candidate).is_ok_and(|current|current==*e));
                        let mut panel=col().gap(4.);
                        if valid{
                            panel=panel.child(detail(&format!("Exact observation #{} · reviewed source run #{} · candidate revision #{} · visibility r{} · lexical evidence only, not qualifications or hiring probability. First 40 comma/semicolon-separated skills; duplicate normalized terms excluded.",e.observation,e.run,e.candidate,e.visibility_revision),k));
                            if e.rows.is_empty(){panel=panel.child(detail("No usable listed skills supplied.",k));}
                            for row in &e.rows{panel=panel.child(detail(&format!("{} · {}",row.skill,row.evidence.label()),k));}
                        }else{panel=panel.child(detail("Match evidence changed or unavailable; inspect again.",k));}
                        panel.child(Button::new("Close match evidence").on_press(|s:&mut State|s.job_match_inspection=None).build(k))
                    }else{col()})
                    .child(Button::new(if s.job_shortlist.selected.iter().any(|v|v.record.id==r.id){"Remove from shortlist"}else{"Select for shortlist"}).disabled(visibility.hidden).variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.toggle_shortlist(&shortlist_record,visibility)).build(k).key(format!("job-shortlist-{}",r.id)))
                    .child(if let Some(d)=&r.description{col().gap(4.).child(detail(if r.description_excerpt{"Source description excerpt"}else{"Source plain-text description"},k)).child(text(d).font(k.ty.small).color(k.c.text_base).wrap_anywhere())}else{col()})
                    .child(Button::new(if visibility.hidden{"Review restore saved job"}else{"Review unsave job"}).variant(ButtonVariant::Outline)
                        .on_press(move |s:&mut State|s.review_job_visibility(bot,&visibility_record,visibility,!visibility.hidden)).build(k).key(format!("job-visibility-{}",r.id)))
                    .child(if let Some((review,token,_))=s.job_visibility_review.as_ref().filter(|(v,_,_)|v.record==**r&&v.chat==s.current().id&&v.before==visibility){
                        let token=token.clone();
                        col().gap(4.).child(detail(&format!("{} exact saved listing #{} · source run #{} · visibility r{} · {}. Source observations and pinned drafts retained. No employer contact or source re-fetch.",if review.hidden{"Unsave"}else{"Restore"},r.id,r.run,review.before.revision,r.title),k))
                            .child(Button::new("Confirm reviewed visibility change").variant(ButtonVariant::Submit).on_press(move|s:&mut State|s.confirm_job_visibility(&token)).build(k).key(format!("job-visibility-confirm-{}",r.id)))
                            .child(Button::new("Discard visibility review").on_press(|s:&mut State|s.job_visibility_review=None).build(k))
                    }else{col()})
                    .child({
                        let id=r.id;let chat=s.current().id;
                        let mut card=col().gap(4.).child(Button::new("Inspect visibility history").variant(ButtonVariant::Outline).on_press(move|s:&mut State|s.inspect_job_visibility_history(bot,chat,id)).build(k).key(format!("job-visibility-history-{id}")));
                        if let Some((b,c,h))=&s.job_visibility_history{
                            if *b==bot && *c==chat && h.record==id && !s.current().archived {
                                card=card.child(detail(crate::job_saved::VISIBILITY_ONLY,k)).child(detail(&format!("{} Baseline revision {} hidden {} · current revision {} hidden {}",h.baseline_label,h.baseline.revision,h.baseline.hidden,h.current.revision,h.current.hidden),k));
                                for v in &h.receipts{card=card.child(detail(&format!("r{} · {} · chat #{} · observation #{} / run #{} · {} · SHA-256 {}",v.revision,v.label(),v.chat,v.observation,v.run,v.created_at,v.receipt_digest()),k));}
                                card=card.child(Button::new("Close visibility history").on_press(|s:&mut State|s.job_visibility_history=None).build(k));
                            }
                        }
                        card
                    })
                    .child(Button::new(if exists { "Draft already tracked" } else { "Prepare application draft" })
                        .disabled(visibility.hidden || exists || versions.is_none())
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            if let Some((candidate,resume)) = versions { s.prepare_job(bot,&record,candidate,resume); }
                        })
                        .build(k).key(format!("job-prepare-{}",r.id))),
            );
        }
        if records.len() > 20 {
            body = body.child(
                row()
                    .gap(8.)
                    .child(
                        Button::new("Previous records")
                            .disabled(offset == 0)
                            .on_press(move |s: &mut State| {
                                s.record_offset = offset.saturating_sub(20)
                            })
                            .build(k)
                            .key("records-prev"),
                    )
                    .child(
                        Button::new("Next records")
                            .disabled(offset + 20 >= records.len())
                            .on_press(move |s: &mut State| s.record_offset = offset + 20)
                            .build(k)
                            .key("records-next"),
                    ),
            );
        }
    }
    body=body.child(detail("Local only · 48 items per agent · text up to 64 KiB · PDF/DOCX up to 8 MiB, original and extracted text retained locally · image previews up to 384 pixels. No automatic provider upload.",k))
        .child(row().gap(8.).child(Button::new("Spaces").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.open_section(Section::Spaces)).build(k).key("library-spaces").h(crate::theme::TOUCH_TARGET)).child(Button::new("Saved messages").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.open_section(Section::Collections)).build(k).key("library-collections").h(crate::theme::TOUCH_TARGET)));
    frame("library-page", body, k)
}
fn job_panel(s: &State, k: &Kit) -> El {
    let bot = s.active_bot_id();
    let mut panel = col().w_full().gap(8.).padding(12.).radius(12.).fill(k.c.layer_01)
        .child(text("Candidate and application drafts").font(k.ty.ui_medium).color(k.c.text_base).wrap())
        .child(detail("Private local profile. Explicitly select a resume from this agent's files, then prepare a draft from a saved listing. No automatic model access or submission.",k));
    if let Some(notice) = &s.job_notice {
        panel = panel.child(text(notice).role("status").color(k.c.text_base).wrap());
    }
    if let Some(edit) = &s.job_edit {
        for (i, label) in crate::job_store::LABELS.iter().enumerate() {
            panel = panel.child(
                TextInput::new(&edit.fields[i])
                    .label(*label)
                    .placeholder(*label)
                    .width(None)
                    .on_edit(move |s: &mut State| s.candidate_field(i))
                    .height(crate::theme::TOUCH_TARGET)
                    .build(k)
                    .key(format!("candidate-field-{i}")),
            );
        }
        panel = panel.child(
            row()
                .gap(8.)
                .child(
                    Button::new("Save profile revision")
                        .on_press(move |s: &mut State| s.save_candidate(bot))
                        .build(k)
                        .key("candidate-save"),
                )
                .child(
                    Button::new("Cancel")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut State| s.job_edit = None)
                        .build(k)
                        .key("candidate-cancel"),
                ),
        );
    } else {
        if let Some(c) = &s.job_data.candidate {
            let (filled, total, percent) = crate::job_store::completeness(&c.facts);
            let missing = crate::job_store::LABELS
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != 1 && c.facts[*i].trim().is_empty())
                .map(|(_, label)| *label)
                .collect::<Vec<_>>();
            panel = panel
                .child(
                    text(format!("Profile completeness: {percent}%"))
                        .font(k.ty.ui_medium)
                        .color(k.c.text_base)
                        .wrap(),
                )
                .child(
                    el().w(200.).h(8.).radius(4.).fill(k.c.layer_02).child(
                        el().w(200. * percent as f32 / 100.)
                            .h(8.)
                            .radius(4.)
                            .fill(k.c.text_base),
                    ),
                )
                .child(detail(
                    if missing.is_empty() {
                        "All counted sections filled; contact is optional."
                    } else {
                        "Missing sections (contact optional):"
                    },
                    k,
                ));
            if !missing.is_empty() {
                panel = panel.child(detail(&missing.join(", "), k));
            }
            panel = panel.child(detail(
                &format!(
                    "Candidate revision #{} · {}/{} fields filled (not a qualification score)",
                    c.id, filled, total
                ),
                k,
            ));
        } else {
            panel = panel.child(detail(
                "Profile completeness: 0% · No candidate profile saved.",
                k,
            ));
        }
        panel = panel.child(
            Button::new("Edit candidate profile")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut State| {
                    s.candidate_history = crate::job_store::Panel::default();
                    s.edit_candidate();
                })
                .build(k)
                .key("candidate-edit"),
        );
    }
    panel = panel.child(
        Button::new("Inspect candidate revision history")
            .variant(ButtonVariant::Outline)
            .disabled(s.current().archived || s.job_edit.is_some())
            .on_press(State::open_candidate_history)
            .build(k)
            .key("candidate-history-open"),
    );
    if s.candidate_history.scope == Some((bot, s.current().id)) && !s.current().archived {
        panel = panel.child(detail("Shared workspace profile · newest first, at most 200 revisions. Select an exact version to disclose its fields and compare. Restore creates a new revision; existing draft answers and ATS evidence stay historical and stale. No extraction or provider call.", k));
        for v in &s.candidate_history.rows {
            let id = v.id;
            panel = panel
                .child(detail(
                    &format!(
                        "Revision #{} · {} · {}{}",
                        id,
                        v.created,
                        v.provenance,
                        if s.job_data.candidate.as_ref().is_some_and(|c| c.id == id) {
                            " · current"
                        } else {
                            " · historical"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new(format!("Inspect exact candidate #{id}"))
                        .on_press(move |s: &mut State| s.inspect_candidate_history(id))
                        .build(k)
                        .key(format!("candidate-history-{id}")),
                );
        }
        if let Some(r) = &s.candidate_history.review {
            let valid = s
                .store
                .as_ref()
                .is_some_and(|store| r.valid(store.connection(), bot, s.current().id).is_ok());
            if valid {
                panel = panel.child(detail(&format!("Explicit inspection: current #{} → selected #{}. Exact per-field comparison (empty fields shown as ∅).", r.current.id, r.source.id), k));
                for (i, label) in crate::job_store::LABELS.iter().enumerate() {
                    let before = &r.current.facts[i];
                    let after = &r.source.facts[i];
                    panel = panel.child(
                        detail(
                            &format!(
                                "{} · {}\nCurrent: {}\nSelected: {}",
                                label,
                                if before == after {
                                    "unchanged"
                                } else {
                                    "changed"
                                },
                                if before.is_empty() { "∅" } else { before },
                                if after.is_empty() { "∅" } else { after }
                            ),
                            k,
                        )
                        .wrap_anywhere(),
                    );
                }
                let nonce = r.nonce.clone();
                panel = panel.child(
                    Button::new("Confirm restore as NEW candidate revision")
                        .disabled(r.current.id == r.source.id)
                        .on_press(move |s: &mut State| s.confirm_candidate_restore(&nonce))
                        .build(k)
                        .key("candidate-history-confirm"),
                );
            } else {
                panel = panel.child(detail("Review expired or exact candidate data changed. Inspect the version again; bodies are hidden.", k));
            }
        }
        panel = panel.child(
            Button::new("Close candidate inspection")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.candidate_history = crate::job_store::Panel::default())
                .build(k)
                .key("candidate-history-close"),
        );
    }
    if let Some(resume) = s.job_data.resume.as_ref().filter(|r| r.bot == bot) {
        panel = panel.child(detail(
            &format!(
                "Resume #{} · {} · {}",
                resume.id,
                resume.name,
                if resume.available {
                    "Available locally"
                } else {
                    "Missing or changed; choose another file"
                }
            ),
            k,
        ));
        if resume.available {
            let command = format!("/resume-extract {}", resume.id);
            panel=panel.child(Button::new("Prepare AI resume extraction").variant(ButtonVariant::Outline)
                .disabled(!s.live_allowed() || !s.provider.live || s.provider.chatgpt_client.is_none())
                .on_press(move|s:&mut State|s.prepare_tool(&command)).build(k).key("resume-extract"))
                .child(detail("Uses the selected authorized ChatGPT plan/model after a separate exact-text approval. Suggestions require your review. If unavailable, select ChatGPT in Settings.",k));
        }
    } else {
        panel=panel.child(detail("No resume selected for this agent. Import a text resume or extract PDF/DOCX, then choose Use as text resume.",k));
    }
    panel = panel.child(crate::job_store::resume_history_card(s, k));
    if let Some((chat, r, _)) = &s.job_removal {
        if *chat == s.current().id && r.owner == bot {
            let label = match r.kind {
                crate::job_store::RemovalKind::CandidateHistory => {
                    "all shared workspace candidate profile revisions".to_owned()
                }
                crate::job_store::RemovalKind::ResumeSelections => {
                    "all selected agent resume references (not files)".to_owned()
                }
                crate::job_store::RemovalKind::CancelledDraft(id) => {
                    format!("cancelled local draft #{id}, its answers and preparation history")
                }
            };
            panel=panel.child(detail(&format!("Permanently remove {} local record(s): {}. Referenced data blocks deletion. Files, run history, backups and external copies remain.",r.rows,label),k))
                .child(Button::new("Confirm exact local deletion").variant(ButtonVariant::Outline).on_press(State::confirm_job_removal).build(k).key("job-removal-confirm"))
                .child(Button::new("Keep records").on_press(|s:&mut State|s.job_removal=None).build(k));
        }
    } else {
        if s.job_data.candidate.is_some() {
            panel = panel.child(
                Button::new("Review delete shared candidate profile history")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        s.review_job_removal(bot, crate::job_store::RemovalKind::CandidateHistory)
                    })
                    .build(k)
                    .key("job-delete-profile"),
            );
        }
        if s.job_data.resume.is_some() {
            panel = panel.child(
                Button::new("Review delete agent resume selections")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        s.review_job_removal(bot, crate::job_store::RemovalKind::ResumeSelections)
                    })
                    .build(k)
                    .key("job-delete-resume-selections"),
            );
        }
    }
    panel=panel.child(detail(&format!("Application tracker report · {} of 12 drafts selected. Copies only bounded local preparation metadata to a new editable Spaces document.",s.job_shortlist.tracker_selected.len()),k))
        .child(Button::new("Review selected application tracker report").disabled(!s.live_allowed() || s.current().archived || s.job_shortlist.tracker_selected.is_empty()).on_press(State::review_application_tracker).build(k).key("application-tracker-review"))
        .child(Button::new("Clear tracker selection and review").on_press(|s:&mut State|{s.job_shortlist.tracker_selected.clear();s.job_shortlist.tracker_review=None;}).build(k).key("application-tracker-clear"));
    if let Some((r, until)) = &s.job_shortlist.tracker_review {
        if r.bot == bot
            && r.chat == s.current().id
            && r.selected == s.job_shortlist.tracker_selected
        {
            panel=panel.child(detail("Exact report content below. Separate one-use confirmation expires after five minutes; all draft snapshots and local evidence will be rechecked atomically. No employer or provider action.",k));
            if let crate::structured_store::Content::Document(d) = &r.content {
                panel = panel.child(text(&d.title).font(k.ty.ui_medium).wrap());
                for block in &d.blocks {
                    panel = panel.child(detail(&block.text, k));
                }
            }
            let token = r.confirmation.clone();
            panel = panel
                .child(
                    Button::new("Confirm exact tracker report creation in Spaces")
                        .disabled(
                            std::time::Instant::now() >= *until
                                || !s.live_allowed()
                                || s.current().archived,
                        )
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut State| s.save_application_tracker(&token))
                        .build(k)
                        .key("application-tracker-confirm"),
                )
                .child(
                    Button::new("Discard tracker review")
                        .on_press(|s: &mut State| s.job_shortlist.tracker_review = None)
                        .build(k)
                        .key("application-tracker-discard"),
                );
        }
    }
    panel = panel.child(
        Button::new("Inspect / refresh local tracker receipts")
            .disabled(!s.live_allowed() || s.current().archived)
            .on_press(State::inspect_application_tracker_receipts)
            .build(k)
            .key("application-tracker-receipts"),
    );
    if !s.job_shortlist.tracker_inventory.is_empty() {
        panel=panel.child(detail("Receipt verification snapshot; refresh to recheck current artifact and sources. Edited content never inherits the original report's verification.",k));
    }
    for r in &s.job_shortlist.tracker_inventory {
        panel=panel.child(detail(&format!("Tracker artifact #{}\n{} · {}\nCreated content SHA-256 {}\nSource evidence SHA-256 {}",r.artifact,r.artifact_status,r.source_status,r.digest,r.source_digest),k));
        for reference in &r.references {
            panel=panel.child(detail(&format!("Created reference: draft #{} · saved record #{} · source run #{} · fields r{}\nExact draft SHA-256 {}\nLocal evidence SHA-256 {}",reference.draft,reference.record,reference.source_run,reference.field_revision,reference.snapshot_digest,reference.evidence_digest),k));
        }
    }
    for draft in s.job_data.drafts.iter().filter(|d| d.bot == bot) {
        let mut card=col().gap(6.).padding(8.).radius(8.).fill(k.c.page)
            .child(text(&draft.title).font(k.ty.ui_medium).color(k.c.text_base).wrap())
            .child(detail(&format!("Draft #{} · {} · Board identifier: {}\nSource run #{} · Candidate #{} · Resume #{}\n{}",draft.id,
                if draft.status==crate::jobs::Status::Queued {"Queued locally — not submitted"} else {"Cancelled locally"},
                draft.board,draft.source_run,draft.candidate_version,draft.resume_version,draft.destination),k));
        let snap = draft.clone();
        let selected = s
            .job_shortlist
            .tracker_selected
            .iter()
            .any(|d| d.id == draft.id);
        card = card.child(
            Button::new(if selected {
                "Remove from tracker report"
            } else {
                "Select for tracker report"
            })
            .pressed(selected)
            .disabled(
                !s.live_allowed()
                    || s.current().archived
                    || (!selected && s.job_shortlist.tracker_selected.len() >= 12),
            )
            .on_press(move |s: &mut State| s.toggle_application_tracker(&snap))
            .build(k)
            .key(format!("application-tracker-select-{}", draft.id)),
        );
        let current = crate::job_store::pinned_inputs_match(
            draft,
            s.job_data.candidate.as_ref(),
            s.job_data.resume.as_ref(),
            &s.source_records,
        );
        card = card.child(detail(
            crate::job_store::preparation_label(draft, current),
            k,
        ));
        for h in s
            .local_ats_history
            .iter()
            .filter(|h| h.link.as_ref().is_some_and(|l| l.draft == draft.id))
        {
            let l = h.link.as_ref().unwrap();
            card = card.child(detail(
                &format!(
                    "Synthetic exercise #{} · {} · fields r{}{} — not an employer submission",
                    h.id,
                    h.status,
                    l.field_revision,
                    if l.field_revision == draft.field_review.revision {
                        " (current field revision)"
                    } else {
                        " (historical revision)"
                    }
                ),
                k,
            ));
        }

        let snap = draft.clone();
        card = card.child(
            Button::new("Inspect local preparation evidence")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.inspect_job_evidence(&snap))
                .build(k)
                .key(format!("job-evidence-{}", draft.id)),
        );
        if let Some(v) = s
            .job_evidence
            .as_ref()
            .filter(|v| v.owner == bot && v.chat == s.current().id && v.draft == draft.id)
        {
            card=card.child(detail(&format!("Local inspection snapshot · {} · candidate #{} ({}) · resume #{} ({}) · source #{} ({}) · listing {}. Fields r{}: {} entered field definitions; {} required answers missing/unconfirmed; {}. No employer submission evidence.",v.status,v.candidate,if v.candidate_current{"current"}else{"missing or stale"},v.resume,if v.resume_current{"current and available"}else{"missing or stale"},v.source_run,if v.source_current{"current saved observation"}else{"missing or stale"},if v.visible{"visible"}else{"unsaved or missing"},v.field_revision,v.fields,v.missing,if v.reviewed{"locally reviewed"}else{"not reviewed"}),k));
            for r in &v.revisions {
                card = card.child(detail(r, k));
            }
            if v.fixtures.is_empty() {
                card = card.child(detail("No linked fixture receipt records.", k));
            }
            for h in &v.fixtures {
                card=card.child(detail(&format!("Synthetic exercise #{} · {} · candidate #{} resume #{} fields r{} · {} · {} · {}. Never employer submission.",h.id,h.status,h.candidate,h.resume,h.field_revision,if h.exact_current_inputs{"matches pinned draft revision"}else{"historical or changed draft revision"},if h.review_verified{"validated stored fixture review proof"}else{"no verified review receipt"},if h.submit_verified{"validated stored fixture-only submission proof"}else if h.unknown{"pending or unknown outcome"}else{"no verified fixture submission receipt"}),k));
            }
            card=card.child(detail(&format!("{} unlinked fixture record(s) not attributed to this draft. Inspection is local historical metadata, not live site verification.",v.unlinked),k))
                .child(Button::new("Close evidence inspection").on_press(|s:&mut State|s.job_evidence=None).build(k));
        }
        if !current || draft.status == crate::jobs::Status::Cancelled {
            if let Some((chat, r, _)) = s
                .job_recovery
                .as_ref()
                .filter(|(chat, r, _)| *chat == s.current().id && r.previous == *draft)
            {
                let _ = chat;
                card=card.child(detail(&format!("Reset only local preparation for {}. Candidate #{} → #{}; resume #{} → #{}; source #{} → #{}. All prior answers and confirmations cleared; old revision metadata retained. No employer contacted.",draft.title,draft.candidate_version,r.candidate.id,draft.resume_version,r.resume.id,draft.source_run,r.source.run),k))
                    .child(Button::new("Confirm local preparation reset").on_press(State::confirm_job_recovery).build(k).key(format!("job-recover-confirm-{}",draft.id)))
                    .child(Button::new("Discard recovery review").on_press(|s:&mut State|s.job_recovery=None).build(k));
            } else {
                let snap = draft.clone();
                card = card.child(
                    Button::new("Review local preparation reset")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_job_recovery(bot, &snap))
                        .build(k)
                        .key(format!("job-recover-{}", draft.id)),
                );
            }
        }
        if draft.status == crate::jobs::Status::Queued {
            card = card
                .child(job_fields(s, k, draft))
                .child(crate::external_job_review::card(s, k, draft));
            card=card.child(detail("Synthetic ATS review · local validation only. Real uploads and submissions disabled.",k));
            for run in s
                .runs
                .iter()
                .filter(|r| {
                    r.bot == bot
                        && r.status == crate::runs::Status::Completed
                        && r.operation == crate::runs::Operation::McpCall
                        && r.payload == crate::desktop::fixture_proposal()
                })
                .take(3)
            {
                let snap = draft.clone();
                let rid = run.id;
                card = card.child(
                    Button::new(format!("Preview fixture review from run #{rid}"))
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.preview_ats_fixture(&snap, rid))
                        .build(k)
                        .key(format!("ats-preview-{}-{rid}", draft.id)),
                );
            }
            if let Some(m) = s
                .ats_preview
                .as_ref()
                .filter(|m| m.draft == draft.id && m.owner == bot)
            {
                card=card.child(detail(&format!("Candidate v{} · resume v{} · original {} bytes · SHA256 {} · saved destination {} (not contacted)",m.candidate,m.resume,m.original_size,m.original_sha256,m.destination),k));
                for a in &m.answers {
                    card = card.child(detail(&format!("{}: {}", a.field, a.value), k));
                }
                card = card
                    .child(
                        Button::new("Confirm fixture answers and save manifest")
                            .variant(ButtonVariant::Outline)
                            .on_press(State::save_ats_fixture_review)
                            .build(k)
                            .key(format!("ats-save-{}", draft.id)),
                    )
                    .child(
                        Button::new("Discard fixture review")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.ats_preview = None)
                            .build(k),
                    );
            }
            for r in s
                .ats_reviews
                .iter()
                .filter(|r| r.manifest.draft == draft.id && r.manifest.owner == bot)
                .take(10)
            {
                card = card.child(detail(
                    &format!(
                        "Fixture #{} · {} · digest {}",
                        r.id,
                        r.status,
                        r.manifest.digest()
                    ),
                    k,
                ));
                card=card.child(detail(&format!("Candidate v{} · original resume v{} · {} bytes · SHA256 {} · source run #{} · detection run #{} · destination {} (not contacted)",r.manifest.candidate,r.manifest.resume,r.manifest.original_size,r.manifest.original_sha256,r.manifest.source_run,r.manifest.detection_run,r.manifest.destination),k));
                for a in &r.manifest.answers {
                    card = card.child(detail(&format!("{}: {}", a.field, a.value), k));
                }
                if let Some(action) = &r.action {
                    card = card.child(detail(
                        &format!("Local receipt {action}. Not submitted; no uploaded file."),
                        k,
                    ));
                } else {
                    let snap = r.clone();
                    card = card.child(
                        Button::new(if r.status == "proposed" {
                            "Approve exact fixture manifest"
                        } else {
                            "Validate approved fixture locally"
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.advance_ats_fixture(&snap))
                        .build(k)
                        .key(format!("ats-advance-{}", r.id)),
                    );
                }
            }

            let id = draft.id;
            let chat = s.current().id;
            if let Some(r) = s.job_cancel_confirm.as_ref().filter(|r| {
                r.evidence().draft == id
                    && r.evidence().owner == bot
                    && r.evidence().chat == chat
                    && !s.current().archived
            }) {
                let nonce = r.nonce().to_owned();
                card = card
                    .child(detail(crate::job_store::cancellation::LOCAL_ONLY, k))
                    .child(
                        text(serde_json::to_string_pretty(r.evidence()).unwrap_or_default())
                            .font(k.ty.small)
                            .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Confirm reviewed local cancellation")
                            .variant(ButtonVariant::Submit)
                            .disabled(r.expired())
                            .on_press(move |s: &mut State| s.confirm_job_cancel(&nonce))
                            .build(k)
                            .key(format!("job-cancel-confirm-{id}")),
                    )
                    .child(
                        Button::new("Keep draft")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut State| s.job_cancel_confirm = None)
                            .build(k)
                            .key(format!("job-cancel-keep-{id}")),
                    );
            } else {
                let snap = draft.clone();
                card = card.child(
                    Button::new("Review local draft cancellation")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_job_cancel(bot, chat, &snap))
                        .build(k)
                        .key(format!("job-cancel-{id}")),
                );
            }
        }
        let chat = s.current().id;
        let id = draft.id;
        card = card.child(
            Button::new("Inspect local cancellation history")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.inspect_job_cancel_history(bot, chat))
                .build(k)
                .key(format!("job-cancel-history-{id}")),
        );
        if let Some((b, c, h)) = &s.job_cancel_history {
            if *b == bot && *c == chat && !s.current().archived {
                if let Some(r) = h.receipt_for(draft) {
                    card = card
                        .child(detail(
                            &format!(
                                "Reviewed local cancellation UTC {} · SHA-256 {}",
                                r.recorded_at, r.digest
                            ),
                            k,
                        ))
                        .child(detail(crate::job_store::cancellation::LOCAL_ONLY, k));
                } else if draft.status == crate::jobs::Status::Cancelled {
                    card = card.child(detail(
                        "No matching reviewed cancellation receipt; legacy history unknown.",
                        k,
                    ));
                }
                for r in h.receipts.iter().filter(|r| r.evidence.draft == id) {
                    card = card.child(detail(
                        &format!(
                            "Historical cancellation · fields r{} · UTC {} · SHA-256 {}",
                            r.evidence.field_revision, r.recorded_at, r.digest
                        ),
                        k,
                    ));
                }
                card = card.child(
                    Button::new("Close cancellation history")
                        .on_press(|s: &mut State| s.job_cancel_history = None)
                        .build(k),
                );
            }
        }
        if draft.status == crate::jobs::Status::Cancelled && s.job_removal.is_none() {
            let id = draft.id;
            card = card.child(
                Button::new("Review delete cancelled local draft")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| {
                        s.review_job_removal(bot, crate::job_store::RemovalKind::CancelledDraft(id))
                    })
                    .build(k)
                    .key(format!("job-delete-draft-{id}")),
            );
        }
        panel = panel.child(card.key(format!("job-draft-{}", draft.id)));
    }
    panel
}
fn job_fields(s: &State, k: &Kit, draft: &crate::job_store::Draft) -> El {
    use crate::job_store::{FieldAction, pinned_inputs_match};
    let bot = draft.bot;
    let id = draft.id;
    let review = &draft.field_review;
    let current = pinned_inputs_match(
        draft,
        s.job_data.candidate.as_ref(),
        s.job_data.resume.as_ref(),
        &s.source_records,
    );
    let status = if review.fields.is_empty() {
        "No manual fields yet".to_owned()
    } else if review.reviewed && current {
        "Local answers reviewed — not submission approval".into()
    } else if review.reviewed {
        "Prior review is outdated — pinned inputs changed".into()
    } else if review.missing() > 0 {
        format!(
            "Missing information · {} required answers need confirmation",
            review.missing()
        )
    } else if review.ready() {
        "Ready for local answer review".into()
    } else {
        "Confirm remaining entered answers".into()
    };
    let mut panel = col().w_full().gap(6.).child(detail(&status, k));
    if !current {
        panel = panel.child(detail(
            "Pinned listing, candidate or resume is no longer current. Final review is blocked.",
            k,
        ));
    }
    let Some(edit) = s.job_field_edit.as_ref().filter(|e| e.draft_id == id) else {
        return panel.child(
            Button::new("Review application fields")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut State| s.open_job_fields(bot, id))
                .build(k)
                .key(format!("job-fields-{id}")),
        );
    };
    panel=panel.child(detail("Enter fields from a form you reviewed. This is manual preparation, not ATS detection. No answers are inferred or sent.",k));
    for (i, field) in review.fields.iter().enumerate() {
        let key = field.key.clone();
        let mut item = col()
            .gap(5.)
            .padding(8.)
            .radius(8.)
            .fill(k.c.layer_01)
            .child(
                text(&field.key)
                    .font(k.ty.ui_medium)
                    .color(k.c.text_base)
                    .wrap(),
            )
            .child(detail(
                if field.required {
                    "Required"
                } else {
                    "Optional"
                },
                k,
            ))
            .child(detail(
                &format!(
                    "{} · {}",
                    field.answer.as_deref().unwrap_or("No answer"),
                    if field.confirmed {
                        "Confirmed by you"
                    } else {
                        "Not confirmed"
                    }
                ),
                k,
            ));
        if edit.answer_key.as_deref() == Some(field.key.as_str()) {
            let snap = draft.clone();
            item = item
                .child(
                    TextInput::new(&edit.answer)
                        .label("Answer")
                        .placeholder("Your answer")
                        .width(None)
                        .on_edit(|s: &mut State| s.job_field_input(true))
                        .height(crate::theme::TOUCH_TARGET)
                        .build(k)
                        .key(format!("job-answer-input-{id}-{i}")),
                )
                .child(
                    Button::new("Save answer (unconfirmed)")
                        .on_press(move |s: &mut State| s.save_job_answer(bot, &snap))
                        .build(k)
                        .key(format!("job-answer-save-{id}-{i}")),
                );
        } else {
            item = item.child(
                Button::new("Edit answer")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.edit_job_answer(bot, id, &key))
                    .build(k)
                    .key(format!("job-answer-edit-{id}-{i}")),
            );
        }
        if current
            && field.answer.is_none()
            && edit.answer_key.is_none()
            && let Some(profile) = s.job_data.candidate.as_ref()
            && let Some((label, value)) = crate::job_store::profile_fact(&field.key, profile)
        {
            let snap = draft.clone();
            let key = field.key.clone();
            let expected = value.to_owned();
            let candidate_version = profile.id;
            item = item
                .child(detail(
                    &format!(
                        "Local profile v{candidate_version} · {label} · suggested exact value:"
                    ),
                    k,
                ))
                .child(
                    text(value)
                        .font(k.ty.small)
                        .color(k.c.text_base)
                        .wrap_anywhere(),
                )
                .child(
                    Button::new("Copy profile value (unconfirmed)")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.change_job_fields(
                                bot,
                                &snap,
                                FieldAction::CopyProfileFact {
                                    key: key.clone(),
                                    candidate_version,
                                    expected: expected.clone(),
                                },
                            )
                        })
                        .build(k)
                        .key(format!("job-copy-profile-{id}-{i}")),
                );
        }
        let key = field.key.clone();
        let snap = draft.clone();
        item = item.child(
            Button::new("Confirm this answer")
                .disabled(field.confirmed || field.answer.is_none() || edit.answer_key.is_some())
                .on_press(move |s: &mut State| {
                    s.change_job_fields(bot, &snap, FieldAction::Confirm { key: key.clone() })
                })
                .build(k)
                .key(format!("job-answer-confirm-{id}-{i}")),
        );
        let key = field.key.clone();
        let snap = draft.clone();
        item = item.child(
            Button::new("Remove manual field")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| {
                    s.change_job_fields(bot, &snap, FieldAction::Remove { key: key.clone() })
                })
                .build(k)
                .key(format!("job-field-remove-{id}-{i}")),
        );
        panel = panel.child(item.key(format!("job-field-{id}-{i}")));
    }
    let snap = draft.clone();
    panel = panel
        .child(
            TextInput::new(&edit.key)
                .label("Field label")
                .placeholder("Add a manual field")
                .width(None)
                .on_edit(|s: &mut State| s.job_field_input(false))
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key(format!("job-field-label-{id}")),
        )
        .child(
            Button::new(if edit.required {
                "Required · change to optional"
            } else {
                "Optional · change to required"
            })
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut State| {
                if let Some(e) = s.job_field_edit.as_mut().filter(|e| e.draft_id == id) {
                    e.required = !e.required;
                }
            })
            .build(k)
            .key(format!("job-field-required-{id}")),
        )
        .child(
            Button::new("Add manual field")
                .disabled(edit.key.text.trim().is_empty())
                .on_press(move |s: &mut State| s.add_job_field(bot, &snap))
                .build(k)
                .key(format!("job-field-add-{id}")),
        );
    let snap = draft.clone();
    panel
        .child(
            Button::new("Record local answer review")
                .disabled(
                    !review.ready()
                        || review.reviewed
                        || !current
                        || edit.answer_key.is_some()
                        || !edit.key.text.trim().is_empty(),
                )
                .on_press(move |s: &mut State| s.change_job_fields(bot, &snap, FieldAction::Review))
                .build(k)
                .key(format!("job-field-review-{id}")),
        )
        .child(
            Button::new("Close field review")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut State| s.job_field_edit = None)
                .build(k)
                .key(format!("job-field-close-{id}")),
        )
}


/// F25/F26/F27 scoped permission lists. Frontend-only, fail-closed:
/// every row is disabled and labelled default-deny; nothing here grants
/// space, scheduled-task, or connector-operation authority.
fn scope_row(label: &str, detail_text: &str, value: &str, key: &str, k: &Kit) -> El {
    let (name, detail_text, value) = (label.to_owned(), detail_text.to_owned(), value.to_owned());
    let muted = k.c.text_muted;
    Button::new(label)
        .variant(ButtonVariant::Ghost)
        .disabled(true)
        .label_with(move |style, ink| {
            row().w_full().center_y().gap(11.0)
                .child(col().grow(1.0).min_w(0.0).gap(2.0)
                    .child(text(&name).font(style).color(ink).wrap())
                    .child(text(&detail_text).font(rune::TextStyle::new(12.5, 400.0)).color(muted).wrap()))
                .child(text(&value).font(rune::TextStyle::new(12.5, 500.0)).color(muted))
        })
        .build(k).key(key.to_owned()).w_full()
        .h(crate::theme::SETTINGS_ROW).justify_start()
}
fn permission_scopes(s: &State, k: &Kit) -> El {
    let selected = s.selected_spaces.len();
    col().w_full().gap(8.).key("connector-permission-scopes")
        .child(detail("Permission scopes · default deny", k))
        .child(col().w_full().padding(8.).gap(2.).radius(20.).fill(k.c.layer_01)
            .child(scope_row("Space permissions",
                &format!("{selected} space(s) selected in Spaces. Selection is not a grant; each space needs an exact reviewed decision."),
                "None granted", "scope-space-permissions", k))
            .child(scope_row("Scheduled-task permissions",
                "A schedule never creates authority. Each scheduled run still needs its own reviewed connector decision.",
                "None granted", "scope-scheduled-permissions", k))
            .child(scope_row("Connector read operations",
                "Exact operation and scope review required before any read.",
                "Ask \u{b7} default deny", "scope-connector-read", k))
            .child(scope_row("Connector write operations",
                "Reviewed write approval required; no standing write grant.",
                "Ask \u{b7} default deny", "scope-connector-write", k))
            .child(scope_row("Connector background operations",
                "No background connector operation is configured.",
                "Off", "scope-connector-background", k)))
}
pub fn connectors(s: &State, k: &Kit) -> El {
    let query = s.connector_query.text.trim().to_lowercase();
    let mut body = col()
        .gap(14.)
        .child(heading("Connectors", k))
        .child(
            TextInput::new(&s.connector_query)
                .label("Search connectors")
                .placeholder("Search")
                .leading_icon(k.glyph.search)
                .width(None)
                .on_edit(|s: &mut State| &mut s.connector_query)
                .height(crate::theme::TOUCH_TARGET)
                .build(k)
                .key("connector-search")
                .h(crate::theme::TOUCH_TARGET),
        )
        .child(
            row()
                .w_full()
                .gap(5.)
                .padding(5.)
                .radius(22.)
                .fill(k.c.layer_01)
                .children([false, true].into_iter().map(|connected| {
                    Button::new(if connected {
                        "Connected"
                    } else {
                        "Available"
                    })
                    .pressed(s.connector_connected == connected)
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut State| s.connector_connected = connected)
                    .build(k)
                    .key(if connected {
                        "connectors-connected"
                    } else {
                        "connectors-available"
                    })
                    .grow(1.)
                    .radius(18.)
                    .h(crate::theme::TOUCH_TARGET)
                })),
        );
    if s.connector_connected {
        body = body.child(detail(
            "Connected lists registered local grants only. A grant is not proof of a live provider connection, and restoring eligibility never grants execution.",
            k,
        ));
    }
    body = body.child(permission_scopes(s, k));
    body = body.child(detail("From this device", k))
        .child(col().w_full().padding(8.).gap(2.).radius(20.).fill(k.c.layer_01)
            .child(scope_row("Calendar", "From this device. No device calendar is connected here.", "Not connected", "connector-device-calendar", k))
            .child(scope_row("Contacts", "From this device. No device contacts are connected here.", "Not connected", "connector-device-contacts", k))
            .child(scope_row("Messages", "From this device. No device messages are connected here.", "Not connected", "connector-device-messages", k))
            .child(scope_row("Phone dialer", "From this device. No phone dialer is connected here.", "Not connected", "connector-device-phone", k))
            .child(scope_row("Notifications", "From this device. No device notifications are connected here.", "Not connected", "connector-device-notifications", k)));
    if !s.connector_connected && query.is_empty() {
        body = body
            .child(detail("Featured", k))
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .children(FEATURED_CONNECTORS.into_iter().map(|(label, term)| {
                        Button::new(label)
                            .variant(ButtonVariant::Outline)
                            .press_on_return(true)
                            .on_press(move |s: &mut State| {
                                s.connector_query.replace_text(term.to_string())
                            })
                            .build(k)
                            .key(format!("connector-featured-{term}"))
                            .h(crate::theme::TOUCH_TARGET)
                            .grow(1.)
                    })),
            );
        body = body
            .child(detail("Categories", k))
            .child(
                row()
                    .w_full()
                    .gap(8.)
                    .children(CONNECTOR_CATEGORIES.into_iter().map(|category| {
                        Button::new(category)
                            .variant(ButtonVariant::Ghost)
                            .press_on_return(true)
                            .on_press(move |s: &mut State| {
                                s.connector_query.replace_text(category.to_lowercase())
                            })
                            .build(k)
                            .key(format!(
                                "connector-category-{}",
                                category.to_lowercase().replace(' ', "-")
                            ))
                            .h(crate::theme::TOUCH_TARGET)
                            .grow(1.)
                    })),
            );
    }
    if s.live_allowed() {
        body = body
            .child(crate::gmail_native::card(s, k))
            .child(crate::calendar_read_plan::card(s, k));
        body = body.child(detail("Reviewed local tool access · selected agent", k))
          .child(text("Gmail · foreground profile authorization").font(k.ty.ui_medium))
          .child(detail("Desktop OAuth is available through --gmail-profile-consent. Standalone CLI grant is separate from native per-agent grants. No inbox bodies or send. Local token presence is not a live connection.",k))
          .child(detail("Use --gmail-profile-status, --gmail-profile-verify, --gmail-profile-refresh or --gmail-profile-revoke in the desktop terminal. No secret is displayed.",k));
        for c in crate::connector_policy::catalog() {
            body = body
                .child(text(c.display_name).font(k.ty.ui_medium))
                .child(detail(c.description, k))
                .child(detail(
                    &format!("{:?} · {}", c.access, c.scopes.join(", ")),
                    k,
                ));
        }
        if let Some(policy) = s.connector_policy.filter(|p| p.bot == s.active_bot_id()) {
            body = body
                .child(detail(
                    if policy.blocked {
                        "Local MCP blocked"
                    } else {
                        "Local MCP proposals permitted; each requires approval"
                    },
                    k,
                ))
                .child(
                    Button::new(if policy.blocked {
                        "Review restoring local MCP access"
                    } else {
                        "Review blocking local MCP access"
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(State::review_connector_policy)
                    .build(k)
                    .key("connector-policy-review"),
                );
            if let Some(review) = s.connector_policy_review.filter(|p| *p == policy)
                && let Ok(delta) = crate::connector_policy::review(review)
            {
                body=body.child(detail(&format!("Eligibility change · add: {} · remove: {}",delta.added.iter().map(|v|v.id).collect::<Vec<_>>().join(", "),delta.removed.iter().map(|v|v.id).collect::<Vec<_>>().join(", ")),k))
                    .child(detail("Blocking cancels queued proposals and revokes queued approvals. It does not cancel remote effects or revoke third-party OAuth.",k))
                    .child(Button::new("Apply reviewed local access change").variant(ButtonVariant::Submit).on_press(State::save_connector_policy).build(k).key("connector-policy-save"))
                    .child(Button::new("Discard review").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.connector_policy_review=None).build(k));
            }
        } else {
            body = body.child(detail("Local policy unavailable; reopen Connectors.", k));
        }
        body=body.child(detail("Selected-agent registered tool proposal restrictions. Restoring eligibility is not permission to execute. Does not revoke OAuth, stop already dispatched effects, or control unregistered/direct UI actions.",k));
        body = body.child(crate::native_custom_safety::card(s, k));
        body = body.child(crate::native_independent_review::card(s, k));
        body = body.child(crate::notion_fixture::card(s, k));
        let mut composio = col().key("composio-fixture-catalog").w_full().gap(8.);
        composio = composio.child(detail("Composio · synthetic direct-tool catalog", k));
        match crate::composio_adapter::fixture_catalog() {
            Ok(catalog) => {
                for toolkit in crate::composio_adapter::Toolkit::all() {
                    let tools = catalog.for_toolkit(toolkit).collect::<Vec<_>>();
                    let reads = tools
                        .iter()
                        .filter(|t| t.access() == crate::composio_adapter::Access::Read)
                        .count();
                    composio = composio.child(detail(
                        &format!(
                            "{} · {} fixture tool(s) · {} read / {} write · discovery only",
                            toolkit.label(),
                            tools.len(),
                            reads,
                            tools.len() - reads
                        ),
                        k,
                    ));
                }
                composio = composio.child(detail(
                    &format!(
                        "Fixture catalog digest {}…{} · {} tools. No network call, credential, grant or tool result.",
                        &catalog.digest()[..8],
                        &catalog.digest()[catalog.digest().len() - 8..],
                        catalog.tools().len()
                    ),
                    k,
                ));
            }
            Err(_) => {
                composio =
                    composio.child(detail("Fixture catalog unavailable; no Composio claim.", k));
            }
        }
        composio = composio.child(detail(
            "Live Composio is disabled. This is a synthetic allowlist and schema subset, not verified upstream discovery. Local MCP proposals use the shared durable run queue and exact individual approvals; writes need explicit write approval. No credential, live account, remote transport, subscription or paid fallback is enabled.",
            k,
        ));
        composio = composio.child(detail("One bounded offline example: list synthetic Slack channels. Prepare a separate exact read approval; no socket, actual Slack account or write authority.",k))
            .child(Button::new("Review synthetic Composio read").variant(ButtonVariant::Outline)
                .press_on_return(true).disabled(!s.live_allowed() || s.current().archived)
                .on_press(State::propose_composio_offline_read).build(k).key("composio-offline-read"))
            .child(detail("Exact live read only: GOOGLECALENDAR_EVENTS_LIST calendar_id=primary max_results=1 through the shared queue. Requires mode-0600 ~/.config/tara/composio.env and an ACTIVE googlecalendar connected account; ACTIVE is re-checked before execute. No write tool is admitted.",k))
            .child(Button::new("Review Google Calendar read (Composio)").variant(ButtonVariant::Outline)
                .press_on_return(true).disabled(!s.live_allowed() || s.current().archived)
                .on_press(State::propose_composio_calendar_read).build(k).key("composio-calendar-read"));
        body = body.child(composio);
        if let Some(policy) = s.preflight_policy.filter(|p| p.bot == s.active_bot_id()) {
            let chat = s.current().id;
            body = body
                .child(detail(
                    if policy.required {
                        "Local tool preflight required"
                    } else {
                        "Local tool preflight optional policy off"
                    },
                    k,
                ))
                .child(
                    Button::new("Review preflight policy change")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_preflight_policy(policy, chat))
                        .build(k)
                        .key("preflight-policy-review"),
                )
                .child(
                    Button::new("Inspect preflight policy history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| {
                            s.inspect_preflight_history(policy.bot, chat)
                        })
                        .build(k)
                        .key("preflight-history"),
                );
            if let Some(review) = s
                .preflight_policy_review
                .as_ref()
                .filter(|r| r.chat == chat && r.policy == policy)
            {
                let nonce = review.nonce.clone();
                body=body.child(detail(&format!("{} extra local preflight; {} exact queued tool proposals will be cancelled or revoked. No new capability is granted. Five-minute review.",if policy.required{"Disable"}else{"Require"},review.queue.len()),k));
                for row in &review.queue {
                    body = body.child(detail(
                        &format!(
                            "Run #{} · {} · {} · chat #{}",
                            row.id, row.operation, row.status, row.chat
                        ),
                        k,
                    ));
                }
                body = body
                    .child(
                        Button::new("Apply reviewed preflight policy")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_preflight_policy(&nonce))
                            .build(k)
                            .key("preflight-policy-save"),
                    )
                    .child(
                        Button::new("Discard policy review")
                            .on_press(|s: &mut State| s.preflight_policy_review = None)
                            .build(k),
                    );
            }
            if let Some((bot, owner_chat, rows)) = &s.preflight_history {
                if *bot == policy.bot && *owner_chat == chat && !s.current().archived {
                    body=body.child(detail("Last 32 reviewed local transitions. Earlier legacy changes may lack receipts. No external validation or payloads.",k));
                    for row in rows {
                        body=body.child(detail(&format!("Revision {} · {} · {} queue decisions · reviewed chat #{} · Unix {}",row.revision,if row.required{"required"}else{"optional"},row.queue.len(),row.chat,row.confirmed),k));
                    }
                    body = body.child(
                        Button::new("Close preflight history")
                            .on_press(|s: &mut State| s.preflight_history = None)
                            .build(k),
                    );
                }
            }
        }
        for policy in &s.operation_policies {
            let expected = *policy;
            body = body
                .child(detail(
                    &format!(
                        "{} · {}",
                        policy.operation.label(),
                        if policy.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new(if policy.blocked {
                        "Review restore proposal eligibility"
                    } else {
                        "Review restrict operation"
                    })
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut State| s.review_operation_policy(expected))
                    .build(k)
                    .key(format!(
                        "operation-policy-review-{}",
                        policy.operation.key()
                    )),
                );
            if s.operation_policy_review
                .as_ref()
                .is_some_and(|(chat, p, _)| *chat == s.current().id && p == policy)
            {
                body=body.child(detail("Exact selected-agent change. Blocking cancels queued proposals and revokes approvals; already dispatched effects may continue.",k))
                    .child(Button::new("Apply reviewed restriction change").variant(ButtonVariant::Submit).on_press(State::save_operation_policy).build(k).key("operation-policy-save"))
                    .child(Button::new("Discard restriction review").variant(ButtonVariant::Ghost).on_press(|s:&mut State|s.operation_policy_review=None).build(k));
            }
        }
        body=body.child(detail("Exact local MCP destination restrictions. Both discovery and invocation are covered. No network access is tested.",k))
            .child(TextInput::new(&s.endpoint_policy_input).label("Loopback MCP endpoint").width(None).on_edit(|s:&mut State|&mut s.endpoint_policy_input).height(crate::theme::TOUCH_TARGET).build(k).key("mcp-endpoint-input"))
            .child(Button::new("Review endpoint restriction").variant(ButtonVariant::Outline).on_press(State::review_endpoint_policy).build(k).key("mcp-endpoint-review"));
        for p in s
            .endpoint_policies
            .iter()
            .filter(|p| p.bot == s.active_bot_id())
        {
            let ep = p.endpoint.clone();
            body = body
                .child(detail(
                    &format!(
                        "{} · r{} · {}",
                        p.endpoint,
                        p.revision,
                        if p.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new("Select endpoint")
                        .on_press(move |s: &mut State| {
                            s.endpoint_policy_review = None;
                            s.endpoint_policy_input.replace_text(&ep);
                        })
                        .build(k)
                        .key(format!("mcp-endpoint-select-{}", p.endpoint)),
                );
        }
        if let Some((chat, p, _)) = &s.endpoint_policy_review {
            if *chat == s.current().id
                && p.bot == s.active_bot_id()
                && s.endpoint_policy_input.text == p.endpoint
            {
                body=body.child(detail(&format!("{} {} · both transitions invalidate queued decisions at this exact endpoint. Already dispatched effects may continue; no new authorization.",if p.blocked{"Restore eligibility for"}else{"Restrict"},p.endpoint),k))
                    .child(Button::new("Apply reviewed endpoint change").variant(ButtonVariant::Submit).on_press(State::save_endpoint_policy).build(k).key("mcp-endpoint-save"))
                    .child(Button::new("Discard endpoint review").on_press(|s:&mut State|s.endpoint_policy_review=None).build(k));
            }
        }
        body=body.child(detail("Exact MCP invocation restrictions at the endpoint above. Discovery remains separately controlled. No server contact.",k))
            .child(TextInput::new(&s.tool_policy_name).label("Exact tool name").width(None).on_edit(|s:&mut State|&mut s.tool_policy_name).height(crate::theme::TOUCH_TARGET).build(k).key("mcp-tool-policy-name"))
            .child(Button::new("Review exact tool restriction").on_press(State::review_tool_policy).build(k).key("mcp-tool-policy-review"));
        for p in s
            .tool_policies
            .iter()
            .filter(|p| p.bot == s.active_bot_id())
        {
            let ep = p.endpoint.clone();
            let name = p.name.clone();
            body = body
                .child(detail(
                    &format!(
                        "{} · {} · r{} · {}",
                        p.endpoint,
                        p.name,
                        p.revision,
                        if p.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new("Select tool restriction")
                        .on_press(move |s: &mut State| {
                            s.tool_policy_review = None;
                            s.endpoint_policy_review = None;
                            s.endpoint_policy_input.replace_text(&ep);
                            s.tool_policy_name.replace_text(&name);
                        })
                        .build(k)
                        .key(format!("mcp-tool-policy-select-{}-{}", p.endpoint, p.name)),
                );
        }
        if let Some((chat, p, _)) = &s.tool_policy_review {
            if *chat == s.current().id
                && p.bot == s.active_bot_id()
                && s.endpoint_policy_input.text == p.endpoint
                && s.tool_policy_name.text == p.name
            {
                body=body.child(detail(&format!("{} {} at {}. Both transitions invalidate matching queued calls, including cache-wrapped calls. No recall of dispatched effects.",if p.blocked{"Restore eligibility for"}else{"Restrict"},p.name,p.endpoint),k))
                    .child(Button::new("Apply reviewed tool change").variant(ButtonVariant::Submit).on_press(State::save_tool_policy).build(k).key("mcp-tool-policy-save"))
                    .child(Button::new("Discard tool review").on_press(|s:&mut State|s.tool_policy_review=None).build(k));
            }
        }
        body=body.child(detail("Delegation restrictions — selected source agent to exact recipient agent, all recipient chats. Previously transferred task text and separately approved recipient work are not recalled.",k));
        for policy in s
            .recipient_policies
            .iter()
            .filter(|p| p.bot == s.active_bot_id())
        {
            let snap = policy.clone();
            let name = s
                .bots
                .iter()
                .find(|b| b.id == policy.recipient)
                .map(|b| b.profile.name.as_str())
                .unwrap_or("Unknown agent");
            body = body
                .child(detail(
                    &format!(
                        "{} #{} · r{} · {}",
                        name,
                        policy.recipient,
                        policy.revision,
                        if policy.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new("Review recipient restriction")
                        .on_press(move |s: &mut State| s.review_recipient_policy(&snap))
                        .build(k)
                        .key(format!("delegate-recipient-{}", policy.recipient)),
                );
        }
        if let Some((chat, p, _)) = &s.recipient_policy_review {
            if *chat == s.current().id && p.bot == s.active_bot_id() {
                body=body.child(detail(&format!("{} recipient #{}; matching queued handoffs invalidated and affected automatic progression stopped. No new permissions.",if p.blocked{"Restore eligibility for"}else{"Restrict"},p.recipient),k))
                    .child(Button::new("Confirm reviewed recipient change").variant(ButtonVariant::Submit).on_press(State::save_recipient_policy).build(k).key("delegate-recipient-confirm"))
                    .child(Button::new("Discard recipient review").on_press(|s:&mut State|s.recipient_policy_review=None).build(k));
            }
        }
        body=body.child(detail("Registered HTTPS host restrictions — both website launch and text retrieval, all paths and ports on this exact normalized host. Subdomains, other aliases, browser navigation and direct UI actions are not covered.",k))
            .child(TextInput::new(&s.website_policy_input).label("HTTPS host root").width(None).on_edit(|s:&mut State|&mut s.website_policy_input).height(crate::theme::TOUCH_TARGET).build(k).key("website-host-policy-input"))
            .child(Button::new("Review exact website host restriction").on_press(State::review_website_policy).build(k).key("website-host-policy-review"));
        for p in s
            .website_policies
            .iter()
            .filter(|p| p.bot == s.active_bot_id())
        {
            let url = format!("https://{}/", p.host);
            body = body
                .child(detail(
                    &format!(
                        "{} · r{} · {}",
                        p.host,
                        p.revision,
                        if p.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new("Select host")
                        .on_press(move |s: &mut State| {
                            s.website_policy_review = None;
                            s.website_policy_input.replace_text(&url);
                        })
                        .build(k)
                        .key(format!("website-host-select-{}", p.host)),
                );
        }
        if let Some((chat, p, _)) = &s.website_policy_review {
            if *chat == s.current().id
                && p.bot == s.active_bot_id()
                && s.website_policy_input.text == format!("https://{}/", p.host)
            {
                body=body.child(detail(&format!("{} exact host {} for registered launch/retrieval. Both transitions invalidate matching queued decisions. No new permission or remote stop.",if p.blocked{"Restore eligibility for"}else{"Restrict"},p.host),k))
                    .child(Button::new("Confirm reviewed host change").variant(ButtonVariant::Submit).on_press(State::save_website_policy).build(k).key("website-host-confirm"))
                    .child(Button::new("Discard host review").on_press(|s:&mut State|s.website_policy_review=None).build(k));
            }
        }
        body=body.child(detail("Registered desktop launcher restrictions — selected agent, exact allowlisted launcher. Does not restrict OS access, direct UI actions or already running applications.",k));
        if s.launcher_policies.is_empty() {
            body = body.child(detail("Launcher restriction inventory unavailable.", k));
        }
        for p in s
            .launcher_policies
            .iter()
            .filter(|p| p.bot == s.active_bot_id())
        {
            let snap = p.clone();
            body = body
                .child(detail(
                    &format!(
                        "{} · r{} · {}",
                        p.launcher,
                        p.revision,
                        if p.blocked {
                            "Restricted"
                        } else {
                            "No added restriction"
                        }
                    ),
                    k,
                ))
                .child(
                    Button::new("Review launcher restriction")
                        .on_press(move |s: &mut State| s.review_launcher_policy(&snap))
                        .build(k)
                        .key(format!("launcher-policy-{}", p.launcher)),
                );
        }
        if let Some((chat, p, _)) = &s.launcher_policy_review {
            if *chat == s.current().id && p.bot == s.active_bot_id() {
                body=body.child(detail(&format!("{} {} for registered app launch. Both transitions invalidate matching queued decisions. No new permission or OS launch.",if p.blocked{"Restore eligibility for"}else{"Restrict"},p.launcher),k))
                    .child(Button::new("Confirm reviewed launcher change").variant(ButtonVariant::Submit).on_press(State::save_launcher_policy).build(k).key("launcher-policy-confirm"))
                    .child(Button::new("Discard launcher review").on_press(|s:&mut State|s.launcher_policy_review=None).build(k));
            }
        }
        if let Some(note) = &s.connector_policy_notice {
            body = body.child(detail(note, k));
        }
    }
    // A configured provider is not proof of a verified external connection.
    if s.connector_connected {
        body=body.child(detail("Local registered grant history for the selected agent. Registration and historical receipts do not prove current provider connectivity. AI inference is separate.",k));
        let inventory = s.store.as_ref().and_then(|store| {
            store
                .connector_grants(s.active_bot_id())
                .ok()
                .and_then(|grants| {
                    grants
                        .iter()
                        .map(|g| {
                            crate::connector_backend::inventory(
                                store.connection(),
                                s.active_bot_id(),
                                g,
                            )
                        })
                        .collect::<rusqlite::Result<Vec<_>>>()
                        .ok()
                })
        });
        if let Some(rows) = inventory {
            if rows.is_empty() {
                body = body.child(detail("No registered grants for this agent.", k));
            }
            for v in rows.iter().filter(|v| {
                query.is_empty()
                    || format!("{} {}", v.provider, v.scope)
                        .to_lowercase()
                        .contains(&query)
            }) {
                let id = v.grant.id;
                let snap = v.clone();
                body = body
                    .child(
                        text(format!(
                            "{} · grant #{} r{}",
                            v.provider, id, v.grant.revision
                        ))
                        .font(k.ty.ui_medium),
                    )
                    .child(detail(
                        &format!(
                            "{} · scope: {} · {}",
                            if !v.grant.active {
                                "Locally revoked"
                            } else if v.blocked {
                                "Local reads restricted"
                            } else {
                                "Registered; not verified live"
                            },
                            if v.scope.is_empty() {
                                "No OAuth scopes"
                            } else {
                                &v.scope
                            },
                            v.refresh.label()
                        ),
                        k,
                    ))
                    .child(detail(
                        &format!(
                            "{} queued · {} running · {} completed · {} unknown historical reads",
                            v.queued, v.running, v.completed, v.unknown
                        ),
                        k,
                    ));
                if v.provider == "github" {
                    let preview = s.store.as_ref().and_then(|db| {
                        crate::github_public::connector::account_review(
                            db.connection(),
                            s.active_bot_id(),
                            &v.grant,
                            crate::github_public::connector::Action::AccountIdentity,
                        )
                        .ok()
                    });
                    body=body.child(detail(&match preview{Some(r)=>format!("Available identity review shape: {} {} · {}. No native transient OAuth session is connected; this is not an executable approval.",r.method,r.destination,r.disclosure),None=>"GitHub account identity review unavailable or locally restricted.".into()},k));
                }
                let grant = v.grant.clone();
                body = body.child(
                    Button::new("Inspect local read history")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.inspect_connector_history(&grant))
                        .build(k)
                        .key(format!("grant-history-{id}")),
                );
                if s.connector_history_scope
                    .as_ref()
                    .is_some_and(|(chat, g)| *chat == s.current().id && *g == v.grant)
                {
                    body=body.child(detail("Agent-wide local history; only latest 32 validated rows. Historical review/status and receipt shape, not current connectivity. No credentials, account identity or raw responses.",k));
                    match s.store.as_ref().map(|store| {
                        store.connector_read_history(
                            s.active_bot_id(),
                            s.current().id,
                            &v.grant,
                            crate::runs::unix_now(),
                        )
                    }) {
                        Some(Ok(h)) => {
                            body = body.child(detail(
                                &format!("{} recorded reads; {} shown", h.total, h.rows.len()),
                                k,
                            ));
                            for r in h.rows {
                                body = body.child(detail(
                                    &format!(
                                        "Read #{} · grant r{} · {} · {} · {}{} · deadline {}",
                                        r.id,
                                        r.revision,
                                        r.capability,
                                        r.status,
                                        r.outcome,
                                        r.page
                                            .map(|(n, more)| format!(
                                                " · {n} projected rows; more={more}"
                                            ))
                                            .unwrap_or_default(),
                                        r.deadline
                                            .map(|v| format!("UTC epoch {v}"))
                                            .unwrap_or_else(|| "not recorded".into())
                                    ),
                                    k,
                                ));
                            }
                        }
                        _ => {
                            body = body.child(detail(
                                "Read history unavailable; scope or evidence inconsistent.",
                                k,
                            ))
                        }
                    }
                    body = body.child(
                        Button::new("Close read history")
                            .on_press(|s: &mut State| s.connector_history_scope = None)
                            .build(k),
                    );
                }
                if v.grant.active {
                    body = body.child(
                        Button::new(if v.blocked {
                            "Review restoring read eligibility"
                        } else {
                            "Review blocking grant reads"
                        })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut State| s.review_connector_read_restriction(&snap))
                        .build(k)
                        .key(format!("grant-read-policy-{id}")),
                    );
                    if s.connector_read_policy_review
                        .as_ref()
                        .is_some_and(|(chat, r, _)| *chat == s.current().id && r == v)
                    {
                        body=body.child(detail("Both transitions invalidate old read reviews and hold dispatched outcomes unknown. No scope change, token deletion or remote revocation. Restoration never restores approval or clears refresh quarantine.",k))
                            .child(Button::new("Apply reviewed read restriction").variant(ButtonVariant::Submit).on_press(State::confirm_connector_read_restriction).build(k).key("grant-read-policy-confirm"))
                            .child(Button::new("Discard grant review").on_press(|s:&mut State|s.connector_read_policy_review=None).build(k));
                    }
                }
            }
        } else {
            body = body.child(detail(
                "Grant inventory unavailable; no connection claim.",
                k,
            ));
        }
    } else {
        if query.is_empty() || "github public repository metadata".contains(&query) {
            body=body.child(col().w_full().gap(7.).padding(12.).radius(14.).fill(k.c.layer_01)
                .child(text("GitHub public repositories").font(k.ty.ui_medium))
                .child(detail("Exact GET public repository metadata via existing reviewed HTTPS retrieval. No ref selection, account login, private access or write permission.",k))
                .child(TextInput::new(&s.github_repo).label("Public owner/repository").width(None).on_edit(|s:&mut State|&mut s.github_repo).height(crate::theme::TOUCH_TARGET).build(k).key("github-public-repo").h(crate::theme::TOUCH_TARGET))
                .child(Button::new("Prepare public repository review").variant(ButtonVariant::Outline).disabled(!s.live_allowed()||s.github_repo.text.trim().split_once('/').and_then(|(owner,repo)|crate::github_public::connector::repository_review(owner,repo,None,crate::github_public::connector::Action::RepositoryMetadata).ok()).is_none()).on_press(|s:&mut State|{let command=format!("/github repo {}",s.github_repo.text.trim());s.prepare_tool(&command);}).build(k).key("github-public-prepare")));
        }
        if query.is_empty() || "google drive sheets synthetic fixture".contains(&query) {
            body=body.child(text("Drive / Sheets — synthetic fixture import only").font(k.ty.ui_medium))
                .child(detail("No Google connection. Enter a synthetic document or table envelope; review and save locally to Spaces.",k))
                .child(Button::new("Prepare synthetic fixture import").disabled(!s.live_allowed()).on_press(State::begin_drive_sheet_fixture).build(k).key("fixture-import-begin"));
            if s.drive_sheet_fixture.open {
                body=body.child(detail("Required fixture_id starts synthetic-, positive revision, payload kind drive_document with title/paragraphs, or sheets_table with title/columns/rows (strings only). No formulas or remote fields.",k))
                    .child(TextInput::new(&s.drive_sheet_fixture.input).label("Synthetic fixture JSON").width(None).height(140.).on_edit(|s:&mut State|&mut s.drive_sheet_fixture.input).build(k).key("fixture-import-input"))
                    .child(Button::new("Review exact local import").on_press(State::review_drive_sheet_fixture).build(k).key("fixture-import-review"));
                if let Some((r, _)) = &s.drive_sheet_fixture.review {
                    body=body.child(detail(&format!("Synthetic fixture {} r{} · source SHA-256 {} · no remote read. Exact reviewed projection:",r.fixture,r.revision,r.digest),k));
                    match &r.projected {
                        crate::drive_sheet_fixture::Projection::Doc(d) => {
                            body = body.child(detail(&d.encode(), k))
                        }
                        crate::drive_sheet_fixture::Projection::Table(t, d) => {
                            body = body.child(detail(
                                &format!("{}\n{}", t, crate::table_store::encode(d)),
                                k,
                            ))
                        }
                    }
                    body = body.child(
                        Button::new("Confirm synthetic import")
                            .variant(ButtonVariant::Submit)
                            .on_press(State::save_drive_sheet_fixture)
                            .build(k)
                            .key("fixture-import-save"),
                    );
                }
                body = body.child(
                    Button::new("Discard fixture")
                        .on_press(|s: &mut State| s.drive_sheet_fixture.clear_draft())
                        .build(k),
                );
            }
        }
        body = body.child(detail("AI provider", k));
        if query.is_empty() || "chatgpt openai ai provider".contains(&query) {
            body = body.child(
                col()
                    .padding(14.)
                    .gap(8.)
                    .radius(16.)
                    .fill(k.c.layer_01)
                    .child(
                        text("ChatGPT / compatible API")
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(detail(s.provider.label(), k))
                    .child(
                        Button::new("Provider settings")
                            .on_press(|s: &mut State| {
                                s.open_settings();
                                s.open_provider_settings();
                            })
                            .build(k)
                            .key("connector-provider")
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            );
        }
        let mut any_connector_match = false;
        for (category, services) in [
            (
                "Productivity",
                &[
                    ("Gmail", "Email reading and drafting"),
                    ("Google Calendar", "Calendar events"),
                    ("Google Drive", "Files and documents"),
                    ("GitHub", "Repository workflows"),
                    ("Obsidian", "Local knowledge vault"),
                ][..],
            ),
            (
                "Computer and web",
                &[
                    ("MCP", "Tool discovery and invocation"),
                    ("Browser", "Web actions"),
                    ("Computer", "Desktop sessions"),
                ][..],
            ),
            (
                "Communication",
                &[
                    ("Messaging", "Messaging channels"),
                    ("Voice", "Voice calls and assistant audio"),
                ][..],
            ),
        ] {
            let matches = services
                .iter()
                .filter(|(name, description)| {
                    format!("{name} {description} {category}")
                        .to_lowercase()
                        .contains(&query)
                })
                .collect::<Vec<_>>();
            if matches.is_empty() {
                continue;
            }
            any_connector_match = true;
            body = body.child(detail(category, k));
            for (name, description) in matches {
                if *name == "MCP" {
                    body=body.child(col().w_full().gap(6.).padding(14.).radius(14.).fill(k.c.layer_01)
                        .child(text("Local MCP").font(k.ty.ui_medium).color(k.c.text_base))
                        .child(detail("Available · explicit trusted loopback server · each call requires approval",k))
                        .child(Button::new("Prepare discovery").disabled(!s.live_allowed()||s.connector_policy.is_none_or(|p|p.blocked||p.bot!=s.active_bot_id())).on_press(|s:&mut State|s.prepare_tool("/mcp-list http://127.0.0.1:8765/mcp")).build(k).key("connector-mcp-discover")));
                    continue;
                }
                body = body.child(
                    row()
                        .w_full()
                        .gap(10.)
                        .padding(14.)
                        .radius(14.)
                        .fill(k.c.layer_01)
                        .center_y()
                        .child(
                            col()
                                .grow(1.)
                                .min_w(0.)
                                .gap(4.)
                                .child(text(*name).font(k.ty.ui_medium).color(k.c.text_base))
                                .child(detail(description, k)),
                        )
                        .child(text("Not available").font(k.ty.small).color(k.c.text_muted)),
                );
            }
        }
        if !any_connector_match {
            body = body.child(
                col()
                    .key("connectors-empty")
                    .w_full()
                    .gap(8.)
                    .padding(22.)
                    .radius(16.)
                    .fill(k.c.layer_01)
                    .items_center()
                    .child(
                        text("No matching connectors.")
                            .role("status")
                            .font(k.ty.small)
                            .color(k.c.text_muted)
                            .wrap(),
                    )
                    .child(
                        Button::new("Clear search")
                            .variant(ButtonVariant::Outline)
                            .press_on_return(true)
                            .on_press(|s: &mut State| s.connector_query = Default::default())
                            .build(k)
                            .key("connectors-clear-search")
                            .h(crate::theme::TOUCH_TARGET),
                    ),
            );
        }
        body=body.child(detail("Local MCP discovery is available for trusted servers. Other listed categories are planned adapters; no access is granted from this screen.",k));
    }
    frame("connectors-page", body, k)
}

#[cfg(test)]
mod tests {
    use super::{
        CONNECTOR_CATEGORIES, FEATURED_CONNECTORS, library_empty_copy, library_media_empty_copy,
    };

    #[test]
    fn empty_copy_priority_is_workspace_then_search_then_media() {
        assert!(library_empty_copy(false, "x", true).contains("saved workspace"));
        assert_eq!(library_empty_copy(true, "x", false), "No matching files.");
        assert!(library_empty_copy(true, "", true).contains("No images yet"));
        assert!(library_empty_copy(true, "", false).contains("No files yet"));
    }

    #[test]
    fn featured_and_categories_cover_connector_gaps() {
        assert_eq!(FEATURED_CONNECTORS.len(), 4);
        assert!(FEATURED_CONNECTORS.iter().all(|(_, t)| !t.is_empty()));
        assert!(CONNECTOR_CATEGORIES.contains(&"Productivity"));
        assert!(library_media_empty_copy("podcasts").contains("No podcasts"));
        assert!(library_media_empty_copy("videos").contains("No videos"));
    }
}
