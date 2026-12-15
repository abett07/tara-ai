use rune::{Cx, El, el, row};

use crate::{
    app::{MobilePane, State},
    theme::ShellLayout,
    ui,
};

pub fn view(state: &State, cx: &mut Cx<State>) -> El {
    state.set_reduced_motion(cx.is_reduced_motion());
    let kit = state.appearance.kit(cx.system_dark());
    let layout = ShellLayout::for_width(cx.window_size().0);
    if state.startup_recovery.is_some() {
        return rune::col().w_full().h_full().fill(kit.c.page).items_center().justify_center().padding(24.).gap(12.)
            .child(rune::text("Opening saved workspace").font(kit.ty.ui_medium).color(kit.c.text_base))
            .child(rune::text("Local storage is unavailable. Retrying automatically. Your saved data is not being replaced.").font(kit.ty.body).color(kit.c.text_base).wrap());
    }

    let body = if layout.handheld {
        let content = if let Some(section) = state
            .section
            .filter(|s| *s != crate::workspace::Section::Search)
        {
            section_page(
                state,
                kit,
                section,
                layout.handheld,
                cx.window_size().0 >= 1400.,
            )
        } else {
            match state.mobile_pane {
                MobilePane::Chat => ui::chat::chat(state, kit, &layout),
                MobilePane::History => rune::el()
                    .w_full()
                    .grow(1.0)
                    .min_h(0.0)
                    .child(rune::el().w_full().h_full().fill(kit.c.page).a11y_hidden())
                    .child(
                        rune::el()
                            .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                            .fill(rune::Color::BLACK.alpha(0.35))
                            .key("history-scrim")
                            .label("Dismiss history")
                            .on_press(|s: &mut State, tx: &mut rune::Tx| {
                                s.dismiss_mobile_history(tx);
                            }),
                    )
                    .child(
                        ui::sidebar::sidebar(state, kit, &layout)
                            .w_frac(0.82)
                            .h_full()
                            .pin(Some(0.0), Some(0.0), None, Some(0.0))
                            .fill(kit.c.layer_01)
                            .shadow(4.0, 20.0, kit.c.border_base),
                    ),
                MobilePane::Activity => ui::activity::panel(state, kit, &layout),
            }
        };
        let drawer = state.mobile_pane == MobilePane::History && state.section.is_none();
        let shell = rune::col()
            .key("stillroom")
            .w_full()
            .h_full()
            .fill(kit.c.page)
            .child(content);
        if drawer {
            shell
        } else {
            shell
                .child(crate::widgets::horizontal_rule(kit))
                .child(ui::sidebar::rail(state, kit, &layout))
        }
    } else {
        let rule = || el().w(1.0).h_full().fill(kit.c.border_base).a11y_hidden();
        let shell = row()
            .key("stillroom")
            .w_full()
            .h_full()
            .fill(kit.c.page)
            .child(ui::sidebar::rail(state, kit, &layout))
            .child(rule());
        let shell = if state.show_history
            && (state.section.is_none() || state.section == Some(crate::workspace::Section::Search))
        {
            shell
                .child(ui::sidebar::sidebar(state, kit, &layout))
                .child(rule())
        } else {
            shell
        }
        .child(
            if let Some(section) = state
                .section
                .filter(|s| *s != crate::workspace::Section::Search)
            {
                if section == crate::workspace::Section::Library
                    && state.library_split
                    && cx.window_size().0 >= 1400.
                {
                    if state.library_split_swapped {
                        row()
                            .grow(1.)
                            .min_w(0.)
                            .h_full()
                            .child(ui::library::page(state, kit, true).w(state.library_split_width.clamp(380., 760.)).min_w(0.))
                            .child(rule())
                            .child(
                                ui::chat::chat(state, kit, &ShellLayout::for_width(1024.))
                                    .grow(1.)
                                    .min_w(0.),
                            )
                    } else {
                        row()
                            .grow(1.)
                            .min_w(0.)
                            .h_full()
                            .child(
                                ui::chat::chat(state, kit, &ShellLayout::for_width(1024.))
                                    .grow(1.)
                                    .min_w(0.),
                            )
                            .child(rule())
                            .child(ui::library::page(state, kit, true).w(state.library_split_width.clamp(380., 760.)).min_w(0.))
                    }
                } else {
                    section_page(
                        state,
                        kit,
                        section,
                        layout.handheld,
                        cx.window_size().0 >= 1400.,
                    )
                }
            } else {
                ui::chat::chat(state, kit, &layout)
            },
        );
        if state.show_activity
            && (state.section.is_none() || state.section == Some(crate::workspace::Section::Search))
        {
            shell
                .child(rule())
                .child(ui::activity::panel(state, kit, &layout))
        } else {
            shell
        }
    };
    let body = if state.section == Some(crate::workspace::Section::Search) {
        let width = (cx.window_size().0 - 32.0).min(580.0);
        let height = (cx.window_size().1 - 100.0).min(570.0);
        let left = if layout.handheld { 16.0 } else { 84.0 };
        rune::el()
            .w_full()
            .h_full()
            .child(body)
            .child(
                rune::el()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .fill(rune::Color::BLACK.alpha(0.28))
                    .key("search-scrim")
                    .label("Dismiss search")
                    .on_press(State::show_chat),
            )
            .child(
                ui::workspace::page(state, kit, crate::workspace::Section::Search)
                    .w(width)
                    .h(height)
                    .radius(22.0)
                    .fill(kit.c.bg_base)
                    .shadow(6.0, 22.0, kit.c.border_base)
                    .absolute(left, 70.0),
            )
    } else {
        body
    };
    let body = if state.dialog == crate::app::Dialog::AppMenu {
        let panel = ui::dialogs::app_menu(state, kit).w(226.0);
        rune::el()
            .w_full()
            .h_full()
            .child(body)
            .child(
                rune::el()
                    .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .key("app-menu-scrim")
                    .label("Dismiss menu")
                    .on_press(State::close_dialog),
            )
            .child(if layout.handheld {
                panel.pin(None, None, Some(12.0), Some(58.0))
            } else {
                panel.pin(Some(76.0), None, None, Some(18.0))
            })
    } else {
        body
    };
    ui::dialogs::overlays(body, state, kit, cx.window_size().0)
        .on_window_focus(|s: &mut State, focused, _tx| s.set_window_focused(focused))
}

fn section_page(
    state: &State,
    kit: &rune_kit::Kit,
    section: crate::workspace::Section,
    handheld: bool,
    wide: bool,
) -> El {
    use crate::workspace::Section;
    match section {
        Section::Feed => ui::product::feed(state, kit),
        Section::Ideas => ui::product::ideas(state, kit),
        Section::Goals => ui::product::goals(state, kit),
        Section::Spaces => ui::product::spaces(state, kit, handheld),
        Section::Artifact => ui::product::artifact(state, kit, handheld),
        Section::Library => ui::library::page(state, kit, wide),
        Section::Connectors => ui::library::connectors(state, kit),
        _ => ui::workspace::page(state, kit, section),
    }
}

#[cfg(test)]
#[inline(never)]
fn boxed_test_runtime(
    state: State,
    render: fn(&State, &mut Cx<State>) -> El,
    size: (f32, f32),
    env: rune::Env,
) -> Box<rune::Runtime<State>> {
    Box::new(rune::Runtime::new(state, render, size, env))
}

#[cfg(test)]
mod tests {
    use rune::{Env, Key, KeyEvent, Mods, Runtime};

    use super::{State, view};
    use crate::{services::Role, theme::Appearance};
    #[test]
    fn avatar_host_reduced_motion_reaches_application_view() {
        let mut rt =
            super::boxed_test_runtime(State::default(), view, (1440., 900.), Env::default());
        rt.frame(0.0);
        assert!(!rt.state.reduced_motion.get());
        rt.set_system_reduced_motion(true);
        rt.frame(0.1);
        assert!(rt.state.reduced_motion.get());
        rt.set_system_reduced_motion(false);
        rt.frame(0.2);
        assert!(!rt.state.reduced_motion.get());
    }

    fn click(runtime: &mut Runtime<State>, key: &str) {
        let (x, y) = runtime.find(key).unwrap_or_else(|| panic!("missing {key}"));
        runtime.pointer_move(x, y);
        runtime.frame(1.0 / 60.0);
        runtime.pointer_down(x, y);
        runtime.pointer_up(x, y);
        runtime.frame(1.0 / 60.0);
    }

    fn key(runtime: &mut Runtime<State>, key: Key) {
        runtime.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        runtime.frame(0.0);
    }

    #[test]
    fn frontend_wide_library_split_preserves_draft_and_narrow_hides_toggle() {
        use crate::workspace::Section;
        use rune::accesskit::Action;
        let mut s = State::default();
        s.conversations[s.active]
            .draft
            .replace_text("Synthetic unsent draft");
        let id = s.current().id;
        s.open_section(Section::Library);
        let mut r = super::boxed_test_runtime(s, view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("library-search").is_some());
        assert!(r.find("message-input").is_none());
        assert!(r.accessibility_action("library-split-toggle", Action::Click, None));
        r.frame(0.);
        assert!(r.find("message-input").is_some());
        assert!(r.find("library-search").is_some());
        assert_eq!(r.state.current().id, id);
        assert_eq!(r.state.current().draft.text, "Synthetic unsent draft");
        assert!(r.accessibility_action("library-split-toggle", Action::Click, None));
        r.frame(0.);
        assert!(r.find("message-input").is_none());
        assert_eq!(r.state.current().draft.text, "Synthetic unsent draft");
        drop(r);
        let mut s = State::default();
        s.open_section(Section::Library);
        let mut r = super::boxed_test_runtime(s, view, (390., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("library-split-toggle").is_none());
    }
    #[test]
    fn parity100_b_reference_surfaces() {
        use crate::workspace::Section;
        use rune::accesskit::Action;
        // F07 identity: VIBE + Edit + SOUL/MEMORY cards
        let mut s = State::default();
        s.show_activity = true;
        s.activity_tab = 2;
        let mut r = super::boxed_test_runtime(s, view, (1440., 1200.), Env::new(false, 1.));
        r.frame(0.);
        for key in ["identity-vibe", "identity-edit", "identity-soul-card", "identity-memory-card", "identity-soul", "identity-memory"] {
            assert!(r.find(key).is_some(), "missing {key}");
        }
        drop(r);
        // F06 soul toolbar inserts markdown into instructions draft
        let mut s = State::default();
        s.open_soul();
        let mut r = super::boxed_test_runtime(s, view, (390., 1600.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("soul-toolbar").is_some());
        assert!(r.accessibility_action("soul-tool-bullet", Action::Click, None));
        r.frame(0.);
        assert!(r.state.intelligence.fields[6].text.contains("- Item"));
        drop(r);
        // F09 mail onboarding Continue routes to Connectors
        let mut s = State::default();
        s.dialog = crate::app::Dialog::EmailPreview;
        let mut r = super::boxed_test_runtime(s, view, (390., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.accessibility_action("email-open-connectors", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.section, Some(Section::Connectors));
        drop(r);
        // F12 feed liked filter empty state (demo feed)
        let mut s = State::default();
        s.open_section(Section::Feed);
        s.feed_liked_only = true;
        let mut r = super::boxed_test_runtime(s, view, (1440., 1200.), Env::new(false, 1.));
        r.frame(0.);
        if r.state.is_demo() {
            assert!(r.find("feed-liked-only").is_some());
            assert!(r.find("feed-liked-empty").is_some());
            assert!(r.find("feed-prompt-help").is_some());
        }
        drop(r);
        // F16/F17 library media images heading + podcast create honest notice
        let mut s = State::default();
        s.open_section(Section::Library);
        s.library_media = true;
        let mut r = super::boxed_test_runtime(s, view, (1440., 1600.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("library-images-count").is_some());
        assert!(r.accessibility_action("library-podcasts-create", Action::Click, None));
        r.frame(0.);
        assert!(r.state.library_error.as_deref().is_some_and(|e| e.contains("not available yet")));
        drop(r);
        // F18 split swap toggle
        let mut s = State::default();
        s.open_section(Section::Library);
        s.library_split = true;
        let mut r = super::boxed_test_runtime(s, view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.accessibility_action("library-split-swap", Action::Click, None));
        r.frame(0.);
        assert!(r.state.library_split_swapped);
        assert!(r.find("message-input").is_some());
        assert!(r.find("library-search").is_some());
    }
    #[test]
    fn frontend_split_resize_mic_and_browser_toggles_fail_closed() {
        use crate::workspace::Section;
        use rune::accesskit::Action;
        let mut s = State::default();
        s.open_section(Section::Library);
        s.library_split = true;
        let mut r = super::boxed_test_runtime(s, view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("library-split-resize").is_some());
        assert!(r.accessibility_action("library-split-wider", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.library_split_width, 580.);
        assert!(r.accessibility_action("library-split-narrower", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.library_split_width, 540.);
        r.state.library_split_width = 760.;
        r.invalidate();
        r.frame(0.);
        assert!(r.accessibility_action("library-split-reset", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.library_split_width, 540.);
        drop(r);
        let mut s = State::default();
        s.dialog = crate::app::Dialog::VoicePreview;
        let mut r = super::boxed_test_runtime(s, view, (390., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("mic-status").is_some());
        assert!(r.accessibility_action("mic-check", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.mic_capture_state, 1);
        assert!(r.accessibility_action("mic-permission-info", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.mic_capture_state, 2);
        assert!(r.accessibility_action("mic-reset", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.mic_capture_state, 0);
        drop(r);
        let mut s = State::default();
        s.dialog = crate::app::Dialog::BotComputer;
        let mut r = super::boxed_test_runtime(s, view, (1440., 2400.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("browser-site-empty").is_some());
        assert!(r.accessibility_action("browser-toggle-read", Action::Click, None));
        r.frame(0.);
        assert!(r.state.browser_perm_notice.as_deref().unwrap_or_default().contains("nothing was granted"));
        assert!(r.find("browser-perm-notice").is_some());
    }
    #[test]
    fn sr138_native_pitch_create_edit_reopen_and_reviewed_export() {
        use rune::accesskit::Action;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        use crate::{
            reviewed_file_export::GeneratedSource, storage::Store, structured_store::Content,
            workspace::Section,
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr138-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        state.space_filter = 1;
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "pitch-brief-new");
        r.state.pitch_input.replace_text(r#"{"title":"Synthetic pitch","summary":["Supplied summary"],"problem":["Fixture problem"],"solution":["Fixture solution"],"audience":["Fixture audience"],"business_model":["Fixture model"],"evidence":["Fixture evidence"],"go_to_market":["Fixture route"],"ask":["Fixture ask"]}"#);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "pitch-brief-create");
        let Content::Presentation(original) =
            Content::parse(&r.state.structured_input.text).unwrap()
        else {
            panic!()
        };
        assert_eq!(original.slides.len(), 8);
        assert!(r.state.structured_artifacts.is_empty());
        activate(&mut r, "slide-add");
        activate(&mut r, "slide-edit-9");
        r.state.slide_title.replace_text("Edited appendix");
        r.state.slide_bullets.replace_text("Evidence  with  spaces");
        r.state.slide_notes.replace_text("First\nSecond");
        r.invalidate();
        r.frame(0.);
        assert!(r.state.slide_edit.is_some());
        activate(&mut r, "slide-apply");
        assert!(r.state.slide_edit.is_none(), "{:?}", r.state.table_notice);
        activate(&mut r, "slide-up-9");
        let Content::Presentation(moved) = Content::parse(&r.state.structured_input.text).unwrap()
        else {
            panic!()
        };
        assert_eq!(moved.slides[7].id, 9, "{:?}", r.state.table_notice);
        activate(&mut r, "slide-add");
        activate(&mut r, "slide-delete-10");
        let Content::Presentation(edited) = Content::parse(&r.state.structured_input.text).unwrap()
        else {
            panic!()
        };
        assert_eq!(
            edited.slides.iter().map(|x| x.id).collect::<Vec<_>>(),
            [1, 2, 3, 4, 5, 6, 7, 9, 8]
        );
        assert_eq!(edited.slides[7].title, "Edited appendix");
        // A change to a different slide invalidates the full-deck snapshot.
        r.state.begin_slide_edit(0, &edited);
        let mut changed = edited.clone();
        changed.slides[1].title = "Other change".into();
        r.state
            .structured_input
            .replace_text(&Content::Presentation(changed.clone()).encode());
        r.state.slide_title.replace_text("Stale change");
        r.state.apply_slide_edit();
        assert_eq!(
            Content::parse(&r.state.structured_input.text).unwrap(),
            Content::Presentation(changed)
        );
        r.state.slide_edit = None;
        r.state
            .structured_input
            .replace_text(&Content::Presentation(edited.clone()).encode());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "structured-save");
        let first = r.state.structured_artifacts[0].clone();
        assert_eq!(first.content, Content::Presentation(edited));
        assert!(r.state.runs.is_empty());
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        state.space_filter = 1;
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.invalidate();
        r.frame(0.);
        assert_eq!(r.state.structured_artifacts[0], first);
        activate(&mut r, &format!("structured-open-{}", first.id));
        activate(&mut r, "slide-edit-9");
        r.state.slide_title.replace_text("Reopened appendix");
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "slide-apply");
        assert!(r.state.slide_edit.is_none(), "{:?}", r.state.table_notice);
        activate(&mut r, "structured-save");
        let saved = r.state.structured_artifacts[0].clone();
        assert_eq!(saved.revision, 2);
        let mut foreign = saved.clone();
        foreign.bot += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Structured(foreign), "odp")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Structured(first), "odp")
                .is_none()
        );
        for format in ["odp", "pptx"] {
            assert!(
                r.find(&format!("structured-export-{}-{format}", saved.id))
                    .is_some()
            );
            let token = r
                .state
                .begin_generated_export(GeneratedSource::Structured(saved.clone()), format)
                .unwrap();
            let dest = dir.join(format!("native-sr138.{format}"));
            r.state.review_generated_destination(&token, &dest);
            assert!(
                r.state.table_notice.is_none(),
                "export destination: {:?}",
                r.state.table_notice
            );
            r.invalidate();
            r.frame(0.);
            assert!(
                r.find("spaces-export-confirm").is_some(),
                "native review control missing; {:?}",
                r.state.table_notice
            );
            activate(&mut r, "spaces-export-confirm");
            assert!(dest.is_file(), "{:?}", r.state.table_notice);
            if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                std::fs::copy(
                    &dest,
                    std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
                )
                .unwrap();
            }
        }
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::write(
                std::path::PathBuf::from(e).join("native-sr138.json"),
                saved.content.encode(),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr151_native_calculator_edit_reopen_and_reviewed_export() {
        use crate::{
            reviewed_file_export::GeneratedSource, storage::Store, table_store, workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr151-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, "table-create");
        r.state.table_title.replace_text("Synthetic calculator");
        r.state
            .table_data
            .replace_text(r#"{"columns":["Input","Triple","Total"],"rows":[["2","",""]]}"#);
        let raw = r#"[{"cell":"B1","expression":"A1*3"},{"cell":"C1","expression":"B1+A1"}]"#;
        r.state.formula_input.replace_text(raw);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "formula-preview");
        let stale = r.state.calculator_review.as_ref().unwrap().1.clone();
        activate(&mut r, "formula-preview");
        let token = r.state.calculator_review.as_ref().unwrap().1.clone();
        assert_ne!(stale, token);
        r.state.confirm_formula_batch(&stale);
        assert_eq!(r.state.calculator_review.as_ref().unwrap().1, token);
        activate(&mut r, "formula-apply");
        assert_eq!(
            table_store::parse(&r.state.table_data.text).unwrap().rows[0],
            ["2", "6", "8"]
        );
        activate(&mut r, "table-save");
        assert_eq!(r.state.tables.len(), 1, "{:?}", r.state.table_notice);
        let first = r.state.tables[0].clone();
        assert_eq!(first.formulas.as_deref(), Some(raw));
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.tables[0], first);
        activate(&mut r, &format!("table-open-{}", first.id));
        activate(&mut r, "calculator-input-A1");
        r.state.calculator_value.replace_text("4");
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "calculator-input-apply");
        assert_eq!(
            table_store::parse(&r.state.table_data.text).unwrap().rows[0],
            ["4", "6", "8"]
        );
        activate(&mut r, "table-save");
        assert!(
            r.state.table_edit.is_some(),
            "unreviewed outputs must not persist"
        );
        activate(&mut r, "formula-preview");
        activate(&mut r, "formula-apply");
        assert_eq!(
            table_store::parse(&r.state.table_data.text).unwrap().rows[0],
            ["4", "12", "16"]
        );
        activate(&mut r, "table-save");
        let saved = r.state.tables[0].clone();
        assert_eq!(saved.revision, 2);
        assert_eq!(saved.data.rows[0], ["4", "12", "16"]);
        let mut foreign = saved.clone();
        foreign.bot += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Table(foreign), "csv")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Table(first), "csv")
                .is_none()
        );
        for format in ["csv", "xlsx"] {
            let token = r
                .state
                .begin_generated_export(GeneratedSource::Table(saved.clone()), format)
                .unwrap();
            let dest = dir.join(format!("native-sr151.{format}"));
            r.state.review_generated_destination(&token, &dest);
            assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
            r.invalidate();
            r.frame(0.);
            activate(&mut r, "spaces-export-confirm");
            assert!(dest.is_file(), "{:?}", r.state.table_notice);
            if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                std::fs::copy(
                    &dest,
                    std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
                )
                .unwrap();
            }
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr203_native_grocery_create_cart_edit_reopen_and_export() {
        use crate::{
            document_block_model::{BlockKind, Document, DocumentBlock},
            reviewed_file_export::GeneratedSource,
            storage::Store,
            structured_store::Content,
            workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr203-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let bot = state.active_bot_id();
        let chat = state.current().id;
        let excerpt = "Rice 2 or 3 bags, USD 300 per bag; supplied test values.";
        let tea = "Tea 1 box, price unknown; supplied test values.";
        let doc = Content::Document(Document {
            title: "Synthetic grocery source".into(),
            blocks: vec![
                DocumentBlock {
                    id: 1,
                    kind: BlockKind::Paragraph,
                    text: excerpt.into(),
                },
                DocumentBlock {
                    id: 2,
                    kind: BlockKind::Paragraph,
                    text: tea.into(),
                },
            ],
        });
        state
            .store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &doc)
            .unwrap();
        state.open_section(Section::Spaces);
        let source = state.structured_artifacts[0].clone();
        let rice = serde_json::json!({"id":"rice","name":"Rice","unit":"bag","quantity":2,"price":{"amount_minor":300,"currency":"USD","unit":"bag"},"sources":[{"source_id":format!("doc-{}:1",source.id),"revision":source.revision,"excerpt":excerpt}]});
        let tea = serde_json::json!({"id":"tea","name":"Tea","unit":"box","quantity":1,"price":null,"sources":[{"source_id":format!("doc-{}:2",source.id),"revision":source.revision,"excerpt":tea}]});
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, "grocery-new");
        r.state.grocery.input.replace_text(&serde_json::json!({"list_id":"groceries","title":"Synthetic groceries","items":[rice.clone(),tea]}).to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "grocery-review");
        activate(&mut r, "grocery-save");
        assert_eq!(
            r.state.grocery.rows.len(),
            1,
            "{:?}",
            r.state.grocery.notice
        );
        let first = r.state.grocery.rows[0].clone();
        assert_eq!(first.record.revision, 1);
        activate(&mut r, "grocery-open-groceries");
        r.state
            .grocery
            .input
            .replace_text(r#"{"operation":"PrepareCart","item_ids":["rice","tea"]}"#);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "grocery-review");
        activate(&mut r, "grocery-save");
        assert_eq!(r.state.grocery.rows[0].record.revision, 2);
        activate(&mut r, "grocery-open-groceries");
        let mut changed = rice.clone();
        changed["quantity"] = serde_json::json!(3);
        r.state
            .grocery
            .input
            .replace_text(&serde_json::json!({"operation":"Replace","item":changed}).to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "grocery-review");
        activate(&mut r, "grocery-save");
        let saved = r.state.grocery.rows[0].clone();
        assert_eq!(saved.record.revision, 3);
        let v: serde_json::Value = serde_json::from_str(&saved.export).unwrap();
        assert_eq!(v["local_draft_cart"], serde_json::json!(["rice", "tea"]));
        assert_eq!(
            v["cart_totals"]["currencies"][0]["known_subtotal_minor"],
            900
        );
        assert_eq!(
            v["cart_totals"]["unknown_price_ids"],
            serde_json::json!(["tea"])
        );
        assert_eq!(v["cart_totals"]["all_lines_known"], false);
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.grocery.rows[0], saved);
        let mut foreign = saved.clone();
        foreign.record.bot += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Grocery(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Grocery(first), "json")
                .is_none()
        );
        let token = r
            .state
            .begin_generated_export(GeneratedSource::Grocery(saved.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr203.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), saved.export);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        // Saved records remain retained but cannot be treated as current when the source changes.
        let Content::Document(mut revised) = doc.clone() else {
            panic!()
        };
        revised.blocks[0].text = "Changed source".into();
        r.state
            .store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&source), &Content::Document(revised))
            .unwrap();
        r.state.refresh_tables();
        assert!(r.state.grocery.rows.is_empty());
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Grocery(saved), "json")
                .is_none()
        );
        assert_eq!(
            r.state
                .store
                .as_ref()
                .unwrap()
                .connection()
                .query_row("SELECT count(*) FROM local_domain_revisions", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            3
        );
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr204_native_recipe_plan_history_reopen_export() {
        use crate::{reviewed_file_export::GeneratedSource, storage::Store, workspace::Section};
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr204-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        #[inline(never)]
        fn open_runtime(db: &std::path::Path) -> Box<Runtime<State>> {
            let mut state = State::from_store(Store::open(db).unwrap()).unwrap();
            state.open_section(Section::Spaces);
            let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
            r.frame(0.);
            r
        }
        let mut r = open_runtime(&db);
        let draft = serde_json::json!({"title":"Synthetic rice recipe","ingredients":[{"name":"Rice","quantity":"1/2","unit":"cup"},{"name":"Water","quantity":null,"unit":"cup"}],"instructions":["Supplied instructions"],"servings":2});
        activate(&mut r, "recipe-plan-new-recipe");
        r.state.recipe_plan.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "recipe-plan-review");
        activate(&mut r, "recipe-plan-save");
        assert_eq!(
            r.state.recipe_plan.rows.len(),
            1,
            "{:?}",
            r.state.recipe_plan.notice
        );
        let recipe1 = r.state.recipe_plan.rows[0].clone();
        let saved1: serde_json::Value = serde_json::from_str(&recipe1.export).unwrap();
        let mut plan = serde_json::json!({"title":"Synthetic week","week_start":"2026-12-14","slots":[{"day":1,"meal":"Dinner","planned":{"recipe":saved1["reference"].clone(),"scale":{"servings":4}}},{"day":2,"meal":"Dinner","planned":null}]});
        activate(&mut r, "recipe-plan-new-meal");
        r.state.recipe_plan.input.replace_text(&plan.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "recipe-plan-review");
        activate(&mut r, "recipe-plan-save");
        assert_eq!(
            r.state.recipe_plan.rows.len(),
            2,
            "{:?}",
            r.state.recipe_plan.notice
        );
        let plan1 = r
            .state
            .recipe_plan
            .rows
            .iter()
            .find(|x| x.record.kind == "meal")
            .unwrap()
            .clone();
        activate(&mut r, "recipe-plan-open-recipe-1");
        let mut revised = draft.clone();
        revised["ingredients"][0]["quantity"] = serde_json::json!("3");
        r.state.recipe_plan.input.replace_text(&revised.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "recipe-plan-review");
        activate(&mut r, "recipe-plan-save");
        assert_eq!(
            r.state
                .recipe_plan
                .rows
                .iter()
                .find(|x| x.record.kind == "recipe")
                .unwrap()
                .record
                .revision,
            2
        );
        assert_eq!(
            r.state
                .recipe_plan
                .rows
                .iter()
                .find(|x| x.record.kind == "meal")
                .unwrap(),
            &plan1
        );
        activate(&mut r, "recipe-plan-open-meal-1");
        plan["slots"][0]["planned"]["scale"] = serde_json::json!({"servings":6});
        r.state.recipe_plan.input.replace_text(&plan.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "recipe-plan-review");
        activate(&mut r, "recipe-plan-save");
        let saved = r
            .state
            .recipe_plan
            .rows
            .iter()
            .find(|x| x.record.kind == "meal")
            .unwrap()
            .clone();
        assert_eq!(saved.record.revision, 2);
        let inspect: serde_json::Value = serde_json::from_str(&saved.inspection).unwrap();
        assert_eq!(
            inspect[0]["scaled"]["ingredients"][0]["scaled_quantity"],
            serde_json::json!({"numerator":3,"denominator":2})
        );
        assert!(inspect[0]["scaled"]["ingredients"][1]["scaled_quantity"].is_null());
        assert!(inspect[1]["recipe"].is_null());
        let recipe2 = r
            .state
            .recipe_plan
            .rows
            .iter()
            .find(|x| x.record.kind == "recipe")
            .unwrap()
            .clone();
        drop(r);
        let mut r = open_runtime(&db);
        assert!(r.state.recipe_plan.rows.contains(&saved));
        assert!(r.state.recipe_plan.rows.contains(&recipe2));
        let mut foreign = saved.clone();
        foreign.record.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::RecipePlan(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::RecipePlan(plan1), "json")
                .is_none()
        );
        for (row, name) in [
            (saved, "native-sr204-plan.json"),
            (recipe2, "native-sr204-recipe.json"),
        ] {
            let token = r
                .state
                .begin_generated_export(GeneratedSource::RecipePlan(row.clone()), "json")
                .unwrap();
            let dest = dir.join(name);
            r.state.review_generated_destination(&token, &dest);
            assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
            r.invalidate();
            r.frame(0.);
            activate(&mut r, "spaces-export-confirm");
            assert_eq!(std::fs::read_to_string(&dest).unwrap(), row.export);
            if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                std::fs::copy(&dest, std::path::PathBuf::from(e).join(name)).unwrap();
            }
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr207_native_private_fitness_goal_plan_record_reopen_export() {
        use crate::{
            context_access::Kind,
            document_block_model::{BlockKind, Document, DocumentBlock},
            fitness_tracker_template::goal_plan::Plan,
            reviewed_file_export::GeneratedSource,
            storage::Store,
            structured_store::Content,
            workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr207-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let bot = state.active_bot_id();
        let chat = state.current().id;
        state
            .store
            .as_mut()
            .unwrap()
            .create_personal(Kind::Goal, "Health", "Synthetic walking goal")
            .unwrap();
        let src_text = r#"{"id":"obs-b","session_id":"walk-b","date":"2026-12-15","actual":{"value":90,"unit":"seconds"}}"#;
        let doc = Content::Document(Document {
            title: "Synthetic observation".into(),
            blocks: vec![DocumentBlock {
                id: 1,
                kind: BlockKind::Paragraph,
                text: src_text.into(),
            }],
        });
        state
            .store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, None, &doc)
            .unwrap();
        let source = state
            .store
            .as_ref()
            .unwrap()
            .structured_artifacts(bot)
            .unwrap()[0]
            .clone();
        state.open_section(Section::Goals);
        let g = state.personal[0].clone();
        let scope = serde_json::json!({"goal_id":g.id,"goal_revision":g.revision,"space_id":null});
        let mut draft = serde_json::json!({"scope":scope.clone(),"metric":"Supplied walking duration","target":{"value":2,"unit":"minutes"},"start":"2026-12-14","end":"2026-12-20","sessions":[{"id":"walk-a","date":"2026-12-14","activity":"Walk","planned":{"value":1,"unit":"minutes"}},{"id":"walk-b","date":"2026-12-15","activity":"Walk","planned":{"value":1,"unit":"minutes"}}],"observations":[]});
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, &format!("fitness-open-{}", g.id));
        r.state.fitness_goal.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "fitness-review");
        activate(&mut r, "fitness-save");
        assert_eq!(
            r.state.fitness_goal.rows.len(),
            1,
            "{:?}",
            r.state.fitness_goal.notice
        );
        let first = r.state.fitness_goal.rows[0].clone();
        assert_eq!(first.value.revision, 1);
        assert_eq!(first.value.plan.progress().unwrap().unrecorded_sessions, 2);
        activate(&mut r, &format!("fitness-open-{}", g.id));
        draft["observations"] = serde_json::json!([{"scope":scope.clone(),"id":"obs-a","session_id":"walk-a","date":"2026-12-14","actual":{"value":0,"unit":"seconds"},"source":null},{"scope":scope.clone(),"id":"obs-b","session_id":"walk-b","date":"2026-12-15","actual":{"value":90,"unit":"seconds"},"source":{"document_id":source.id,"revision":source.revision,"block_id":1,"digest":crate::library::digest(src_text.as_bytes())}}]);
        let mut bad = draft.clone();
        bad["observations"][1]["actual"]["value"] = serde_json::json!(91);
        r.state.fitness_goal.input.replace_text(&bad.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "fitness-review");
        assert!(r.state.fitness_goal.notice.is_some());
        assert_eq!(r.state.fitness_goal.rows[0], first);
        r.state.fitness_goal.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "fitness-review");
        activate(&mut r, "fitness-save");
        let saved = r.state.fitness_goal.rows[0].clone();
        assert_eq!(saved.value.revision, 2);
        let progress = saved.value.plan.progress().unwrap();
        assert_eq!(progress.target, 120);
        assert_eq!(progress.known_actual, 90);
        assert_eq!(progress.complete_actual, Some(90));
        assert_eq!(progress.actual_minus_target, Some(-30));
        assert_eq!(r.state.personal[0], g);
        assert!(g.shared.is_empty());
        assert!(!g.done);
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Goals);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.fitness_goal.rows[0], saved);
        let mut foreign = saved.clone();
        foreign.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Fitness(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Fitness(first), "json")
                .is_none()
        );
        for format in ["json", "csv"] {
            let token = r
                .state
                .begin_generated_export(GeneratedSource::Fitness(saved.clone()), format)
                .unwrap();
            let dest = dir.join(format!("native-sr207.{format}"));
            r.state.review_generated_destination(&token, &dest);
            assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
            r.invalidate();
            r.frame(0.);
            activate(&mut r, "spaces-export-confirm");
            assert_eq!(std::fs::read(&dest).unwrap(), saved.export(format).unwrap());
            if format == "json" {
                assert_eq!(
                    serde_json::from_slice::<Plan>(&std::fs::read(&dest).unwrap()).unwrap(),
                    saved.value.plan
                );
            }
            if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                std::fs::copy(
                    &dest,
                    std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
                )
                .unwrap();
            }
        }
        let Content::Document(mut changed) = doc else {
            panic!()
        };
        changed.blocks[0].text = "Changed source".into();
        r.state
            .store
            .as_mut()
            .unwrap()
            .save_structured(bot, chat, Some(&source), &Content::Document(changed))
            .unwrap();
        r.state.refresh_personal();
        assert!(r.state.fitness_goal.rows.is_empty());
        assert!(!r.state.fitness_goal.blocked.is_empty());
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Fitness(saved), "json")
                .is_none()
        );
        r.state.change_personal(&g, crate::personal::Change::Remove);
        assert_eq!(
            r.state
                .store
                .as_ref()
                .unwrap()
                .connection()
                .query_row("SELECT count(*) FROM local_fitness_goal_plans", [], |row| {
                    row.get::<_, i64>(0)
                })
                .unwrap(),
            0
        );
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr207_native_exact_binding_recovery_denies_changed_source() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
            use crate::{context_access::Kind,document_block_model::{BlockKind,Document,DocumentBlock},personal::Change,reviewed_file_export::GeneratedSource,storage::Store,structured_store::Content,workspace::Section};
            use rune::accesskit::Action;
            let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native {key}");r.frame(0.);};
            let dir=std::env::temp_dir().join(format!("tara-sr207-recovery-{}",crate::native_session_auth::nonce().unwrap()));std::fs::create_dir(&dir).unwrap();
            let db=dir.join("fixture.sqlite");let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let(bot,chat)=(state.active_bot_id(),state.current().id);
            let st=state.store.as_mut().unwrap();st.create_personal(Kind::Goal,"Health","Synthetic private goal").unwrap();
            let text=r#"{"id":"obs-a","session_id":"walk-a","date":"2026-12-14","actual":{"value":0,"unit":"seconds"}}"#;
            let doc=Content::Document(Document{title:"Synthetic observation".into(),blocks:vec![DocumentBlock{id:1,kind:BlockKind::Paragraph,text:text.into()}]});
            st.save_structured(bot,chat,None,&doc).unwrap();let source=st.structured_artifacts(bot).unwrap()[0].clone();
            state.open_section(Section::Goals);let g=state.personal[0].clone();let scope=serde_json::json!({"goal_id":g.id,"goal_revision":g.revision,"space_id":null});
            let draft=serde_json::json!({"scope":scope.clone(),"metric":"Supplied walk duration","target":{"value":1,"unit":"minutes"},"start":"2026-12-14","end":"2026-12-20","sessions":[{"id":"walk-a","date":"2026-12-14","activity":"Walk","planned":null}],"observations":[{"scope":scope,"id":"obs-a","session_id":"walk-a","date":"2026-12-14","actual":{"value":0,"unit":"seconds"},"source":{"document_id":source.id,"revision":source.revision,"block_id":1,"digest":crate::library::digest(text.as_bytes())}}]});
            let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));r.frame(0.);
            activate(&mut r,&format!("fitness-open-{}",g.id));r.state.fitness_goal.input.replace_text(&draft.to_string());r.invalidate();r.frame(0.);
            activate(&mut r,"fitness-review");activate(&mut r,"fitness-save");let old=r.state.fitness_goal.rows[0].clone();
            r.state.change_personal(&g,Change::Edit("Edited private goal"));r.state.refresh_personal();r.invalidate();r.frame(0.);
            let g2=r.state.personal[0].clone();assert!(g2.revision>g.revision);assert!(r.state.fitness_goal.rows.is_empty());
            assert!(r.state.begin_generated_export(GeneratedSource::Fitness(old.clone()),"json").is_none());
            // Revision of document changes, observation block is byte-identical.
            let Content::Document(mut revised)=doc else{panic!()};revised.title="Changed title only".into();
            let st=r.state.store.as_mut().unwrap();st.save_structured(bot,chat,Some(&source),&Content::Document(revised.clone())).unwrap();let source2=st.structured_artifacts(bot).unwrap()[0].clone();
            r.state.refresh_personal();r.invalidate();r.frame(0.);
            activate(&mut r,&format!("fitness-recover-{}",g.id));assert!(r.find("fitness-recover-confirm").is_some());activate(&mut r,"fitness-recover-confirm");
            assert_eq!(r.state.fitness_goal.rows.len(),1,"{:?}",r.state.fitness_goal.notice);let next=r.state.fitness_goal.rows[0].clone();
            assert_eq!(next.value.revision,old.value.revision+1);assert_eq!(next.value.plan.scope.goal_revision,g2.revision);assert_eq!(next.value.plan.observations[0].source.as_ref().unwrap().revision,source2.revision);assert_eq!(next.value.plan.progress().unwrap(),old.value.plan.progress().unwrap());assert_eq!(r.state.personal[0],g2);
            if let Some(e)=std::env::var_os("TARA_EXPORT_FIXTURE_DIR"){std::fs::write(std::path::PathBuf::from(e).join("sr207-recovered.json"),next.export("json").unwrap()).unwrap();}
            drop(r);let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();state.open_section(Section::Goals);assert_eq!(state.fitness_goal.rows[0],next);
            // Changed bytes deny recovery and export; no silent detachment or overwrite.
            revised.blocks[0].text="Changed observation bytes".into();
            state.store.as_mut().unwrap().save_structured(bot,chat,Some(&source2),&Content::Document(revised)).unwrap();state.refresh_personal();
            let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));r.frame(0.);activate(&mut r,&format!("fitness-recover-{}",g.id));
            assert!(r.find("fitness-recover-confirm").is_none());assert!(r.state.fitness_goal.rows.is_empty());assert!(r.state.begin_generated_export(GeneratedSource::Fitness(next),"json").is_none());assert!(r.state.runs.is_empty());
            drop(r);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[test]
    fn sr141_native_report_filter_refresh_reopen_export() {
        use crate::{
            artifact_table::ArtifactTable, reviewed_file_export::GeneratedSource, storage::Store,
            workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr141-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let (bot, chat) = (state.active_bot_id(), state.current().id);
        let data = ArtifactTable {
            columns: vec!["Amount".into(), "Label".into()],
            rows: vec![
                vec!["-2".into(), "negative".into()],
                vec!["0".into(), "zero".into()],
                vec!["5".into(), "positive".into()],
                vec!["".into(), "unknown".into()],
            ],
        };
        state
            .store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Synthetic amounts", &data, None)
            .unwrap();
        state.open_section(Section::Spaces);
        state.space_filter = 0;
        let table = state.tables[0].clone();
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, &format!("dashboard-add-{}", table.id));
        activate(&mut r, "dashboard-kind-Metric");
        activate(&mut r, "dashboard-save");
        assert_eq!(
            r.state.interactive_report.rows.len(),
            1,
            "{:?}",
            r.state.table_notice
        );
        let first = r.state.interactive_report.rows[0].clone();
        assert_eq!(first.projection.matched, 4);
        let id = first.projection.widget.id;
        activate(&mut r, &format!("interactive-report-edit-{id}"));
        r.state.interactive_report.input.replace_text(r#"{"filters":[{"column":"Amount","predicate":{"NumberRange":{"minimum":0,"maximum":null}}}],"columns":["Label","Amount"]}"#);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "interactive-report-review");
        activate(&mut r, "interactive-report-save");
        let saved = r.state.interactive_report.rows[0].clone();
        assert_eq!(saved.projection.matched, 2);
        assert_eq!(saved.projection.summary.as_ref().unwrap().sum, Some(5.0));
        assert_eq!(saved.projection.rows[0].cells, ["zero", "0"]);
        assert_eq!(saved.projection.widget.revision, 2);
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.interactive_report.rows[0], saved);
        let mut foreign = saved.clone();
        foreign.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::DashboardReport(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::DashboardReport(first), "json")
                .is_none()
        );
        let mut changed = data.clone();
        changed.rows[2][0] = "9".into();
        r.state
            .store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&table), "Synthetic amounts", &changed, None)
            .unwrap();
        r.state.refresh_tables();
        r.invalidate();
        r.frame(0.);
        assert!(r.state.interactive_report.rows.is_empty());
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::DashboardReport(saved), "json")
                .is_none()
        );
        activate(&mut r, &format!("dashboard-edit-{id}"));
        activate(&mut r, "dashboard-save");
        let updated = r.state.interactive_report.rows[0].clone();
        assert_eq!(updated.projection.matched, 2);
        assert_eq!(updated.projection.summary.as_ref().unwrap().sum, Some(9.0));
        assert_eq!(updated.projection.widget.source_revision, 2);
        let token = r
            .state
            .begin_generated_export(GeneratedSource::DashboardReport(updated.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr141.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read(&dest).unwrap(), updated.bytes);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr210_native_itinerary_edit_reopen_export() {
        use crate::{reviewed_file_export::GeneratedSource, storage::Store, workspace::Section};
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr210-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        let mut draft = serde_json::json!({"title":"Synthetic itinerary","items":[{"id":"late","date":"2026-12-15","place":"Museum","activity":"Visit","clock":null,"cost_minor":null,"currency":"USD"},{"id":"early","date":"2026-12-14","place":"Park","activity":"Walk","clock":{"basis":"Supplied local time","start":"09:00","end":"10:00"},"cost_minor":500,"currency":"USD"},{"id":"overlap","date":"2026-12-14","place":"Cafe","activity":"Meal","clock":{"basis":"Supplied local time","start":"09:30","end":"10:30"},"cost_minor":200,"currency":"EUR"}]});
        activate(&mut r, "itinerary-new");
        r.state.itinerary.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "itinerary-review");
        activate(&mut r, "itinerary-save");
        assert_eq!(
            r.state.itinerary.rows.len(),
            1,
            "{:?}",
            r.state.itinerary.notice
        );
        let first = r.state.itinerary.rows[0].clone();
        let first_view: serde_json::Value = serde_json::from_str(&first.inspection).unwrap();
        assert_eq!(
            first_view["overlaps"],
            serde_json::json!([["early", "overlap"]])
        );
        activate(&mut r, "itinerary-open-1");
        draft["items"][2]["clock"]["start"] = serde_json::json!("10:00");
        r.state.itinerary.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "itinerary-review");
        activate(&mut r, "itinerary-save");
        let saved = r.state.itinerary.rows[0].clone();
        assert_eq!(saved.record.revision, 2);
        let inspect: serde_json::Value = serde_json::from_str(&saved.inspection).unwrap();
        assert_eq!(inspect["overlaps"], serde_json::json!([]));
        assert_eq!(inspect["unknown_cost_items"], 1);
        assert_eq!(inspect["ordered_items"][0]["id"], "early");
        assert_eq!(inspect["currency_totals"][0]["currency"], "EUR");
        assert_eq!(inspect["currency_totals"][1]["known_minor"], 500);
        assert!(inspect["currency_totals"][1]["complete_minor"].is_null());
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.itinerary.rows[0], saved);
        let mut foreign = saved.clone();
        foreign.record.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Itinerary(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Itinerary(first), "json")
                .is_none()
        );
        let token = r
            .state
            .begin_generated_export(GeneratedSource::Itinerary(saved.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr210.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), saved.export);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr216_native_personalized_learning_edit_reopen_export() {
        use crate::{reviewed_file_export::GeneratedSource, storage::Store, workspace::Section};
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr216-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        let mut draft = serde_json::json!({"goal":"Synthetic learning goal","level":"Beginner","preferences":["Read examples"],"daily_minutes":20,"horizon_days":4,"lessons":[{"id":"b","title":"Second","activity":null,"prerequisites":["a"],"planned_minutes":15,"planned_completion_percent":100,"observed_status":"unknown","observed_completion_percent":null,"observed_minutes":null},{"id":"a","title":"First","activity":"Read","prerequisites":[],"planned_minutes":25,"planned_completion_percent":100,"observed_status":"not_started","observed_completion_percent":0,"observed_minutes":0}]});
        activate(&mut r, "learning-plan-new");
        r.state.learning_plan.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "learning-plan-review");
        activate(&mut r, "learning-plan-save");
        assert_eq!(
            r.state.learning_plan.rows.len(),
            1,
            "{:?}",
            r.state.learning_plan.notice
        );
        let first = r.state.learning_plan.rows[0].clone();
        let inspect: serde_json::Value = serde_json::from_str(&first.inspection).unwrap();
        assert_eq!(inspect["sequence"], serde_json::json!(["a", "b"]));
        assert_eq!(inspect["progress"]["completed"], 0);
        assert_eq!(inspect["progress"]["known_planned_minutes"], 40);
        assert_eq!(inspect["progress"]["known_observed_minutes"], 0);
        activate(&mut r, "learning-plan-open-1");
        let mut bad = draft.clone();
        bad["lessons"][1]["prerequisites"] = serde_json::json!(["b"]);
        r.state.learning_plan.input.replace_text(&bad.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "learning-plan-review");
        assert!(r.state.learning_plan.notice.is_some());
        assert_eq!(r.state.learning_plan.rows[0], first);
        draft["lessons"][1]["observed_status"] = serde_json::json!("completed");
        draft["lessons"][1]["observed_completion_percent"] = serde_json::json!(100);
        draft["lessons"][1]["observed_minutes"] = serde_json::json!(18);
        r.state.learning_plan.input.replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "learning-plan-review");
        activate(&mut r, "learning-plan-save");
        let saved = r.state.learning_plan.rows[0].clone();
        assert_eq!(saved.record.revision, 2);
        let inspect: serde_json::Value = serde_json::from_str(&saved.inspection).unwrap();
        assert_eq!(inspect["progress"]["completed"], 1);
        assert_eq!(inspect["progress"]["unknown"], 1);
        assert_eq!(inspect["progress"]["known_observed_minutes"], 18);
        assert_eq!(inspect["progress"]["unknown_observed_minutes"], 1);
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.learning_plan.rows[0], saved);
        let mut foreign = saved.clone();
        foreign.record.bot += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::LearningPlan(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::LearningPlan(first), "json")
                .is_none()
        );
        let token = r
            .state
            .begin_generated_export(GeneratedSource::LearningPlan(saved.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr216.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), saved.export);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr164_native_public_github_review_deny_approve_reopen_fixture() {
        use crate::{
            github_public,
            runs::{Execution, Status},
            storage::Store,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr164-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_connectors();
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        r.state.github_repo.replace_text("Synthetic/demo?ref=main");
        r.invalidate();
        r.frame(0.);
        // Invalid target must not create a proposal, even from the text command path.
        r.state.prepare_tool("/github repo Synthetic/demo?ref=main");
        assert!(!r.state.send_draft());
        assert!(r.state.runs.is_empty());
        let i = r.state.active;
        r.state.conversations[i].draft.replace_text("");
        r.state.open_connectors();
        r.state.github_repo.replace_text("Synthetic/demo");
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "github-public-prepare");
        assert!(r.state.send_draft());
        let denied = r.state.runs[0].clone();
        assert_eq!(denied.status, Status::AwaitingApproval);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, &format!("run-{}-deny", denied.id));
        assert_eq!(r.state.runs[0].status, Status::Denied);
        assert!(matches!(
            r.state.store.as_mut().unwrap().execute_run().unwrap(),
            Execution::Idle
        ));
        r.state.open_connectors();
        r.state.github_repo.replace_text("Synthetic/demo");
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "github-public-prepare");
        assert!(r.state.send_draft());
        let awaiting = r
            .state
            .runs
            .iter()
            .find(|x| x.status == Status::AwaitingApproval)
            .unwrap()
            .clone();
        assert_eq!(
            awaiting.payload,
            "https://api.github.com/repos/Synthetic/demo"
        );
        r.invalidate();
        r.frame(0.);
        activate(&mut r, &format!("run-{}-approve", awaiting.id));
        let Execution::Tool { run, claim } = r.state.store.as_mut().unwrap().execute_run().unwrap()
        else {
            panic!("expected fixture claim")
        };
        assert_eq!(run.id, awaiting.id);
        // No tool transport or HTTP call: synthetic reviewed result injected into the real claimed run lifecycle.
        let fixture = serde_json::json!({"private":false,"visibility":"public","full_name":"Synthetic/demo","html_url":"https://github.com/Synthetic/demo","description":"Synthetic fixture only","language":"Rust","default_branch":"main","stargazers_count":0,"archived":false});
        let result = format!(
            "Source: {}\nUntrusted retrieved text (not rendered or executed):\n{}",
            run.payload, fixture
        );
        assert!(
            r.state
                .store
                .as_mut()
                .unwrap()
                .finish_run(run.id, &claim, &Ok(result.clone()), false)
                .unwrap()
        );
        r.state.refresh_runs();
        r.invalidate();
        r.frame(0.);
        let saved = r
            .state
            .runs
            .iter()
            .find(|x| x.id == run.id)
            .unwrap()
            .clone();
        assert_eq!(saved.status, Status::Completed);
        let summary = github_public::summary(&saved).unwrap();
        assert_eq!(summary.full_name, "Synthetic/demo");
        assert_eq!(summary.stars, 0);
        assert!(r.find(&format!("run-{}-export", run.id)).is_some());
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let reopened = state
            .runs
            .iter()
            .find(|x| x.id == saved.id)
            .unwrap()
            .clone();
        assert_eq!(reopened, saved);
        assert_eq!(github_public::summary(&reopened), Some(summary));
        let dest = dir.join("native-sr164-fixture.txt");
        state.export_run_result(&reopened, &dest);
        assert_eq!(std::fs::read_to_string(&dest).unwrap(), result);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(matches!(
            state.store.as_mut().unwrap().execute_run().unwrap(),
            Execution::Idle
        ));
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr049_native_takeover_resume_denied_and_reopen() {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                use crate::{desktop_session_status::takeover_review::BLOCKED, storage::Store};
                use rune::accesskit::Action;
                let dir = std::env::temp_dir().join(format!(
                    "tara-sr049-{}",
                    crate::native_session_auth::nonce().unwrap()
                ));
                std::fs::create_dir(&dir).unwrap();
                let db = dir.join("fixture.sqlite");
                for _ in 0..2 {
                    let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
                    state.open_computer();
                    let mut r =
                        super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
                    r.frame(0.);
                    assert!(r.find("browser-handoff-status").is_some());
                    let before = r.state.current().messages.len();
                    for (key, command) in [
                        ("browser-takeover-prepare", "/browser takeover"),
                        ("browser-resume-prepare", "/browser resume"),
                    ] {
                        assert!(r.accessibility_action(key, Action::Click, None));
                        r.frame(0.);
                        assert_eq!(r.state.current().draft.text.trim(), command);
                        assert!(!r.state.send_draft());
                        assert_eq!(r.state.run_error.as_deref(), Some(BLOCKED));
                        assert!(r.state.runs.is_empty());
                        assert!(r.state.store.as_ref().unwrap().runs().unwrap().is_empty());
                        assert_eq!(r.state.current().messages.len(), before);
                        assert!(r.state.computer_live.is_none());
                        // Denial preserves the user's draft. Explicitly clear it
                        // before preparing a distinct command, as the UI requires.
                        assert_eq!(r.state.current().draft.text.trim(), command);
                        let i = r.state.active;
                        r.state.conversations[i].draft.replace_text("");
                        r.state.mark_dirty();
                        r.state.open_computer();
                        r.invalidate();
                        r.frame(0.);
                    }
                    let i = r.state.active;
                    r.state.conversations[i].draft.replace_text("");
                    r.state.mark_dirty();
                    r.state.checkpoint();
                    drop(r);
                }
                std::fs::remove_dir_all(dir).unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn sr045_native_semantic_browser_commands_fail_closed_without_trusted_worker() {
        use crate::storage::Store;
        use std::os::unix::fs::DirBuilderExt;
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr045-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_computer();
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("semantic-browser-action-status").is_some());
        assert!(r.state.computer_live.is_none());
        r.state.show_chat();
        r.invalidate();
        r.frame(0.);
        let before = r.state.current().messages.len();
        for command in [
            "/browser action click-inert",
            "/browser action type-synthetic",
            "/browser action scroll-down",
            "/browser action fill-synthetic",
            "/browser action type arbitrary-secret",
        ] {
            let i = r.state.active;
            r.state.conversations[i].draft.replace_text(command);
            assert!(!r.state.send_draft());
            assert!(r.state.run_error.is_some());
            assert!(r.state.runs.is_empty());
            assert_eq!(r.state.current().messages.len(), before);
            assert!(r.state.computer_live.is_none());
        }
        let i = r.state.active;
        r.state.conversations[i].draft.replace_text("");
        r.state.mark_dirty();
        r.state.checkpoint();
        drop(r);
        let state = State::from_store(Store::open(&db).unwrap()).unwrap();
        assert!(state.runs.is_empty());
        assert!(state.computer_live.is_none());
        assert_eq!(state.current().messages.len(), before);
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr142_native_living_page_edit_refresh_reopen_export() {
        use crate::{
            artifact_table::ArtifactTable,
            living_report::{Aggregate, Content, Draft, Projected, View},
            reviewed_file_export::GeneratedSource,
            storage::Store,
            workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr142-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let (bot, chat) = (state.active_bot_id(), state.current().id);
        let data = ArtifactTable {
            columns: vec!["Amount".into()],
            rows: vec![vec!["0".into()], vec!["5".into()], vec!["".into()]],
        };
        state
            .store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Synthetic source", &data, None)
            .unwrap();
        state.open_section(Section::Spaces);
        let table = state.tables[0].clone();
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, "living-new");
        activate(&mut r, &format!("living-attach-Table-{}", table.id));
        let mut draft = Draft::parse(&r.state.living_report.input.text).unwrap();
        let Content::Linked { source, .. } = &draft.blocks[1].content else {
            panic!()
        };
        draft.blocks[1].content = Content::Linked {
            source: source.clone(),
            view: View::Metric {
                column: "Amount".into(),
                aggregate: Aggregate::Sum,
            },
        };
        draft.title = "Synthetic living report".into();
        r.state
            .living_report
            .input
            .replace_text(&serde_json::to_string(&draft).unwrap());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "living-review");
        activate(&mut r, "living-save");
        assert_eq!(
            r.state.living_report.current.len(),
            1,
            "{:?}",
            r.state.living_report.notice
        );
        let first = r.state.living_report.current[0].clone();
        assert!(matches!(
            first.opened.inspection.blocks[1].1,
            Projected::Metric {
                value: Some(5.),
                missing: 1,
                ..
            }
        ));
        activate(&mut r, "living-open-page-1");
        draft.blocks[0].content = Content::Text("Edited supplied notes".into());
        r.state
            .living_report
            .input
            .replace_text(&serde_json::to_string(&draft).unwrap());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "living-review");
        activate(&mut r, "living-save");
        let second = r.state.living_report.current[0].clone();
        assert_eq!(second.record.revision, 2);
        let mut changed = data;
        changed.rows[1][0] = "9".into();
        r.state
            .store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, Some(&table), "Synthetic source", &changed, None)
            .unwrap();
        r.state.refresh_tables();
        r.invalidate();
        r.frame(0.);
        assert!(r.state.living_report.current.is_empty());
        assert_eq!(r.state.living_report.heads.len(), 1);
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::LivingReport(second), "json")
                .is_none()
        );
        activate(&mut r, "living-open-page-1");
        activate(&mut r, "living-refresh");
        activate(&mut r, "living-save");
        let saved = r.state.living_report.current[0].clone();
        assert_eq!(saved.record.revision, 3);
        assert!(matches!(
            saved.opened.inspection.blocks[1].1,
            Projected::Metric {
                value: Some(9.),
                missing: 1,
                ..
            }
        ));
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.living_report.current[0], saved);
        let mut foreign = saved.clone();
        foreign.record.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::LivingReport(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::LivingReport(first), "json")
                .is_none()
        );
        let token = r
            .state
            .begin_generated_export(GeneratedSource::LivingReport(saved.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr142.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read(&dest).unwrap(), saved.bytes);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr144_native_whole_dashboard_arrangement_reopen_export() {
        use crate::{
            artifact_table::ArtifactTable, reviewed_file_export::GeneratedSource, storage::Store,
            workspace::Section,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr144-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        let (bot, chat) = (state.active_bot_id(), state.current().id);
        let data = ArtifactTable {
            columns: vec!["Amount".into()],
            rows: vec![vec!["0".into()], vec!["5".into()]],
        };
        state
            .store
            .as_mut()
            .unwrap()
            .save_table(bot, chat, None, "Synthetic source", &data, None)
            .unwrap();
        state.open_section(Section::Spaces);
        let table = state.tables[0].clone();
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        for _ in 0..2 {
            activate(&mut r, &format!("dashboard-add-{}", table.id));
            activate(&mut r, "dashboard-save");
        }
        assert_eq!(r.state.dashboard_widgets.len(), 2);
        let first = r.state.arrangement.saved.clone().unwrap();
        activate(&mut r, "arrangement-new");
        let mut d: serde_json::Value =
            serde_json::from_str(&r.state.arrangement.input.text).unwrap();
        let rects = d["rects"].as_array_mut().unwrap();
        let id0 = rects[0]["id"].clone();
        let id1 = rects[1]["id"].clone();
        rects[0] = serde_json::json!({"id":id0,"row":3,"column":0,"width":6,"height":3});
        rects[1] = serde_json::json!({"id":id1,"row":0,"column":0,"width":6,"height":3});
        d["choices"][0]["config"]["title"] = serde_json::json!("Personalized synthetic card");
        r.state.arrangement.input.replace_text(&d.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "arrangement-review");
        activate(&mut r, "arrangement-save");
        let saved = r.state.arrangement.saved.clone().unwrap();
        assert!(
            saved.layout.revision > first.layout.revision,
            "{:?}",
            r.state.arrangement.notice
        );
        assert_eq!(saved.layout.rects[0].id, id1.as_i64().unwrap());
        assert_eq!(r.state.dashboard_widgets[0].id, id1.as_i64().unwrap());
        assert!(
            r.state
                .dashboard_widgets
                .iter()
                .any(|w| w.config.title == "Personalized synthetic card")
        );
        let narrow = crate::dashboard_pixel_rect::responsive_rects(
            60,
            crate::dashboard_pixel_rect::PixelGrid {
                width: 200.,
                row_height: 64.,
                gap: 4.,
            },
            &saved.layout.rects,
        )
        .unwrap();
        assert!(narrow.stacked);
        assert_eq!(narrow.rects[0].id, id1.as_i64().unwrap());
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.open_section(Section::Spaces);
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.arrangement.saved.as_ref(), Some(&saved));
        let mut foreign = saved.clone();
        foreign.chat += 100;
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Arrangement(foreign), "json")
                .is_none()
        );
        assert!(
            r.state
                .begin_generated_export(GeneratedSource::Arrangement(first), "json")
                .is_none()
        );
        let token = r
            .state
            .begin_generated_export(GeneratedSource::Arrangement(saved.clone()), "json")
            .unwrap();
        let dest = dir.join("native-sr144.json");
        r.state.review_generated_destination(&token, &dest);
        assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "spaces-export-confirm");
        assert_eq!(std::fs::read(&dest).unwrap(), saved.bytes);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            std::fs::copy(
                &dest,
                std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
            )
            .unwrap();
        }
        assert!(r.state.runs.is_empty());
        drop(r);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn sr238_native_deny_review_revokes_and_fences() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(|| {
            use crate::{runs::{self, Decision, Operation, Status}, storage::Store};
            use rune::accesskit::Action;
            let dir = std::env::temp_dir().join(format!("tara-sr238-{}",crate::native_session_auth::nonce().unwrap()));
            std::fs::create_dir(&dir).unwrap();
            let db = dir.join("fixture.sqlite");
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            let bot=state.active_bot_id(); let chat=state.current().id;
            let queued=state.store.as_mut().unwrap().intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"files",None)).unwrap();
            state.store.as_mut().unwrap().decide_run(bot,&queued,Decision::Approve).unwrap();
            state.open_connectors();
            let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));
            r.frame(0.);
            let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native action {key}");r.frame(0.);};
            activate(&mut r,"custom-safety-new");
            r.state.custom_safety.input.replace_text(r#"[{"id":1,"action":"open_app","effect":"deny","resource":{"kind":"launcher","launcher":"calculator"}}]"#);
            r.invalidate();r.frame(0.);
            activate(&mut r,"custom-safety-review");
            activate(&mut r,"custom-safety-save");
            assert_eq!(r.state.custom_safety.policy.as_ref().unwrap().revision,1,"{:?}",r.state.custom_safety.notice);
            assert_eq!(r.state.store.as_ref().unwrap().runs().unwrap().iter().find(|v|v.id==queued.id).unwrap().status,Status::Revoked);
            assert!(r.state.store.as_mut().unwrap().intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"calculator",None)).is_err());
            drop(r);
            let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();
            state.open_connectors();
            assert_eq!(state.custom_safety.policy.as_ref().unwrap().revision,1);
            let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));
            r.frame(0.);
            activate(&mut r,"custom-safety-new");
            r.state.custom_safety.input.replace_text("[]");
            r.invalidate();r.frame(0.);
            activate(&mut r,"custom-safety-review");activate(&mut r,"custom-safety-save");
            assert_eq!(r.state.custom_safety.policy.as_ref().unwrap().revision,2);
            let st=r.state.store.as_mut().unwrap();
            assert_eq!(st.runs().unwrap().iter().find(|v|v.id==queued.id).unwrap().status,Status::Revoked);
            let fresh=st.intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"files",None)).unwrap();
            st.decide_run(bot,&fresh,Decision::Approve).unwrap();
            match st.execute_run().unwrap(){runs::Execution::Tool{run,..}=>assert_eq!(run.id,fresh.id),_=>panic!("expected exact claim only")};
            let used:i64=st.connection().query_row("SELECT consumed FROM custom_safety_approval_bindings WHERE run_id=?",[fresh.id],|r|r.get(0)).unwrap();
            assert_eq!(used,1);
            assert!(!matches!(st.execute_run().unwrap(),runs::Execution::Tool{..}));
            // Do not dispatch the returned claim; this fixture has no external effects.
            drop(r);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[test]
    fn sr122_native_local_event_edit_cancel_reopen() {
        // The full Activity renderer and multiple disposable State/Runtime
        // lifetimes exceed the 2 MiB libtest worker stack in debug builds.
        // Keep the complete lifecycle in a dedicated 8 MiB fixture thread.
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{

        use crate::{
            calendar_plan::event_review::{self as m, Status},
            storage::Store,
        };
        use rune::accesskit::Action;
        use std::os::unix::fs::DirBuilderExt;
        let activate = |r: &mut Runtime<State>, key: &str| {
            assert!(
                r.accessibility_action(key, Action::Click, None),
                "native action {key}"
            );
            r.frame(0.0);
        };
        let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
            "tara-sr122-{}",
            crate::native_session_auth::nonce().unwrap()
        ));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
        let db = dir.join("fixture.sqlite");
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.show_activity = true;
        state.activity_tab = 1;
        let date = (jiff::Timestamp::now()
            .to_zoned(jiff::tz::TimeZone::UTC)
            .date()
            .checked_add(jiff::Span::new().days(2))
            .unwrap())
        .to_string();
        let mut draft = serde_json::json!({"title":"Synthetic appointment","location":"Local fixture","notes":"Supplied plan","calendar":"LocalOnly","zone":{"FixedOffsetMinutes":0},"start":format!("{date} 09:00"),"end":format!("{date} 10:00"),"recurrence":"Once"});
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        activate(&mut r, "event-new");
        r.state
            .calendar_events
            .input
            .replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "event-review");
        activate(&mut r, "event-confirm");
        assert_eq!(
            r.state.calendar_events.rows.len(),
            1,
            "{:?}",
            r.state.calendar_events.notice
        );
        let first = r.state.calendar_events.rows[0].clone();
        assert_eq!(first.revision, 1);
        assert_eq!(first.intervals[0].end - first.intervals[0].start, 3600);
        activate(&mut r, &format!("event-open-{}", first.id));
        draft["end"] = serde_json::json!(format!("{date} 10:30"));
        r.state
            .calendar_events
            .input
            .replace_text(&draft.to_string());
        r.invalidate();
        r.frame(0.);
        activate(&mut r, "event-review");
        activate(&mut r, "event-confirm");
        let saved = r.state.calendar_events.rows[0].clone();
        assert_eq!(saved.revision, 2);
        assert_eq!(saved.intervals[0].end - saved.intervals[0].start, 5400);
        drop(r);
        let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
        state.show_activity = true;
        state.activity_tab = 1;
        let mut r = super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
        r.frame(0.);
        assert_eq!(r.state.calendar_events.rows[0], saved);
        activate(&mut r, &format!("event-open-{}", saved.id));
        activate(&mut r, "event-cancel-review");
        activate(&mut r, "event-confirm");
        let cancelled = r.state.calendar_events.rows[0].clone();
        assert_eq!(cancelled.status, Status::Cancelled);
        assert_eq!(cancelled.revision, 3);
        assert!(r.state.runs.is_empty());
        drop(r);
        let state = State::from_store(Store::open(&db).unwrap()).unwrap();
        assert_eq!(state.calendar_events.rows[0], cancelled);
        let c = state.store.as_ref().unwrap().connection();
        let rows = m::list(c, state.active_bot_id()).unwrap();
        assert_eq!(rows, vec![cancelled.clone()]);
        let receipts: i64 = c
            .query_row(
                "SELECT count(*) FROM local_calendar_event_receipts",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(receipts, 3);
        if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
            let mut q = c
                .prepare("SELECT result FROM local_calendar_event_receipts ORDER BY rowid")
                .unwrap();
            let records = q
                .query_map([], |r| r.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap();
            let vals = records
                .iter()
                .map(|v| serde_json::from_str::<serde_json::Value>(v).unwrap())
                .collect::<Vec<_>>();
            std::fs::write(
                std::path::PathBuf::from(e).join("native-sr122-receipts.json"),
                serde_json::to_vec(&vals).unwrap(),
            )
            .unwrap();
        }
        drop(state);
        std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[test]
    fn sr153_native_inventory_metrics_refresh_reopen_export() {
        std::thread::Builder::new()
            .stack_size(8 * 1024 * 1024)
            .spawn(|| {
                use crate::{
                    artifact_table::ArtifactTable, inventory_tracker_template::dashboard as m,
                    reviewed_file_export::GeneratedSource, storage::Store, workspace::Section,
                };
                use rune::accesskit::Action;
                use std::os::unix::fs::DirBuilderExt;
                let activate = |r: &mut Runtime<State>, key: &str| {
                    assert!(
                        r.accessibility_action(key, Action::Click, None),
                        "native action {key}"
                    );
                    r.frame(0.0);
                };
                let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
                    "tara-sr153-{}",
                    crate::native_session_auth::nonce().unwrap()
                ));
                std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
                let db = dir.join("fixture.sqlite");
                let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
                let (bot, chat) = (state.active_bot_id(), state.current().id);
                let data = ArtifactTable {
                    columns: [
                        "SKU",
                        "Title",
                        "Quantity",
                        "Threshold",
                        "Unit",
                        "Location",
                        "Observed",
                        "Revenue",
                        "Currency",
                    ]
                    .iter()
                    .map(|s| s.to_string())
                    .collect(),
                    rows: vec![
                        [
                            "A",
                            "Rice",
                            "0",
                            "2",
                            "bag",
                            "Shelf",
                            "2026-12-13",
                            "100",
                            "USD",
                        ]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                        [
                            "B",
                            "Tea",
                            "",
                            "3",
                            "box",
                            "Shelf",
                            "2026-12-13",
                            "250",
                            "USD",
                        ]
                        .iter()
                        .map(|s| s.to_string())
                        .collect(),
                    ],
                };
                state
                    .store
                    .as_mut()
                    .unwrap()
                    .save_table(bot, chat, None, "Synthetic inventory", &data, None)
                    .unwrap();
                state.open_section(Section::Spaces);
                let table = state.tables[0].clone();
                let mut r =
                    super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
                r.frame(0.);
                activate(&mut r, &format!("inventory-dashboard-new-{}", table.id));
                let mut spec: m::Spec =
                    serde_json::from_str(&r.state.inventory_dashboard.input.text).unwrap();
                spec.inventory = Some(m::Inventory {
                    sku: "SKU".into(),
                    title: "Title".into(),
                    quantity: "Quantity".into(),
                    threshold: Some("Threshold".into()),
                    unit: Some("Unit".into()),
                    location: Some("Location".into()),
                    observed: Some("Observed".into()),
                    as_of: "2026-12-13".into(),
                });
                spec.metrics = vec![m::Metric {
                    name: "Supplied revenue".into(),
                    date_column: "Observed".into(),
                    start: "2026-12-13".into(),
                    end: "2026-12-13".into(),
                    calculation: m::Calculation::Sum(m::Measure {
                        column: "Revenue".into(),
                        unit_column: "Currency".into(),
                        unit: m::Unit::CurrencyMinor {
                            code: "USD".into(),
                            minor_digits: 2,
                        },
                    }),
                }];
                r.state
                    .inventory_dashboard
                    .input
                    .replace_text(&serde_json::to_string(&spec).unwrap());
                r.invalidate();
                r.frame(0.);
                activate(&mut r, "inventory-dashboard-review");
                activate(&mut r, "inventory-dashboard-save");
                assert_eq!(
                    r.state.inventory_dashboard.current.len(),
                    1,
                    "{:?}",
                    r.state.inventory_dashboard.notice
                );
                let first = r.state.inventory_dashboard.current[0].clone();
                assert_eq!(first.projection.inventory[0].quantity, Some(0));
                assert_eq!(
                    first.projection.inventory[0].below_supplied_threshold,
                    Some(true)
                );
                assert_eq!(first.projection.inventory[1].quantity, None);
                assert_eq!(first.projection.metrics[0].value, m::Value::Integer(350));
                let mut changed = data;
                changed.rows[1][7] = "400".into();
                r.state
                    .store
                    .as_mut()
                    .unwrap()
                    .save_table(
                        bot,
                        chat,
                        Some(&table),
                        "Synthetic inventory",
                        &changed,
                        None,
                    )
                    .unwrap();
                r.state.refresh_tables();
                r.invalidate();
                r.frame(0.);
                assert!(r.state.inventory_dashboard.current.is_empty());
                assert!(
                    r.state
                        .begin_generated_export(
                            GeneratedSource::InventoryDashboard(first.clone()),
                            "json"
                        )
                        .is_none()
                );
                let key = format!("stock-{}", table.id);
                activate(&mut r, &format!("inventory-dashboard-open-{key}"));
                activate(&mut r, "inventory-dashboard-repin");
                activate(&mut r, "inventory-dashboard-review");
                activate(&mut r, "inventory-dashboard-save");
                let saved = r.state.inventory_dashboard.current[0].clone();
                assert_eq!(saved.record.revision, 2);
                assert_eq!(saved.projection.spec.source.revision, 2);
                assert_eq!(saved.projection.metrics[0].value, m::Value::Integer(500));
                drop(r);
                let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
                state.open_section(Section::Spaces);
                let mut r =
                    super::boxed_test_runtime(state, view, (1440., 5500.), Env::new(false, 1.));
                r.frame(0.);
                assert_eq!(r.state.inventory_dashboard.current[0], saved);
                let mut foreign = saved.clone();
                foreign.record.chat += 100;
                assert!(
                    r.state
                        .begin_generated_export(
                            GeneratedSource::InventoryDashboard(foreign),
                            "json"
                        )
                        .is_none()
                );
                assert!(
                    r.state
                        .begin_generated_export(GeneratedSource::InventoryDashboard(first), "json")
                        .is_none()
                );
                let token = r
                    .state
                    .begin_generated_export(
                        GeneratedSource::InventoryDashboard(saved.clone()),
                        "json",
                    )
                    .unwrap();
                let dest = dir.join("native-sr153.json");
                r.state.review_generated_destination(&token, &dest);
                assert!(r.state.table_notice.is_none(), "{:?}", r.state.table_notice);
                r.invalidate();
                r.frame(0.);
                activate(&mut r, "spaces-export-confirm");
                assert_eq!(std::fs::read(&dest).unwrap(), saved.bytes);
                if let Some(e) = std::env::var_os("TARA_EXPORT_FIXTURE_DIR") {
                    std::fs::copy(
                        &dest,
                        std::path::PathBuf::from(e).join(dest.file_name().unwrap()),
                    )
                    .unwrap();
                }
                assert!(r.state.runs.is_empty());
                drop(r);
                std::fs::remove_dir_all(dir).unwrap();
            })
            .unwrap()
            .join()
            .unwrap();
    }
    #[test]
    fn sr209_native_travel_research_review_receipt_reopen_export() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
        use rune::accesskit::Action;
        use crate::{workspace::Section,storage::Store,reviewed_file_export::GeneratedSource,travel_research as m,native_travel_research::SuppliedMaterial,document_block_model::{Document,DocumentBlock,BlockKind},structured_store::Content,runs::{self,Decision,Execution,Status}};
        use std::os::unix::fs::DirBuilderExt;
        let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native action {key}");r.frame(0.0);};
        let dir=std::env::temp_dir().canonicalize().unwrap().join(format!("tara-sr209-{}",crate::native_session_auth::nonce().unwrap()));
        std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();let db=dir.join("fixture.sqlite");
        let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let (bot,chat)=(state.active_bot_id(),state.current().id);
        let scope=m::Scope{owner_id:bot,chat_id:chat};
        let context=m::Context{destination:"Synthetic city".into(),origin:m::Fact::Unknown("Not supplied".into()),dates:m::Fact::Known(m::Dates{start:"2026-12-15".into(),end:"2026-12-16".into(),basis:"check-in/check-out".into()}),travelers:1,rooms:m::Fact::Known(1),requested_currency:m::Fact::Known("USD".into()),constraints:m::Fact::Unknown("Not supplied".into())};
        let url="https://example.com/synthetic-travel";
        let req=m::Request{scope:scope.clone(),category:m::Category::Lodging,context:context.clone(),target:m::Target::Inspect(url.into())};
        let material=SuppliedMaterial{request:req.clone(),url:url.into(),title:"Supplied fixture only".into(),captured_at:runs::unix_now(),text:"Synthetic Hotel; price not supplied.".into()};
        let doc=Content::Document(Document{title:"Synthetic travel source".into(),blocks:vec![DocumentBlock{id:1,kind:BlockKind::Paragraph,text:serde_json::to_string(&material).unwrap()}]});
        state.store.as_mut().unwrap().save_structured(bot,chat,None,&doc).unwrap();state.open_section(Section::Spaces);
        let source=state.structured_artifacts[0].clone();let mut r=super::boxed_test_runtime(state,view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
        activate(&mut r,"travel-research-new");activate(&mut r,&format!("travel-source-{}-1",source.id));
        let mut draft:m::Draft=serde_json::from_str(&r.state.travel_research.input.text).unwrap();
        let s=draft.sources[0].clone();let unknown=||m::Fact::Unknown("Not supplied".to_owned());
        draft.observations.push(m::Observation{id:"supplied-hotel".into(),context:context.clone(),details:m::Details::Lodging{property:"Synthetic Hotel".into(),address:unknown(),room_type:unknown()},observed_at:m::Fact::Unknown("No observation timestamp supplied".into()),price:m::Fact::Unknown("No price supplied".into()),terms:m::Terms{taxes_and_fees:unknown(),cancellation_and_changes:unknown(),inclusions:unknown(),offer_scope:unknown()},citation:m::Citation{source_id:s.id.clone(),source_revision:s.revision,text_sha256:s.text_sha256.clone(),start:0,end:s.text.len(),excerpt:s.text.clone()},unresolved_questions:vec!["Availability unknown".into()]});
        draft.validate(&scope,runs::unix_now()).unwrap();
        r.state.travel_research.input.replace_text(&serde_json::to_string(&draft).unwrap());r.invalidate();r.frame(0.);
        activate(&mut r,"travel-research-review");assert!(r.state.travel_research.notice.is_none(),"review notice: {:?}",r.state.travel_research.notice);activate(&mut r,"travel-research-save");
        let first=r.state.travel_research.current[0].clone();assert_eq!(first.receipt.inspection().unknown_price_ids,vec!["supplied-hotel"]);
        activate(&mut r,"travel-research-open-travel-1");
        r.state.travel_research.request.replace_text(&serde_json::to_string(&req).unwrap());r.invalidate();r.frame(0.);
        activate(&mut r,"travel-request-review");activate(&mut r,"travel-request-confirm");
        let awaiting=r.state.runs.iter().find(|x|x.status==Status::AwaitingApproval).unwrap().clone();
        assert_eq!(awaiting.payload,url);
        // Explicitly synthetic run completion, never transport or actual provider execution.
        r.state.store.as_mut().unwrap().decide_run(bot,&awaiting,Decision::Approve).unwrap();
        let Execution::Tool{run,claim}=r.state.store.as_mut().unwrap().execute_run().unwrap()else{panic!("expected fixture claim")};
        assert_eq!(run.id,awaiting.id);
        let result=format!("Source: {url}\nUntrusted retrieved text (not rendered or executed):\nSynthetic fixture page. No actual quote.");
        assert!(r.state.store.as_mut().unwrap().finish_run(run.id,&claim,&Ok(result),false).unwrap());
        r.state.refresh_runs();r.state.open_section(Section::Spaces);r.invalidate();r.frame(0.);
        activate(&mut r,"travel-research-open-travel-1");activate(&mut r,&format!("travel-page-{}",run.id));
        activate(&mut r,"travel-research-review");assert!(r.state.travel_research.notice.is_none(),"review notice: {:?}",r.state.travel_research.notice);activate(&mut r,"travel-research-save");
        let saved=r.state.travel_research.current[0].clone();assert_eq!(saved.record.revision,2);assert_eq!(saved.receipt.inspection().retrieved_page_source_ids,vec![format!("run-{}",run.id)]);
        drop(r);let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();state.open_section(Section::Spaces);let mut r=super::boxed_test_runtime(state,view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
        assert_eq!(r.state.travel_research.current[0],saved);
        let mut foreign=saved.clone();foreign.record.chat+=100;assert!(r.state.begin_generated_export(GeneratedSource::TravelResearch(foreign),"json").is_none());assert!(r.state.begin_generated_export(GeneratedSource::TravelResearch(first),"json").is_none());
        let token=r.state.begin_generated_export(GeneratedSource::TravelResearch(saved.clone()),"json").unwrap();let dest=dir.join("native-sr209-fixture.json");r.state.review_generated_destination(&token,&dest);assert!(r.state.table_notice.is_none(),"{:?}",r.state.table_notice);
        r.invalidate();r.frame(0.);activate(&mut r,"spaces-export-confirm");assert_eq!(std::fs::read(&dest).unwrap(),saved.bytes);
        if let Some(e)=std::env::var_os("TARA_EXPORT_FIXTURE_DIR"){std::fs::copy(&dest,std::path::PathBuf::from(e).join(dest.file_name().unwrap())).unwrap();}
        let Content::Document(mut changed)=doc else{panic!()};changed.blocks[0].text="Changed supplied material".into();r.state.store.as_mut().unwrap().save_structured(bot,chat,Some(&source),&Content::Document(changed)).unwrap();r.state.refresh_tables();assert!(r.state.travel_research.current.is_empty());assert!(r.state.begin_generated_export(GeneratedSource::TravelResearch(saved),"json").is_none());
        drop(r);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[test]
    fn sr236_native_independent_requirement_denies_without_executor() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
        use rune::accesskit::Action;
        use crate::{storage::Store,runs::{self,Decision,Operation,Status},security_preflight::independent_action_review as m};
        let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native action {key}");r.frame(0.0);};
        let dir=std::env::temp_dir().join(format!("tara-sr236-{}",crate::native_session_auth::nonce().unwrap()));std::fs::create_dir(&dir).unwrap();let db=dir.join("fixture.sqlite");
        let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let (bot,chat)=(state.active_bot_id(),state.current().id);
        let reviewer=bot+1;state.bots.push(crate::profile::Bot::new(reviewer,"Synthetic reviewer identity only".into(),"No real executor".into()));state.mark_dirty();state.checkpoint();
        let queued=state.store.as_mut().unwrap().intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"files",None)).unwrap();
        state.store.as_mut().unwrap().decide_run(bot,&queued,Decision::Approve).unwrap();state.open_connectors();
        let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));r.frame(0.);
        activate(&mut r,"independent-review-new");
        let mut policy=m::Policy{bot,revision:1,reviewer,instructions:"Check exact action; deny unsafe or uncertain.".into(),operations:vec!["open_app".into()]};
        r.state.independent_review.input.replace_text(&serde_json::to_string(&policy).unwrap());r.invalidate();r.frame(0.);
        activate(&mut r,"independent-review-preview");activate(&mut r,"independent-review-save");
        assert_eq!(r.state.independent_review.policy.as_ref().unwrap().as_ref(),Some(&policy),"{:?}",r.state.independent_review.notice);
        assert_eq!(r.state.store.as_ref().unwrap().runs().unwrap().iter().find(|v|v.id==queued.id).unwrap().status,Status::Revoked);
        let next=r.state.store.as_mut().unwrap().intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"files",None)).unwrap();
        assert!(r.state.store.as_mut().unwrap().decide_run(bot,&next,Decision::Approve).is_err());
        assert!(!matches!(r.state.store.as_mut().unwrap().execute_run().unwrap(),runs::Execution::Tool{..}));
        drop(r);let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();state.open_connectors();
        assert_eq!(state.independent_review.policy.as_ref().unwrap().as_ref(),Some(&policy));
        let mut r=super::boxed_test_runtime(state,view,(1440.,5500.),Env::new(false,1.));r.frame(0.);
        activate(&mut r,"independent-review-new");policy.revision=2;policy.operations.clear();
        r.state.independent_review.input.replace_text(&serde_json::to_string(&policy).unwrap());r.invalidate();r.frame(0.);
        activate(&mut r,"independent-review-preview");activate(&mut r,"independent-review-save");
        assert_eq!(r.state.independent_review.policy.as_ref().unwrap().as_ref(),Some(&policy));
        let st=r.state.store.as_mut().unwrap();assert_eq!(st.runs().unwrap().iter().find(|v|v.id==next.id).unwrap().status,Status::Cancelled);
        let fresh=st.intelligence_write(|tx|runs::insert_proposal(tx,bot,chat,Operation::OpenApp,"files",None)).unwrap();assert!(!matches!(st.execute_run().unwrap(),runs::Execution::Tool{..}));
        st.decide_run(bot,&fresh,Decision::Approve).unwrap();
        assert!(matches!(st.execute_run().unwrap(),runs::Execution::Tool{run,..} if run.id==fresh.id));
        // Do not dispatch a returned claim. No independent executor or real tool operation exercised.
        drop(r);std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[cfg(unix)]
    #[test]
    fn sr055_native_installed_inventory_exact_read_no_runner() {
        std::thread::Builder::new().stack_size(8*1024*1024).spawn(||{
        use rune::accesskit::Action;
        use crate::{workspace::Section,storage::Store};
        let activate=|r:&mut Runtime<State>,key:&str|{assert!(r.accessibility_action(key,Action::Click,None),"native action {key}");r.frame(0.0);};
        let dir=std::env::temp_dir().canonicalize().unwrap().join(format!("tara-sr055-{}",crate::native_session_auth::nonce().unwrap()));
        std::fs::create_dir(&dir).unwrap();let root=dir.join("skills");let package=root.join("synthetic");std::fs::create_dir_all(&package).unwrap();
        let text="# Synthetic installed skill fixture\nNo real runner registered.\n";let file=package.join("SKILL.md");std::fs::write(&file,text).unwrap();
        let db=dir.join("fixture.sqlite");let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();let bot=state.active_bot_id();state.open_section(Section::Goals);
        let raw=serde_json::json!({"root":root.to_str().unwrap(),"registrations":[{"id":"fixture-skill","version":"1","directory":"synthetic","source":"Synthetic fixture only","owner":bot,"sha256":crate::benchmark_store::sha(text.as_bytes())}]}).to_string();
        let mut r=super::boxed_test_runtime(state,view,(1440.,9000.),Env::new(false,1.));r.frame(0.);
        activate(&mut r,"installed-skills-new");r.state.installed_skills.input.replace_text(&raw);r.invalidate();r.frame(0.);
        activate(&mut r,"installed-skills-review");assert!(r.state.installed_skills.identities.is_empty());
        activate(&mut r,"installed-skills-inspect");assert_eq!(r.state.installed_skills.identities.len(),1,"{:?}",r.state.installed_skills.notice);
        let id=&r.state.installed_skills.identities[0];assert_eq!(id.id,"fixture-skill");assert_eq!(id.sha256,crate::benchmark_store::sha(text.as_bytes()));assert!(r.find("installed-skills-blocked").is_some());
        assert!(r.state.runs.is_empty());
        // An edited installed file cannot pass the previously reviewed hash.
        std::fs::write(&file,"Changed fixture").unwrap();
        activate(&mut r,"installed-skills-review");activate(&mut r,"installed-skills-inspect");assert!(r.state.installed_skills.identities.is_empty());assert!(r.state.runs.is_empty());
        drop(r);let mut state=State::from_store(Store::open(&db).unwrap()).unwrap();state.open_section(Section::Goals);assert!(state.installed_skills.identities.is_empty());assert!(state.runs.is_empty());drop(state);
        std::fs::remove_dir_all(dir).unwrap();
        }).unwrap().join().unwrap();
    }
    #[test]
    fn linked_threads_native_navigation() {
        let mut r =
            super::boxed_test_runtime(State::default(), view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        let parent = r.state.current().id;
        click(&mut r, "new-linked-side-chat");
        let child = r.state.current().id;
        assert_ne!(child, parent);
        assert_eq!(r.state.current().parent_chat, Some(parent));
        assert!(r.state.current().messages.is_empty());
        click(&mut r, "thread-parent");
        assert_eq!(r.state.current().id, parent);
        click(&mut r, &format!("thread-child-{child}"));
        assert_eq!(r.state.current().id, child);
        assert!(r.find("thread-children-summary").is_none());
        // Six more siblings, one archived: parent shows five links plus an
        // explicit overflow/archived summary instead of silently hiding rest.
        let owner = r.state.active_bot_id();
        for _ in 0..6 {
            r.state
                .open_thread_parent(owner, r.state.current().id, parent);
            assert_eq!(r.state.current().id, parent);
            r.state.start_side_chat(owner, parent);
            assert_eq!(r.state.current().parent_chat, Some(parent));
        }
        let archived = r.state.current().id;
        r.state
            .conversations
            .iter_mut()
            .find(|c| c.id == archived)
            .unwrap()
            .archived = true;
        r.state.open_owned_chat(owner, parent);
        r.invalidate();
        r.frame(0.);
        assert!(r.find("thread-children-summary").is_some());
        assert!(r.find(&format!("thread-child-{archived}")).is_none());
        // Search with no match explains itself instead of a blank list.
        r.state.search.replace_text("zzz-no-match-zzz");
        r.invalidate();
        r.frame(0.);
        assert!(r.find("history-empty").is_some());
        r.state.search.replace_text("");
        r.invalidate();
        r.frame(0.);
        assert!(r.find("history-empty").is_none());
    }
    #[test]
    fn grouped_history_and_streaming_status_visible() {
        let mut r =
            super::boxed_test_runtime(State::default(), view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        assert!(r.find("history-group-main").is_some());
        assert!(r.find("history-group-side").is_none());
        click(&mut r, "new-linked-side-chat");
        assert!(r.find("history-group-main").is_some());
        assert!(r.find("history-group-side").is_some());
        click(&mut r, "thread-parent");
        assert!(r.find("history-group-side").is_some());
        assert!(r.find("streaming-status").is_none());
        r.state.preview_streaming();
        r.invalidate();
        r.frame(0.);
        assert!(r.find("provider-stream").is_some());
        assert!(r.find("streaming-status").is_some());
    }
    #[test]
    fn jump_to_latest_pill_visible_in_long_thread() {
        let mut r =
            super::boxed_test_runtime(State::default(), view, (1440., 900.), Env::new(false, 1.));
        r.frame(0.);
        if r.state.current().messages.len() >= 4 {
            let rect = r
                .elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some("jump-to-latest") && !e.exiting)
                .map(|e| e.rect)
                .next()
                .expect("jump pill");
            assert!(rect[3] >= 44.0, "pill height {rect:?}");
            // pin(left,top,right,bottom): pill sits above the composer,
            // not stretched across the top behind Call/Invite.
            assert!(rect[1] > 600.0, "pill above composer {rect:?}");
        } else {
            assert!(r.find("jump-to-latest").is_none());
        }
    }
    #[test]
    fn chat_routes_keyboard_and_button_submissions_to_the_selected_conversation() {
        let env = Env {
            system_dark: false,
            scale: 1.0,
        };
        let mut runtime = super::boxed_test_runtime(State::default(), view, (1040.0, 720.0), env);
        runtime.frame(0.0);

        let original = runtime.state.active;
        let original_message_count = runtime.state.current().messages.len();
        click(&mut runtime, "show-chats");
        assert!(runtime.find("sidebar").is_none());
        click(&mut runtime, "show-chats");
        assert!(runtime.find("sidebar").is_some());
        click(&mut runtime, "hide-activity");
        assert!(runtime.find("activity").is_none());
        click(&mut runtime, "show-activity");
        assert!(runtime.find("activity").is_some());
        click(&mut runtime, "new-chat");
        let active = runtime.state.active;
        assert_ne!(active, original);
        click(&mut runtime, "message-input");
        assert!(runtime.state.current().draft.focused);
        key(&mut runtime, Key::Text("   ".into()));
        assert_eq!(runtime.state.current().draft.text, "   ");
        key(&mut runtime, Key::Enter);
        assert!(runtime.state.current().messages.is_empty());

        key(&mut runtime, Key::Text("draft an update".into()));
        assert_eq!(runtime.state.current().draft.text, "   draft an update");
        // Larger accessible history rows can place the original chat below
        // the viewport. Scroll the actual history panel before pointer selection.
        let (x, y) = runtime.find("history-scroll").expect("history viewport");
        runtime.wheel(x, y, -1000.0);
        for _ in 0..30 {
            runtime.frame(1.0 / 60.0);
        }
        click(&mut runtime, &format!("conversation-{original}"));
        assert_eq!(runtime.state.active, original);
        assert!(runtime.state.current().draft.text.is_empty());
        runtime.wheel(x, y, 1000.0);
        for _ in 0..30 {
            runtime.frame(1.0 / 60.0);
        }
        click(&mut runtime, &format!("conversation-{active}"));
        assert_eq!(runtime.state.active, active);
        assert_eq!(runtime.state.current().draft.text, "   draft an update");

        click(&mut runtime, "message-input");
        key(&mut runtime, Key::Enter);
        let conversation = runtime.state.current();
        assert!(conversation.draft.text.is_empty());
        assert_eq!(conversation.title, "draft an update");
        assert_eq!(conversation.messages.len(), 2);
        assert_eq!(conversation.messages[1].role, Role::Assistant);
        assert!(conversation.messages[1].body.contains("first draft"));
        assert_eq!(
            runtime.state.conversations[original].messages.len(),
            original_message_count
        );

        click(&mut runtime, "message-input");
        key(&mut runtime, Key::Text("explore an idea".into()));
        click(&mut runtime, "send");
        assert_eq!(runtime.state.current().messages.len(), 4);
        assert!(runtime.state.current().draft.text.is_empty());
    }

    #[test]
    fn starter_prompt_and_appearance_use_the_normal_controls() {
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut runtime = super::boxed_test_runtime(State::default(), view, (640.0, 900.0), env);
        runtime.frame(0.0);
        click(&mut runtime, "app-menu");
        click(&mut runtime, "menu-settings");
        click(&mut runtime, "appearance-dark");
        assert_eq!(runtime.state.appearance, Appearance::Dark);
        click(&mut runtime, "appearance-system");
        assert_eq!(runtime.state.appearance, Appearance::System);
        click(&mut runtime, "dialog-cancel");
        click(&mut runtime, "show-chats");
        assert!(runtime.find("history-search").is_some());
        assert!(runtime.find("message-input").is_none());
        assert!(runtime.find("show-chats").is_none());
        // Scrim is full-screen; its center sits under the 0.82-width
        // drawer, so dismiss via the exposed right strip.
        runtime.pointer_move(620.0, 450.0);
        runtime.pointer_down(620.0, 450.0);
        runtime.pointer_up(620.0, 450.0);
        runtime.frame(1.0 / 60.0);
        click(&mut runtime, "mobile-profile");
        assert!(runtime.find("activity").is_some());
        click(&mut runtime, "show-chats");
        click(&mut runtime, "new-chat");
        click(&mut runtime, "starter-0");
        assert_eq!(runtime.state.current().messages[0].role, Role::User);
        assert!(
            runtime.state.current().messages[1]
                .body
                .contains("three-part outline")
        );
    }

    #[test]
    fn history_search_rename_delete_confirmation_and_settings_work() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1024.0, 2400.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "history-search");
        key(&mut runtime, Key::Text("update".into()));
        assert!(runtime.find("conversation-2").is_none());
        click(&mut runtime, "conversation-1");

        click(&mut runtime, "history-menu");
        click(&mut runtime, "rename-chat");
        click(&mut runtime, "rename-input");
        key(&mut runtime, Key::End);
        key(&mut runtime, Key::Text(" revision".into()));
        key(&mut runtime, Key::Enter);
        assert_eq!(
            runtime.state.current().title,
            "Draft a project update revision"
        );

        let count = runtime.state.conversations.len();
        click(&mut runtime, "history-menu");
        click(&mut runtime, "delete-chat");
        click(&mut runtime, "dialog-cancel");
        assert_eq!(runtime.state.conversations.len(), count);
        click(&mut runtime, "history-menu");
        click(&mut runtime, "delete-chat");
        click(&mut runtime, "confirm-delete");
        assert_eq!(runtime.state.conversations.len(), count - 1);

        click(&mut runtime, "settings");
        click(&mut runtime, "provider-settings");
        click(&mut runtime, "provider-live");
        assert!(!runtime.state.settings.live);
        click(&mut runtime, "provider-model");
        key(&mut runtime, Key::Text("test-model".into()));
        click(&mut runtime, "save-settings");
        assert!(!runtime.state.provider.live);
        assert_eq!(runtime.state.provider.model, "test-model");
    }
    #[test]
    fn workspace_tasks_and_content_search_work_through_native_controls() {
        use crate::workspace::Section;
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "goals");
        click(&mut runtime, "open-local-tasks");
        assert_eq!(runtime.state.section, Some(Section::Tasks));
        click(&mut runtime, "workspace-input");
        key(&mut runtime, Key::Text("Water basil".into()));
        click(&mut runtime, "workspace-add");
        assert_eq!(runtime.state.workspace_items[0].body, "Water basil");
        click(&mut runtime, "workspace-toggle-1");
        assert!(runtime.state.workspace_items[0].done);
        click(&mut runtime, "workspace-delete-1");
        assert!(runtime.state.workspace_items.is_empty());
        click(&mut runtime, "global-search");
        click(&mut runtime, "global-search-input");
        key(&mut runtime, Key::Text("keep the walkway clear".into()));
        assert!(runtime.find("search-result-2").is_some());
        click(&mut runtime, "search-result-2");
        assert_eq!(runtime.state.active, 2);
        assert!(runtime.state.section.is_none());
        click(&mut runtime, "main-chat");
        assert_eq!(runtime.state.current().title, "Main chat");
        click(&mut runtime, "channel-garden");
        assert_eq!(runtime.state.current().title, "Garden club");
        // F11: external channel transcript is view-only, no live composer.
        assert!(runtime.find("channel-view-only").is_some());
        assert!(runtime.find("channel-composer-disabled").is_some());
        assert!(runtime.find("message-input").is_none());
    }
    #[test]
    fn message_actions_and_attachment_draft_are_local_and_functional() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "message-3-reaction");
        assert!(runtime.state.current().messages[3].reacted);
        click(&mut runtime, "message-3-more");
        assert!(runtime.find("message-collect").is_some());
        click(&mut runtime, "message-collect");
        assert_eq!(runtime.state.workspace_items.len(), 1);
        click(&mut runtime, "message-3-reply");
        assert_eq!(runtime.state.current().reply_to, Some(3));
        assert!(runtime.find("reply-preview").is_some());
        key(&mut runtime, Key::Text("Thanks".into()));
        assert_eq!(runtime.state.current().draft.text, "Thanks");
        let path =
            std::env::temp_dir().join(format!("stillroom-attach-{}.txt", std::process::id()));
        std::fs::write(&path, "Local text fixture").unwrap();
        let chat = runtime.state.current().id;
        runtime.state.attach_text_file(chat, &path);
        std::fs::remove_file(path).unwrap();
        assert!(
            runtime
                .state
                .current()
                .draft
                .text
                .contains("Local text fixture")
        );
        assert_eq!(runtime.state.current().messages.len(), 4);
    }
    #[test]
    fn reference_pages_profile_and_goal_flows_are_reachable() {
        use crate::workspace::Section;
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "feed");
        assert_eq!(runtime.state.section, Some(Section::Feed));
        assert!(runtime.find("feed-generate").is_some());
        click(&mut runtime, "feed-generate");
        assert_eq!(runtime.state.feed_generation, 1);
        click(&mut runtime, "ideas");
        assert!(runtime.find("workspace-ideas").is_some());
        click(&mut runtime, "goals");
        click(&mut runtime, "goal-category-0");
        click(&mut runtime, "goal-input");
        key(&mut runtime, Key::Text("Walk each morning".into()));
        click(&mut runtime, "goal-save");
        assert!(
            runtime
                .state
                .workspace_items
                .iter()
                .any(|i| i.section == Section::Goals && i.body.contains("Walk each morning"))
        );
        click(&mut runtime, "spaces");
        click(&mut runtime, "artifact-0");
        assert_eq!(runtime.state.section, Some(Section::Artifact));
        click(&mut runtime, "artifact-back");
        assert_eq!(runtime.state.section, Some(Section::Spaces));
        click(&mut runtime, "rail-avatar");
        click(&mut runtime, "avatar-name");
        click(&mut runtime, "profile-name-input");
        key(&mut runtime, Key::Home);
        key(&mut runtime, Key::Text("My ".into()));
        click(&mut runtime, "profile-name-save");
        assert!(runtime.state.profile.name.contains("My "));
        click(&mut runtime, "activity-tab-3");
        assert!(runtime.find("create-email").is_some());
    }
    #[test]
    fn reply_is_sent_with_original_reference_and_avatar_studio_saves() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "message-3-reply");
        assert_eq!(runtime.state.current().reply_to, Some(3));
        runtime.frame(0.25);
        click(&mut runtime, "cancel-reply");
        assert_eq!(runtime.state.current().reply_to, None);
        click(&mut runtime, "message-3-more");
        click(&mut runtime, "message-reply");
        key(&mut runtime, Key::Text("That sounds good".into()));
        key(&mut runtime, Key::Enter);
        assert_eq!(runtime.state.current().messages[4].body, "That sounds good");
        assert_eq!(runtime.state.current().messages[4].reply_to, Some(3));
        assert_eq!(runtime.state.current().reply_to, None);
        click(&mut runtime, "rail-avatar");
        click(&mut runtime, "avatar-change");
        click(&mut runtime, "avatar-shape-7");
        click(&mut runtime, "avatar-color-5");
        let first = runtime.state.avatar_studio.bytes.clone();
        click(&mut runtime, "avatar-tab-1");
        click(&mut runtime, "avatar-variation");
        assert_ne!(runtime.state.avatar_studio.bytes, first);
        click(&mut runtime, "avatar-studio-done");
        assert_eq!(
            runtime.state.profile.bytes.len(),
            crate::profile::AVATAR_BYTES
        );
        assert!(
            runtime
                .state
                .profile
                .character
                .is_some_and(|selection| selection.is_v1_preset())
        );
    }
    #[test]
    fn avatar_picker_keyboard_selection_and_legacy_note() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "rail-avatar");
        click(&mut runtime, "avatar-change");
        // Presets are radios with descriptive names; Enter selects by keyboard.
        runtime.focus_by_role("radio", "Frog character preset");
        key(&mut runtime, Key::Enter);
        assert_eq!(runtime.state.avatar_studio.shape, 7);
        // Selected state is conveyed in the accessible name, not color alone.
        runtime.focus_by_role("radio", "Frog character preset, selected");
        runtime.focus_by_role("radio", "Coral color");
        key(&mut runtime, Key::Enter);
        assert_eq!(runtime.state.avatar_studio.color, 2);
        runtime.focus_by_role("radio", "Coral color, selected");
        // A saved legacy character is announced as kept, by name (fresh
        // runtime, as after a restart with a legacy selection saved).
        let mut legacy_state = State::default();
        legacy_state.profile.character = Some(crate::avatar3d::Selection { shape: 8, color: 0 });
        legacy_state.open_avatar_studio();
        assert_eq!(legacy_state.avatar_studio.shape, 8);
        let mut legacy =
            super::boxed_test_runtime(legacy_state, view, (1440.0, 900.0), Env::new(false, 1.0));
        legacy.frame(0.0);
        assert!(
            legacy.find("avatar-legacy-note").is_some()
                || !legacy
                    .find_all_by_role(
                        "status",
                        &format!(
                            "Saved legacy character {} is kept until you choose a preset.",
                            crate::profile::SHAPES[8]
                        ),
                    )
                    .is_empty(),
            "legacy note not rendered"
        );
    }
    #[test]
    fn avatar_studio_checked_radios_done_enter_space_and_focus_return() {
        use rune::accesskit::{Role, Toggled};
        // Exactly one checked radio per group, consistent with the name.
        let assert_checked = |runtime: &Runtime<State>| {
            let tree = runtime.accessibility_tree();
            let radios: Vec<_> = tree
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.role() == Role::RadioButton)
                .collect();
            assert_eq!(radios.len(), 16, "4 presets + 8 colors + 4 poses");
            let checked: Vec<_> = radios
                .iter()
                .filter(|n| n.toggled() == Some(Toggled::True))
                .collect();
            assert_eq!(
                checked.len(),
                3,
                "one preset + one color + one pose checked: {radios:?}"
            );
            for n in &radios {
                let selected_name = n.label().is_some_and(|l| l.ends_with(", selected"));
                assert_eq!(
                    selected_name,
                    n.toggled() == Some(Toggled::True),
                    "name/state mismatch for {:?}",
                    n.label()
                );
                assert!(
                    n.toggled().is_some(),
                    "radio without checked state: {:?}",
                    n.label()
                );
            }
        };
        let focused_label = |runtime: &Runtime<State>| {
            let tree = runtime.accessibility_tree();
            tree.nodes
                .iter()
                .find(|(id, _)| *id == tree.focus)
                .and_then(|(_, n)| n.label().map(str::to_owned))
        };
        for width in [390.0, 1440.0] {
            for done_key in [Key::Enter, Key::Text(" ".into())] {
                let mut state = State::default();
                state.profile.character = Some(crate::avatar3d::Selection { shape: 1, color: 0 });
                state.open_profile();
                state.open_avatar_studio();
                let mut runtime =
                    super::boxed_test_runtime(state, view, (width, 900.0), Env::new(false, 1.0));
                runtime.frame(0.0);
                assert_checked(&runtime);
                runtime.focus_by_role("radio", "Frog character preset");
                key(&mut runtime, Key::Enter);
                assert_eq!(runtime.state.avatar_studio.shape, 7);
                runtime.focus_by_role("radio", "Orange color");
                key(&mut runtime, Key::Enter);
                assert_eq!(runtime.state.avatar_studio.color, 3);
                assert_checked(&runtime);
                runtime.focus_by_role("button", "Done");
                key(&mut runtime, done_key);
                assert!(
                    runtime.state.dialog != crate::app::Dialog::AvatarStudio,
                    "Done must close at width {width}"
                );
                assert_eq!(
                    runtime.state.profile.character,
                    Some(crate::avatar3d::Selection { shape: 7, color: 3 }),
                    "Done must persist exactly the draft at width {width}"
                );
                assert_eq!(
                    focused_label(&runtime).as_deref(),
                    Some("Edit avatar"),
                    "focus must return to the launcher at width {width}"
                );
            }
            // Cancel: Enter closes without persisting, focus returns.
            let mut state = State::default();
            state.profile.character = Some(crate::avatar3d::Selection { shape: 1, color: 0 });
            state.open_profile();
            state.open_avatar_studio();
            let mut runtime =
                super::boxed_test_runtime(state, view, (width, 900.0), Env::new(false, 1.0));
            runtime.frame(0.0);
            runtime.focus_by_role("radio", "Frog character preset");
            key(&mut runtime, Key::Enter);
            runtime.focus_by_role("button", "Cancel avatar editing");
            key(&mut runtime, Key::Enter);
            assert!(runtime.state.dialog != crate::app::Dialog::AvatarStudio);
            assert_eq!(
                runtime.state.profile.character,
                Some(crate::avatar3d::Selection { shape: 1, color: 0 }),
                "Cancel must not persist at width {width}"
            );
            assert_eq!(focused_label(&runtime).as_deref(), Some("Edit avatar"));
        }
    }
    #[test]
    fn avatar_studio_touch44_and_escape_focus_return() {
        for width in [390.0, 1440.0] {
            let mut state = State::default();
            state.open_profile();
            state.open_avatar_studio();
            let mut runtime =
                super::boxed_test_runtime(state, view, (width, 1600.0), Env::new(false, 1.0));
            runtime.on_key = Some(State::on_key);
            runtime.frame(0.0);
            let assert44 = |runtime: &Runtime<State>, keys: &[&str]| {
                for key in keys {
                    let rect = runtime
                        .elements()
                        .iter()
                        .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                        .map(|e| e.rect)
                        .next()
                        .unwrap_or_else(|| panic!("missing {key} at {width}"));
                    assert!(
                        rect[2] >= 44.0 && rect[3] >= 44.0,
                        "{key} touch target at {width}: {rect:?}"
                    );
                }
            };
            assert44(
                &runtime,
                &[
                    "avatar-tab-0",
                    "avatar-tab-1",
                    "avatar-tab-2",
                    "studio-reset",
                    "avatar-color-0",
                    "avatar-color-7",
                    "avatar-motion",
                    "avatar-studio-cancel",
                    "avatar-studio-done",
                ],
            );
            for prefix in ["avatar-shape-", "avatar-pose-"] {
                let rects: Vec<_> = runtime
                    .elements()
                    .iter()
                    .filter(|e| {
                        e.key.as_deref().is_some_and(|k| k.starts_with(prefix)) && !e.exiting
                    })
                    .map(|e| e.rect)
                    .collect();
                assert_eq!(rects.len(), 4, "{prefix} count at {width}");
                for rect in rects {
                    assert!(
                        rect[2] >= 44.0 && rect[3] >= 44.0,
                        "{prefix} touch target at {width}: {rect:?}"
                    );
                }
            }
            click(&mut runtime, "avatar-tab-1");
            assert44(&runtime, &["avatar-variation"]);
            click(&mut runtime, "avatar-tab-2");
            assert44(&runtime, &["avatar-upload"]);
            // Escape closes the studio and returns focus to the launcher,
            // matching Done/Cancel (AT-measured gap: focus hit the frame).
            runtime.focus_by_role("button", "Done");
            key(&mut runtime, Key::Escape);
            assert!(
                runtime.state.dialog != crate::app::Dialog::AvatarStudio,
                "Escape must close studio at {width}"
            );
            assert!(
                runtime
                    .elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("edit-avatar") && e.focused && !e.exiting),
                "Escape must restore focus to Edit avatar at {width}"
            );
        }
    }
    #[test]
    fn shortcuts_panel_opens_from_menu_and_settings_and_dismisses() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "app-menu");
        click(&mut runtime, "menu-shortcuts");
        assert!(runtime.find("shortcuts-panel").is_some());
        click(&mut runtime, "shortcuts-close");
        assert!(runtime.state.dialog == crate::app::Dialog::None);
        click(&mut runtime, "settings");
        click(&mut runtime, "settings-shortcuts");
        assert!(runtime.find("shortcuts-panel").is_some());
        click(&mut runtime, "shortcuts-close");
        assert!(runtime.find("settings-page").is_some());
    }
    #[test]
    fn shortcut_keys_route_to_search_new_chat_send_and_escape() {
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.on_key = Some(State::on_key);
        runtime.frame(0.0);
        let count = runtime.state.conversations.len();
        runtime.key(KeyEvent {
            key: Key::Command('f'),
            mods: Mods::CMD,
        });
        runtime.frame(0.0);
        assert!(runtime.find("global-search-input").is_some());
        key(&mut runtime, Key::Text("garden".into()));
        assert_eq!(runtime.state.search.text, "garden");
        key(&mut runtime, Key::Escape);
        assert!(runtime.state.section.is_none());
        runtime.key(KeyEvent {
            key: Key::Command('n'),
            mods: Mods::CMD,
        });
        runtime.frame(0.0);
        assert_eq!(runtime.state.conversations.len(), count + 1);
        key(&mut runtime, Key::Text("Hello".into()));
        key(&mut runtime, Key::Enter);
        assert_eq!(runtime.state.current().messages[0].body, "Hello");
        runtime.key(KeyEvent {
            key: Key::Command('k'),
            mods: Mods::CMD,
        });
        runtime.frame(0.0);
        assert!(runtime.find("global-search-input").is_some());
        key(&mut runtime, Key::Escape);
        runtime.key(KeyEvent {
            key: Key::Command('/'),
            mods: Mods::CMD,
        });
        runtime.frame(0.0);
        assert!(runtime.find("shortcuts-panel").is_some());
        assert!(runtime
            .elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shortcuts-close") && e.rect[3] >= 44.0));
        key(&mut runtime, Key::Escape);
        assert!(runtime.state.dialog == crate::app::Dialog::None);
        runtime.key(KeyEvent {
            key: Key::Command(','),
            mods: Mods::CMD,
        });
        runtime.frame(0.0);
        assert!(runtime.state.dialog == crate::app::Dialog::Settings);
    }
    #[test]
    fn bots_create_switch_computer_and_separate_chats() {
        use crate::app::Dialog;
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "bots");
        assert!(runtime.find("bot-directory").is_some());
        click(&mut runtime, "create-bot");
        click(&mut runtime, "bot-name");
        key(&mut runtime, Key::Text("Research bot".into()));
        click(&mut runtime, "bot-instructions");
        key(&mut runtime, Key::Text("Collect useful reading".into()));
        click(&mut runtime, "save-bot");
        assert_eq!(runtime.state.active_bot_id(), 1);
        assert_eq!(runtime.state.profile.name, "Research bot");
        click(&mut runtime, "bot-computer-card");
        assert!(runtime.find("bot-computer").is_some());
        click(&mut runtime, "bot-back");
        assert!(runtime.state.dialog == Dialog::BotDetails);
        click(&mut runtime, "bot-notifications");
        assert!(runtime.state.bots[1].notifications);
        click(&mut runtime, "bot-routine");
        click(&mut runtime, "routine-input");
        key(&mut runtime, Key::Text("Morning reading".into()));
        click(&mut runtime, "routine-save");
        assert_eq!(runtime.state.bots[1].routine, "Morning reading");
        click(&mut runtime, "bot-chat");
        assert_eq!(runtime.state.current().bot_id, 1);
        assert!(runtime.state.current().messages.is_empty());
        assert!(runtime.find("conversation-2").is_none());
        click(&mut runtime, "bots");
        click(&mut runtime, "bot-0");
        assert_eq!(runtime.state.active_bot_id(), 0);
        assert_eq!(runtime.state.profile.name, "T.A.R.A");
        click(&mut runtime, "bot-back");
        click(&mut runtime, "bot-1");
        assert_eq!(runtime.state.profile.name, "Research bot");
    }
    #[test]
    fn integration_setup_controls_are_explicit_and_return_to_chat() {
        use crate::app::Dialog;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        for (key_id, expected) in [
            ("call-control", Dialog::CallPreview),
            ("invite-control", Dialog::InvitePreview),
            ("voice-control", Dialog::VoicePreview),
        ] {
            click(&mut r, key_id);
            assert!(r.state.dialog == expected);
            r.frame(0.35);
            click(&mut r, "dialog-cancel");
            assert!(r.state.dialog == Dialog::None);
        }
    }
    #[test]
    fn feed_and_spaces_cross_screen_workflows() {
        use crate::workspace::Section;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        click(&mut r, "feed");
        click(&mut r, "feed-like-0");
        assert!(r.state.feed_liked.contains(&0));
        click(&mut r, "feed-edit");
        r.state.feed_draft.replace_text("Gardening");
        r.frame(0.0);
        click(&mut r, "feed-prompt-save");
        assert_eq!(r.state.feed_prompt.text, "Gardening");
        click(&mut r, "feed-discuss-0");
        assert!(r.state.current().draft.text.starts_with("Let's discuss:"));
        click(&mut r, "spaces");
        click(&mut r, "create-space");
        click(&mut r, "space-name");
        key(&mut r, Key::Text("QA workspace".into()));
        click(&mut r, "space-save");
        let id = r
            .state
            .workspace_items
            .iter()
            .find(|i| i.section == Section::Spaces && i.body == "QA workspace")
            .unwrap()
            .id;
        click(&mut r, &format!("custom-space-{id}"));
        assert_eq!(r.state.section, Some(Section::Artifact));
        assert_eq!(r.state.artifact_title, "QA workspace");
        click(&mut r, "artifact-back");
        click(&mut r, "space-select");
        click(&mut r, "artifact-0");
        assert_eq!(r.state.selected_spaces.len(), 1);
        click(&mut r, "space-select");
        assert!(r.state.selected_spaces.is_empty());
    }
    #[test]
    fn agent_builder_native_review_and_confirmation() {
        use crate::app::Dialog;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 1200.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        click(&mut r, "bots");
        click(&mut r, "agent-builder-open");
        assert!(r.state.dialog == Dialog::AgentBuilder);
        let before = r.state.bots.len();
        r.state.agent_builder.name.replace_text("QA specialist");
        r.state
            .agent_builder
            .objective
            .replace_text("Review fixture records");
        r.state
            .agent_builder
            .instructions
            .replace_text("Cite each record.");
        r.frame(0.0);
        click(&mut r, "agent-builder-review");
        assert!(r.state.dialog == Dialog::AgentBuilderReview);
        assert_eq!(r.state.bots.len(), before);
        click(&mut r, "agent-builder-revise");
        assert!(r.state.dialog == Dialog::AgentBuilder);
        r.state
            .agent_builder
            .objective
            .replace_text("Compare fixture records");
        r.frame(0.0);
        click(&mut r, "agent-builder-review");
        click(&mut r, "agent-builder-confirm");
        assert!(r.state.dialog == Dialog::BotDetails);
        assert_eq!(r.state.bots.len(), before + 1);
        assert_eq!(r.state.profile.name, "QA specialist");
        assert!(
            r.state
                .bots
                .last()
                .unwrap()
                .instructions
                .contains("Compare fixture records")
        );
        assert!(r.state.runs.is_empty());
    }
    #[test]
    fn bot_edit_return_and_new_conversation_stays_in_bot() {
        use crate::app::Dialog;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.state.bot_name.replace_text("QA bot");
        r.state.create_bot();
        r.frame(0.0);
        click(&mut r, "bot-edit");
        r.state.bot_name.replace_text("Renamed bot");
        r.state
            .bot_instructions
            .replace_text("Research and summarize");
        r.frame(0.0);
        click(&mut r, "save-bot");
        assert_eq!(r.state.bots[1].instructions, "Research and summarize");
        assert!(r.state.dialog == Dialog::BotDetails);
        assert_eq!(r.state.profile.name, "Renamed bot");
        click(&mut r, "bot-chat");
        r.state.new_conversation();
        assert_eq!(r.state.current().bot_id, 1);
        r.state.choose_bot(0);
        assert_eq!(r.state.profile.name, "T.A.R.A");
        r.state.choose_bot(1);
        assert_eq!(r.state.profile.name, "Renamed bot");
    }
    #[test]
    fn computer_returns_to_the_origin_and_bot_library_routes() {
        use crate::app::Dialog;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        click(&mut r, "bot-computer-card");
        assert!(r.state.dialog == Dialog::BotComputer);
        click(&mut r, "bot-back");
        assert!(r.state.dialog == Dialog::None);
        click(&mut r, "bots");
        click(&mut r, "bot-0");
        click(&mut r, "bot-tab-1");
        assert!(r.state.bot_library);
        let idx = r.state.conversations.len() - 1;
        click(&mut r, &format!("bot-library-{idx}"));
        assert!(r.state.dialog == Dialog::None);
    }
    #[test]
    fn feed_and_idea_actions_preserve_source_and_open_drafts() {
        use crate::workspace::Section;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        click(&mut r, "feed");
        click(&mut r, "feed-save-0");
        assert!(
            r.state
                .workspace_items
                .iter()
                .any(|i| i.section == Section::Collections)
        );
        click(&mut r, "ideas");
        click(&mut r, "idea-save-0-0");
        assert!(
            r.state
                .workspace_items
                .iter()
                .any(|i| i.section == Section::Ideas)
        );
        click(&mut r, "idea-discuss-0-0");
        assert!(r.state.current().draft.text.starts_with("Let's discuss:"));
    }
    #[test]
    fn duplicate_space_is_rejected_without_losing_previous_items() {
        use crate::workspace::Section;
        let mut s = State::default();
        s.open_section(Section::Spaces);
        s.begin_space();
        s.workspace_input.replace_text("My notes");
        s.finish_space();
        s.begin_space();
        s.workspace_input.replace_text("my notes");
        s.finish_space();
        assert_eq!(
            s.workspace_items
                .iter()
                .filter(|i| i.section == Section::Spaces)
                .count(),
            1
        );
        assert!(s.settings_error.is_some());
    }
    #[test]
    fn semantic_controls_across_all_suggestion_categories() {
        use crate::workspace::Section;
        use rune::accesskit::Action;
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 4200.0),
            Env::new(false, 1.0),
        );
        r.state.open_section(Section::Ideas);
        r.frame(0.0);
        for group in 0..5 {
            for item in 0..3 {
                let selector = format!("idea-save-{group}-{item}");
                assert!(
                    r.accessibility_action(&selector, Action::Click, None),
                    "{selector}"
                );
                r.frame(0.0);
            }
        }
        assert_eq!(
            r.state
                .workspace_items
                .iter()
                .filter(|i| i.section == Section::Ideas)
                .count(),
            15
        );
        // Fresh runtime: ensure each page has its own semantic layout and frame.
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 4200.0),
            Env::new(false, 1.0),
        );
        r.state.open_section(Section::Feed);
        r.frame(0.0);
        for item in 0..5 {
            click(&mut r, &format!("feed-save-{item}"));
            click(&mut r, &format!("feed-like-{item}"));
        }
        assert_eq!(
            r.state
                .workspace_items
                .iter()
                .filter(|i| i.section == Section::Collections)
                .count(),
            5
        );
        assert_eq!(r.state.feed_liked.len(), 5);
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 4200.0),
            Env::new(false, 1.0),
        );
        r.state.open_section(Section::Goals);
        r.frame(0.0);
        for category in 0..7 {
            assert!(r.accessibility_action(
                &format!("goal-category-{category}"),
                Action::Click,
                None
            ));
            r.frame(0.0);
            r.state
                .workspace_input
                .replace_text(format!("Goal {category}"));
            r.frame(0.0);
            assert!(r.accessibility_action("goal-save", Action::Click, None));
            r.frame(0.0);
        }
        let ids: Vec<i64> = r
            .state
            .workspace_items
            .iter()
            .filter(|i| i.section == Section::Goals)
            .map(|i| i.id)
            .collect();
        assert_eq!(ids.len(), 7);
        for id in ids {
            assert!(r.accessibility_action(&format!("goal-toggle-{id}"), Action::Click, None));
            r.frame(0.0);
            assert!(
                r.state
                    .workspace_items
                    .iter()
                    .find(|i| i.id == id)
                    .unwrap()
                    .done
            );
            assert!(r.accessibility_action(&format!("goal-remove-{id}"), Action::Click, None));
            r.frame(0.0);
        }
        assert!(
            !r.state
                .workspace_items
                .iter()
                .any(|i| i.section == Section::Goals)
        );
    }
    #[test]
    fn marketplace_review_cancel_filter_and_import() {
        use crate::{app::Dialog, catalog::catalog};
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        let count = r.state.bots.len();
        let chat_count = r.state.conversations.len();
        click(&mut r, "bots");
        click(&mut r, "open-marketplace");
        assert!(r.find("marketplace-page").is_some());
        // Import cannot occur without the matching review state.
        r.state.import_template(0);
        assert_eq!(r.state.bots.len(), count);
        click(&mut r, "catalog-next");
        assert_eq!(r.state.catalog_page, 1);
        click(&mut r, "catalog-previous");
        assert_eq!(r.state.catalog_page, 0);
        click(&mut r, "catalog-agent-0");
        assert!(r.state.dialog == Dialog::TemplateReview(0));
        assert_eq!(r.state.bots.len(), count);
        r.state.import_template(1);
        assert_eq!(r.state.bots.len(), count);
        click(&mut r, "catalog-back");
        assert_eq!(r.state.bots.len(), count);
        click(&mut r, "catalog-divisions");
        click(&mut r, "division-engineering");
        assert_eq!(r.state.catalog_division.as_deref(), Some("engineering"));
        click(&mut r, "catalog-search");
        key(&mut r, Key::Text("AI Engineer".into()));
        let results = catalog().matching(&r.state.catalog_query.text, Some("engineering"));
        assert!(!results.is_empty());
        let index = results[0];
        r.frame(0.35);
        click(&mut r, &format!("catalog-agent-{index}"));
        assert!(
            r.state.dialog == Dialog::TemplateReview(index),
            "wrong review opened"
        );
        r.frame(0.35);
        click(&mut r, "catalog-import");
        assert!(
            r.state.dialog == Dialog::BotDetails,
            "import error {:?}",
            r.state.settings_error
        );
        assert_eq!(r.state.bots.len(), count + 1);
        assert_eq!(r.state.conversations.len(), chat_count + 1);
        assert_eq!(r.state.current().bot_id, r.state.bots.last().unwrap().id);
        assert!(r.state.current().messages.is_empty());
        assert_eq!(
            r.state.bots.last().unwrap().instructions,
            catalog().templates[index].imported_instructions().trim()
        );
        r.state.import_template(index);
        assert_eq!(r.state.bots.len(), count + 1);
    }
    #[test]
    fn native_appearance_controls_update_preview_and_reset() {
        use crate::theme::{AvatarBackdrop, AvatarScale, ChatPalette, Presentation};
        use rune::accesskit::Action;
        for width in [390., 1440.] {
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, 900.),
                Env::new(false, 1.),
            );
            r.state.open_settings();
            r.frame(0.);
            assert!(r.accessibility_action("settings-appearance", Action::Click, None));
            r.frame(0.);
            for key in [
                "palette-violet",
                "avatar-scale-large",
                "avatar-backdrop-warm",
            ] {
                assert!(
                    r.accessibility_action(key, Action::Click, None),
                    "{key} at {width}"
                );
                r.frame(0.);
            }
            assert_eq!(
                r.state.presentation,
                Presentation {
                    palette: ChatPalette::Violet,
                    avatar_scale: AvatarScale::Large,
                    avatar_backdrop: AvatarBackdrop::Warm
                }
            );
            assert!(r.accessibility_action("presentation-reset", Action::Click, None));
            r.frame(0.);
            assert_eq!(r.state.presentation, Presentation::default());
            assert!(r.accessibility_action("settings-subpage-back", Action::Click, None));
            r.frame(0.);
            assert!(r.state.dialog == crate::app::Dialog::Settings);
        }
    }
    #[test]
    fn native_archive_and_restore_work_without_deleting_the_conversation() {
        use rune::accesskit::Action;
        let mut r =
            super::boxed_test_runtime(State::default(), view, (1440., 900.), Env::new(false, 1.));
        r.state.new_conversation();
        r.state.send("Archive UI fixture");
        let id = r.state.current().id;
        let index = r.state.active;
        let count = r.state.current().messages.len();
        r.state.history_menu = true;
        r.frame(0.);
        assert!(r.accessibility_action("archive-chat", Action::Click, None));
        r.frame(0.);
        assert_ne!(r.state.current().id, id);
        assert!(r.state.conversations[index].archived);
        assert!(r.find(&format!("conversation-{index}")).is_none());
        click(&mut r, "settings");
        r.frame(0.35);
        click(&mut r, "settings-data-controls");
        r.frame(0.);
        assert!(r.accessibility_action("data-archived", Action::Click, None));
        r.frame(0.);
        assert!(r.accessibility_action(&format!("restore-chat-{id}"), Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.current().id, id);
        assert_eq!(r.state.current().messages.len(), count);
        assert!(!r.state.current().archived);
    }
    #[test]
    fn mobile_library_and_connector_navigation_and_filtering() {
        use rune::accesskit::Action;
        let mut r =
            super::boxed_test_runtime(State::default(), view, (390., 900.), Env::new(true, 1.));
        r.frame(0.);
        assert!(r.accessibility_action("library", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.section, Some(crate::workspace::Section::Library));
        assert!(r.accessibility_action("library-media", Action::Click, None));
        r.frame(0.);
        assert!(r.state.library_media);
        assert!(r.accessibility_action("library-files", Action::Click, None));
        r.frame(0.);
        assert!(!r.state.library_media);
        assert!(r.accessibility_action("app-menu", Action::Click, None));
        r.frame(0.);
        assert!(r.accessibility_action("menu-connectors", Action::Click, None));
        r.frame(0.);
        assert_eq!(r.state.section, Some(crate::workspace::Section::Connectors));
        assert!(r.accessibility_action("connectors-connected", Action::Click, None));
        r.frame(0.);
        assert!(r.state.connector_connected);
        assert!(r.find("connector-provider").is_none());
        assert!(r.accessibility_action("connectors-available", Action::Click, None));
        r.frame(0.);
        assert!(!r.state.connector_connected);
        assert!(r.find("connector-provider").is_some());
    }
}

#[cfg(test)]
mod intelligence_native_tests {
    use super::*;
    use crate::{app::State, storage::Store};
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    fn click(r: &mut Runtime<State>, key: &str) {
        let (x, y) = r.find(key).unwrap_or_else(|| panic!("missing {key}"));
        r.pointer_move(x, y);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        for _ in 0..3 {
            r.frame(0.1);
        }
    }
    fn type_text(r: &mut Runtime<State>, key: &str, value: &str) {
        click(r, key);
        r.key(KeyEvent {
            key: Key::Text(value.into()),
            mods: Mods::default(),
        });
        r.frame(0.1);
    }
    #[test]
    fn native_identity_soul_memory_search_correct_forget_and_context_trace() {
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 1050.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "activity-tab-2");
        click(&mut r, "identity-soul");
        type_text(&mut r, "soul-field-3", "Patient and precise");
        click(&mut r, "soul-save");
        assert!(r.state.dialog == crate::app::Dialog::None);
        click(&mut r, "identity-soul");
        assert_eq!(r.state.intelligence.fields[3].text, "Patient and precise");
        click(&mut r, "soul-reset");
        click(&mut r, "soul-cancel");
        click(&mut r, "identity-soul");
        assert_eq!(r.state.intelligence.fields[3].text, "Patient and precise");
        click(&mut r, "soul-cancel");
        click(&mut r, "identity-memory");
        type_text(&mut r, "memory-topic", "garden");
        type_text(&mut r, "memory-body", "I grow basil");
        click(&mut r, "memory-save");
        assert_eq!(r.state.intelligence.memories.len(), 1);
        let id = r.state.intelligence.memories[0].id;
        click(&mut r, &format!("memory-{id}-edit"));
        r.state.intelligence.body.replace_text("I grow mint");
        r.frame(0.0);
        click(&mut r, "memory-save");
        assert_eq!(r.state.intelligence.memories[0].revision, 2);
        type_text(&mut r, "memory-search", "mint");
        assert_eq!(r.state.intelligence.memories.len(), 1);
        click(&mut r, &format!("memory-{id}-forget"));
        assert_eq!(r.state.intelligence.memories.len(), 1);
        click(&mut r, "memory-withdraw-confirm");
        assert!(r.state.intelligence.memories.is_empty());
        click(&mut r, "intelligence-back");
        click(&mut r, "identity-context");
        assert!(r.find("context-trace-text").is_some());
    }
    #[test]
    fn frontend6_soul_memory_record_actions_and_export_at_least_44() {
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 2200.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "activity-tab-2");
        click(&mut r, "identity-soul");
        assert!(r.find("soul-export").is_none());
        click(&mut r, "soul-preview");
        assert!(r.find("soul-export").is_some());
        assert!(
            height_of(&r, "Export Markdown") >= 44.0,
            "soul export {}",
            height_of(&r, "Export Markdown")
        );
        click(&mut r, "soul-cancel");
        click(&mut r, "identity-memory");
        type_text(&mut r, "memory-topic", "garden");
        type_text(&mut r, "memory-body", "I grow basil");
        click(&mut r, "memory-save");
        assert_eq!(r.state.intelligence.memories.len(), 1);
        for label in ["Edit", "Review withdrawal", "Preview Markdown"] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} {}",
                height_of(&r, label)
            );
        }
        let id = r.state.intelligence.memories[0].id;
        click(&mut r, &format!("memory-{id}-forget"));
        for label in ["Confirm reviewed withdrawal", "Keep memory"] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} {}",
                height_of(&r, label)
            );
        }
    }
    #[test]
    fn dot_touch_remainder_targets_at_least_44() {
        // Dot rev434 measured undersize: history38, identity links24,
        // memory search28, memory save24 (tab28/soul40 fixed in 8c25472).
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            let tree = r.accessibility_tree();
            // Label text nodes share the control label at text height;
            // the control itself is the tallest node carrying the label.
            tree.nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert!(
            height_of(&r, "Open history") >= 44.0,
            "history {}",
            height_of(&r, "Open history")
        );
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 1050.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "activity-tab-2");
        // Parity100 lane B replaced the Soul/Memory link buttons with
        // reference SOUL/MEMORY cards; the 44px intent now applies to
        // their Open Soul / Open Memory buttons (both .h(44.0)).
        for label in ["Open Soul", "Open Memory"] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} {}",
                height_of(&r, label)
            );
        }
        click(&mut r, "identity-memory");
        // TextInput a11y bounds report the 16px text line, not the
        // control box, so prove field height from stacked centers:
        // 44px field + 12px gap = 56px pitch (was 28 + 12 = 40).
        let (_, search_y) = r.find("memory-search").expect("memory-search");
        let (_, topic_y) = r.find("memory-topic").expect("memory-topic");
        assert!(
            topic_y - search_y >= 50.0,
            "memory search/topic pitch {}",
            topic_y - search_y
        );
        assert!(
            height_of(&r, "Remember") >= 44.0,
            "Remember {}",
            height_of(&r, "Remember")
        );
        for label in [
            "Agent private",
            "Personal private",
            "Suggest from this chat",
            "Stop extraction",
            "Inspect explicit context-grant inventory",
        ] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} {}",
                height_of(&r, label)
            );
        }
    }
    #[test]
    fn feed_discuss_touch_targets_at_least_44() {
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let mut s = State::default();
        s.open_section(crate::workspace::Section::Feed);
        let mut r = super::boxed_test_runtime(s, view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert!(
            height_of(&r, "Discuss") >= 44.0,
            "feed discuss {}",
            height_of(&r, "Discuss")
        );
    }
    #[test]
    fn bot_details_touch_targets_at_least_44() {
        use rune::accesskit::Toggled;
        fn extent_of(r: &Runtime<State>, label: &str, width: bool) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| if width { b.x1 - b.x0 } else { b.y1 - b.y0 })
                .fold(f64::NEG_INFINITY, f64::max)
        }
        fn toggled_of(r: &Runtime<State>, label: &str) -> Option<Toggled> {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.toggled())
                .next()
        }
        let mut s = State::default();
        s.bot_details();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        for label in ["Bot settings", "Edit", "Open chat", "Activity", "Library"] {
            assert!(
                extent_of(&r, label, false) >= 44.0,
                "{label} height {}",
                extent_of(&r, label, false)
            );
        }
        assert!(
            extent_of(&r, "Bot settings", true) >= 44.0,
            "Bot settings width {}",
            extent_of(&r, "Bot settings", true)
        );
        assert_eq!(toggled_of(&r, "Activity"), Some(Toggled::True));
        assert_eq!(toggled_of(&r, "Library"), Some(Toggled::False));
        click(&mut r, "bot-tab-1");
        assert_eq!(toggled_of(&r, "Library"), Some(Toggled::True));
        assert_eq!(toggled_of(&r, "Activity"), Some(Toggled::False));
    }
    #[test]
    fn bot_secondary_touch_targets_at_least_44() {
        fn height_of_key(r: &Runtime<State>, key: &str) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect[3])
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut s = State::default();
        s.bot_details();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        for key in ["bot-soul", "bot-memory", "bot-suggestions"] {
            assert!(
                height_of_key(&r, key) >= 44.0,
                "{key} height {}",
                height_of_key(&r, key)
            );
        }
        let mut s = State::default();
        s.open_bots();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert!(
            height_of_key(&r, "bot-hidden-filter") >= 44.0,
            "bot-hidden-filter height {}",
            height_of_key(&r, "bot-hidden-filter")
        );
    }
    #[test]
    fn settings_secondary_touch_targets_at_least_44() {
        fn height_of_key(r: &Runtime<State>, key: &str) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect[3])
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut s = State::default();
        s.open_settings();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 1600.0), Env::new(false, 1.0));
        r.frame(0.0);
        for key in ["settings-profile", "provider-settings"] {
            assert!(
                height_of_key(&r, key) >= 44.0,
                "{key} height {}",
                height_of_key(&r, key)
            );
        }
    }
    #[test]
    fn settings_honest_rows_52_column_720() {
        fn rect_of_key(r: &Runtime<State>, key: &str) -> [f32; 4] {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect)
                .next()
                .unwrap_or([0.0; 4])
        }
        assert_eq!(crate::theme::SETTINGS_COLUMN, 720.0);
        assert_eq!(crate::theme::SETTINGS_ROW, 52.0);
        let mut s = State::default();
        s.open_settings();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 2600.0), Env::new(false, 1.0));
        r.frame(0.0);
        for key in [
            "settings-appearance",
            "settings-connectors",
            "settings-data-controls",
            "settings-browser-permissions",
            "settings-website-permissions",
            "settings-wallet",
            "settings-secure-store",
            "settings-messaging-channels",
            "settings-devices",
            "settings-notifications",
            "settings-help",
            "settings-legal",
            "settings-general-account",
            "settings-general-usage",
            "settings-permissions",
            "settings-report-issue",
            "settings-app-updates",
            "settings-meta-account",
        ] {
            let rect = rect_of_key(&r, key);
            assert!(rect[3] >= 52.0, "{key} height {}", rect[3]);
            assert!(rect[2] <= 720.0, "{key} width {}", rect[2]);
        }
        let mut s = State::default();
        s.open_data_controls();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 1600.0), Env::new(false, 1.0));
        r.frame(0.0);
        for key in [
            "data-archived",
            "data-import-memory",
            "data-export-information",
            "data-reset-agent",
            "data-reset-confirmation",
            "data-help-improve",
        ] {
            assert!(
                rect_of_key(&r, key)[3] >= 52.0,
                "{key} height {}",
                rect_of_key(&r, key)[3]
            );
        }
        assert!(rect_of_key(&r, "settings-subpage-back")[3] >= 44.0);
    }
    #[test]
    fn browser_permissions_surface_rows_52_fail_closed() {
        fn height_of_key(r: &Runtime<State>, key: &str) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect[3])
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut s = State::default();
        s.dialog = crate::app::Dialog::BotComputer;
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 3200.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert!(r.find("browser-permissions").is_some());
        for key in [
            "browser-extension",
            "browser-perm-read",
            "browser-perm-write",
            "browser-background-sync",
            "browser-clear-cookies",
            "browser-websites",
            "browser-protocol-ssh",
            "browser-protocol-smtp",
            "browser-protocol-tcp-udp",
            "browser-extension-sidebar",
            "browser-extension-approvals",
            "perm-connector-default-some",
            "perm-web-default-always",
        ] {
            assert!(
                height_of_key(&r, key) >= 52.0,
                "{key} height {}",
                height_of_key(&r, key)
            );
        }
    }
    #[test]
    fn call_invite_touch_targets_at_least_44() {
        fn rect_of_key(r: &Runtime<State>, key: &str) -> [f32; 4] {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect)
                .next()
                .unwrap_or([0.0; 4])
        }
        for width in [1440.0, 390.0] {
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, 900.0),
                Env::new(false, 1.0),
            );
            r.frame(0.0);
            for key in ["call-control", "invite-control"] {
                let rect = rect_of_key(&r, key);
                assert!(rect[3] >= 44.0, "{key} width {width} height {}", rect[3]);
                if width < 600.0 {
                    assert!(rect[2] >= 44.0, "{key} width {width} w {}", rect[2]);
                }
            }
        }
    }
    #[test]
    fn appearance_create_touch_targets_at_least_44() {
        fn extent_of_key(r: &Runtime<State>, key: &str, width: bool) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| if width { e.rect[2] } else { e.rect[3] })
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (390.0, 1200.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        r.state.open_settings();
        r.invalidate();
        r.frame(0.0);
        for key in ["appearance-light", "appearance-dark", "appearance-system"] {
            assert!(
                extent_of_key(&r, key, false) >= 44.0,
                "{key} height {}",
                extent_of_key(&r, key, false)
            );
        }
        r.state.open_bots();
        r.invalidate();
        r.frame(0.0);
        assert!(
            extent_of_key(&r, "create-bot", false) >= 44.0,
            "create-bot height {}",
            extent_of_key(&r, "create-bot", false)
        );
        assert!(
            extent_of_key(&r, "create-bot", true) >= 44.0,
            "create-bot width {}",
            extent_of_key(&r, "create-bot", true)
        );
    }
    #[test]
    fn agent_stop_touch_targets_at_least_44() {
        for width in [390.0, 1440.0] {
            let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "tara-g1-stop44-{}-{}",
                width as i64,
                crate::native_session_auth::nonce().unwrap()
            ));
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            let db = dir.join("fixture.sqlite");
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            // Geometry fixture only. Never use this fabricated review as authorization.
            state.agent_stop.review = Some(
                serde_json::from_value(serde_json::json!({
                    "owner": state.active_bot_id(), "chat": state.current().id,
                    "nonce": "geometry-only", "issued": crate::runs::unix_now(), "expires": crate::runs::unix_now() + 300,
                    "targets": [], "stream": null, "pause_revision": 0
                }))
                .unwrap(),
            );
            state.agent_stop.owner = Some(state.active_bot_id());
            state.agent_stop.chat = Some(state.current().id);
            state.show_activity = true;
            state.mobile_pane = crate::app::MobilePane::Activity;
            state.activity_tab = 1;
            let mut r =
                super::boxed_test_runtime(state, view, (width, 5500.0), Env::new(false, 1.0));
            r.invalidate();
            r.frame(0.0);
            for key in [
                "agent-stop-review",
                "agent-stop-confirm",
                "agent-stop-discard",
            ] {
                let rect = r
                    .elements()
                    .iter()
                    .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .map(|e| e.rect)
                    .next()
                    .unwrap_or_else(|| panic!("missing {key} at {width}"));
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} height at {width}: {:?}",
                    rect
                );
            }
            click(&mut r, "agent-stop-discard");
            assert!(r.state.agent_stop.review.is_none());
            drop(r);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    #[test]
    fn profile_escape_and_stop_discard_restore_focus() {
        fn focused(r: &Runtime<State>, k: &str) -> bool {
            r.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(k) && e.focused && !e.exiting)
        }
        for width in [390.0, 1440.0] {
            let mut state = State::default();
            state.show_activity = true;
            state.mobile_pane = crate::app::MobilePane::Activity;
            let mut r =
                super::boxed_test_runtime(state, view, (width, 900.0), Env::new(false, 1.0));
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            click(&mut r, "edit-avatar");
            assert!(
                r.state.dialog == crate::app::Dialog::AvatarMenu,
                "profile menu at {width}"
            );
            r.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            r.frame(0.1);
            assert!(
                r.state.dialog == crate::app::Dialog::None,
                "profile Escape close at {width}"
            );
            assert!(
                focused(&r, "edit-avatar"),
                "profile Escape restore at {width}"
            );
            click(&mut r, "edit-avatar");
            click(&mut r, "avatar-name");
            assert!(
                r.state.dialog == crate::app::Dialog::EditProfile,
                "edit profile at {width}"
            );
            r.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            r.frame(0.1);
            assert!(
                r.state.dialog == crate::app::Dialog::None,
                "edit Escape close at {width}"
            );
            assert!(focused(&r, "edit-avatar"), "edit Escape restore at {width}");
        }
        for width in [390.0, 1440.0] {
            let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "tara-stop-discard-focus-{}-{}",
                width as i64,
                crate::native_session_auth::nonce().unwrap()
            ));
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            let db = dir.join("fixture.sqlite");
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            state.agent_stop.review = Some(
                serde_json::from_value(serde_json::json!({
                    "owner": state.active_bot_id(), "chat": state.current().id,
                    "nonce": "geometry-only", "issued": crate::runs::unix_now(), "expires": crate::runs::unix_now() + 300,
                    "targets": [], "stream": null, "pause_revision": 0
                }))
                .unwrap(),
            );
            state.agent_stop.owner = Some(state.active_bot_id());
            state.agent_stop.chat = Some(state.current().id);
            state.show_activity = true;
            state.mobile_pane = crate::app::MobilePane::Activity;
            state.activity_tab = 1;
            let mut r =
                super::boxed_test_runtime(state, view, (width, 5500.0), Env::new(false, 1.0));
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            click(&mut r, "agent-stop-discard");
            assert!(r.state.agent_stop.review.is_none(), "discard at {width}");
            assert!(
                focused(&r, "agent-stop-review"),
                "discard click restore at {width}"
            );
            drop(r);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }

    #[test]
    fn agent_stop_focus_and_stale_reject_restore_focus() {
        fn focused(r: &Runtime<State>, k: &str) -> bool {
            r.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(k) && e.focused && !e.exiting)
        }
        for width in [390.0, 1440.0] {
            let dir = std::env::temp_dir().canonicalize().unwrap().join(format!(
                "tara-g1-fix1510-{}-{}",
                width as i64,
                crate::native_session_auth::nonce().unwrap()
            ));
            use std::os::unix::fs::DirBuilderExt;
            std::fs::DirBuilder::new().mode(0o700).create(&dir).unwrap();
            let db = dir.join("fixture.sqlite");
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            let bot = state.active_bot_id();
            let chat = state.current().id;
            let propose = |state: &mut State| {
                state
                    .store
                    .as_mut()
                    .unwrap()
                    .intelligence_write(|tx| {
                        crate::runs::insert_proposal(
                            tx,
                            bot,
                            chat,
                            crate::runs::Operation::DraftNote,
                            "Synthetic reviewed work",
                            None,
                        )
                    })
                    .unwrap()
            };
            let queued = propose(&mut state);
            state.show_activity = true;
            state.mobile_pane = crate::app::MobilePane::Activity;
            state.activity_tab = 1;
            let mut r =
                super::boxed_test_runtime(state, view, (width, 5500.0), Env::new(false, 1.0));
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            // Review moves keyboard/AT focus to the safe Discard action.
            click(&mut r, "agent-stop-review");
            assert!(r.state.agent_stop.review.is_some(), "review at {width}");
            assert!(focused(&r, "agent-stop-discard"), "review focus at {width}");
            // Confirm via keyboard; success restores focus to Review.
            r.focus_by_role("button", "Confirm exact agent stop");
            assert!(
                focused(&r, "agent-stop-confirm"),
                "confirm focus at {width}"
            );
            r.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            r.frame(0.1);
            assert!(
                r.state.agent_stop.review.is_none(),
                "confirm clears at {width}"
            );
            assert_eq!(
                r.state
                    .store
                    .as_ref()
                    .unwrap()
                    .runs()
                    .unwrap()
                    .iter()
                    .find(|v| v.id == queued.id)
                    .unwrap()
                    .status,
                crate::runs::Status::Cancelled,
                "queued cancelled at {width}"
            );
            assert!(
                focused(&r, "agent-stop-review"),
                "confirm restore at {width}"
            );
            // Stale review: new own work after review -> confirm rejected,
            // review cleared (not retryable), focus restored, work untouched.
            let stale_target = propose(&mut r.state);
            click(&mut r, "agent-stop-review");
            assert!(
                r.state.agent_stop.review.is_some(),
                "stale review at {width}"
            );
            let _new_work = propose(&mut r.state);
            r.focus_by_role("button", "Confirm exact agent stop");
            r.key(KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            });
            r.frame(0.1);
            assert!(
                r.state.agent_stop.review.is_none(),
                "stale cleared at {width}"
            );
            assert!(
                r.state
                    .agent_stop
                    .notice
                    .as_deref()
                    .is_some_and(|n| n.contains("rejected")),
                "stale notice at {width}: {:?}",
                r.state.agent_stop.notice
            );
            assert_eq!(
                r.state
                    .store
                    .as_ref()
                    .unwrap()
                    .runs()
                    .unwrap()
                    .iter()
                    .find(|v| v.id == stale_target.id)
                    .unwrap()
                    .status,
                crate::runs::Status::AwaitingApproval,
                "stale target untouched at {width}"
            );
            assert!(focused(&r, "agent-stop-review"), "stale restore at {width}");
            drop(r);
            let _ = std::fs::remove_dir_all(&dir);
        }
    }
    #[test]
    fn close_delete_touch_targets_at_least_44() {
        fn extent_of_key(r: &Runtime<State>, key: &str, width: bool) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| if width { e.rect[2] } else { e.rect[3] })
                .fold(f32::NEG_INFINITY, f32::max)
        }
        for width in [390.0, 1440.0] {
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, 2400.0),
                Env::new(false, 1.0),
            );
            r.state.show_activity = true;
            r.state.mobile_pane = crate::app::MobilePane::Activity;
            r.state.edit_profile();
            r.invalidate();
            r.frame(0.0);
            for is_width in [true, false] {
                assert!(
                    extent_of_key(&r, "profile-name-close", is_width) >= 44.0,
                    "profile-name-close {} at {width}: {}",
                    if is_width { "width" } else { "height" },
                    extent_of_key(&r, "profile-name-close", is_width)
                );
            }
            click(&mut r, "profile-name-close");
            assert!(r.find("profile-name-close").is_none());
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, 2400.0),
                Env::new(false, 1.0),
            );
            r.frame(0.0);
            click(&mut r, "goals");
            click(&mut r, "open-local-tasks");
            type_text(&mut r, "workspace-input", "Water basil");
            click(&mut r, "workspace-add");
            assert_eq!(r.state.workspace_items.len(), 1);
            for is_width in [true, false] {
                assert!(
                    extent_of_key(&r, "workspace-delete-1", is_width) >= 44.0,
                    "workspace-delete-1 {} at {width}: {}",
                    if is_width { "width" } else { "height" },
                    extent_of_key(&r, "workspace-delete-1", is_width)
                );
            }
            click(&mut r, "workspace-delete-1");
            assert!(r.state.workspace_items.is_empty());
            assert!(r.find("workspace-delete-1").is_none());
        }
    }
    #[test]
    fn close_toggle_touch_targets_at_least_44() {
        fn height_of_key(r: &Runtime<State>, key: &str) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect[3])
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        click(&mut r, "app-menu");
        click(&mut r, "menu-shortcuts");
        assert!(
            height_of_key(&r, "shortcuts-close") >= 44.0,
            "shortcuts-close height {}",
            height_of_key(&r, "shortcuts-close")
        );
        let mut s = State::default();
        s.bot_details();
        let mut r = super::boxed_test_runtime(s, view, (390.0, 1200.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert!(
            height_of_key(&r, "bot-notifications") >= 44.0,
            "bot-notifications height {}",
            height_of_key(&r, "bot-notifications")
        );
    }
    #[test]
    fn starter_touch_targets_at_least_44() {
        fn height_of_key(r: &Runtime<State>, key: &str) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| e.rect[3])
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut r =
            super::boxed_test_runtime(State::default(), view, (640.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "show-chats");
        click(&mut r, "new-chat");
        for key in ["starter-0", "starter-1", "starter-2"] {
            assert!(
                height_of_key(&r, key) >= 44.0,
                "{key} height {}",
                height_of_key(&r, key)
            );
        }
    }
    #[test]
    fn back_cancel_touch_targets_at_least_44() {
        fn extent_of_key(r: &Runtime<State>, key: &str, width: bool) -> f32 {
            r.elements()
                .iter()
                .filter(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .map(|e| if width { e.rect[2] } else { e.rect[3] })
                .fold(f32::NEG_INFINITY, f32::max)
        }
        let mut r =
            super::boxed_test_runtime(State::default(), view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        r.state.open_bots();
        r.invalidate();
        r.frame(0.0);
        assert!(
            extent_of_key(&r, "bot-back", false) >= 44.0,
            "bot-back height {}",
            extent_of_key(&r, "bot-back", false)
        );
        assert!(
            extent_of_key(&r, "bot-back", true) >= 44.0,
            "bot-back width {}",
            extent_of_key(&r, "bot-back", true)
        );
        r.state.open_settings();
        r.invalidate();
        r.frame(0.0);
        assert!(
            extent_of_key(&r, "dialog-cancel", false) >= 44.0,
            "dialog-cancel height {}",
            extent_of_key(&r, "dialog-cancel", false)
        );
        r.state.close_dialog();
        r.state.open_section(crate::workspace::Section::Search);
        r.invalidate();
        r.frame(0.0);
        assert!(
            extent_of_key(&r, "workspace-back", false) >= 44.0,
            "workspace-back height {}",
            extent_of_key(&r, "workspace-back", false)
        );
        assert!(
            extent_of_key(&r, "workspace-back", true) >= 44.0,
            "workspace-back width {}",
            extent_of_key(&r, "workspace-back", true)
        );
    }
    #[test]
    fn input_touch_targets_at_least_44() {
        // TextInput a11y bounds report the text line (22px), not the
        // control box. Prove 44px height by tapping 21px below center:
        // inside a 44px box (half 22), outside the old 40px box (half 20),
        // then typing must land in the field.
        fn tap_below_center(r: &mut Runtime<State>, key: &str) {
            let (x, y) = r.find(key).unwrap_or_else(|| panic!("missing {key}"));
            r.pointer_move(x, y + 21.0);
            r.pointer_down(x, y + 21.0);
            r.pointer_up(x, y + 21.0);
            for _ in 0..3 {
                r.frame(0.1);
            }
        }
        fn type_now(r: &mut Runtime<State>, value: &str) {
            r.key(KeyEvent {
                key: Key::Text(value.into()),
                mods: Mods::default(),
            });
            r.frame(0.1);
        }
        let mut r =
            super::boxed_test_runtime(State::default(), view, (390.0, 900.0), Env::new(false, 1.0));
        r.frame(0.0);
        tap_below_center(&mut r, "message-input");
        type_now(&mut r, "hi");
        assert_eq!(r.state.current().draft.text, "hi");
        r.state.open_section(crate::workspace::Section::Search);
        r.invalidate();
        r.frame(0.0);
        tap_below_center(&mut r, "global-search-input");
        type_now(&mut r, "ab");
        assert_eq!(r.state.search.text, "ab");
    }
    #[test]
    fn sidebar_touch_targets_at_least_44() {
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let mut r = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 1050.0),
            Env::new(false, 1.0),
        );
        r.frame(0.0);
        for label in ["Main chat", "Garden club"] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} height {}",
                height_of(&r, label)
            );
        }
    }
    #[test]
    fn message_action_menu_touch_targets_at_least_44() {
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let mut runtime = super::boxed_test_runtime(
            State::default(),
            view,
            (1440.0, 900.0),
            Env::new(false, 1.0),
        );
        runtime.frame(0.0);
        click(&mut runtime, "message-3-more");
        for label in [
            "Reply",
            "Copy",
            "React",
            "Save to Collections",
            "Create task",
        ] {
            assert!(
                height_of(&runtime, label) >= 44.0,
                "{label} height {}",
                height_of(&runtime, label)
            );
        }
    }
    #[test]
    fn soul_reference_markdown_toolbar_at_least_44() {
        fn height_of(r: &Runtime<State>, label: &str) -> f64 {
            r.accessibility_tree()
                .nodes
                .iter()
                .map(|(_, n)| n)
                .filter(|n| n.label() == Some(label))
                .filter_map(|n| n.bounds())
                .map(|b| b.y1 - b.y0)
                .fold(f64::NEG_INFINITY, f64::max)
        }
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 1050.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "activity-tab-2");
        click(&mut r, "identity-soul");
        for label in ["Preview", "Reset draft", "Cancel", "Save Soul"] {
            assert!(
                height_of(&r, label) >= 44.0,
                "{label} {}",
                height_of(&r, label)
            );
        }
        // Multiline preview text is not exposed as an a11y label, so
        // prove presence toggling here and Markdown content in the
        // soul_markdown_document unit test / draft below.
        assert!(r.find("soul-preview-text").is_none());
        click(&mut r, "soul-preview");
        assert!(r.find("soul-preview-text").is_some());
        assert!(r.find("soul-preview-title").is_some());
        for i in 0..6 {
            assert!(r.find(&format!("soul-preview-heading-{i}")).is_some());
            assert!(r.find(&format!("soul-preview-body-{i}")).is_some());
        }
        let md = r.state.draft_soul().expect("draft soul").markdown();
        assert!(md.contains("## Role"), "{md}");
        assert!(!md.contains("USER_CONFIGURED_SOUL"), "{md}");
    }
    #[test]
    fn memory_markdown_preview_toggles_exact_record() {
        let s = State::from_store(Store::memory().unwrap()).unwrap();
        let mut r = super::boxed_test_runtime(s, view, (1440.0, 1050.0), Env::new(false, 1.0));
        r.frame(0.0);
        click(&mut r, "activity-tab-2");
        click(&mut r, "identity-memory");
        type_text(&mut r, "memory-topic", "garden");
        type_text(&mut r, "memory-body", "I grow mint");
        click(&mut r, "memory-save");
        assert_eq!(r.state.intelligence.memories.len(), 1);
        let id = r.state.intelligence.memories[0].id;
        assert!(r.find(&format!("memory-{id}-preview-text")).is_none());
        click(&mut r, &format!("memory-{id}-preview"));
        assert!(r.find(&format!("memory-{id}-preview-text")).is_some());
        assert!(r.find(&format!("memory-{id}-preview-title")).is_some());
        assert!(r.find(&format!("memory-{id}-preview-meta")).is_some());
        assert!(r.find(&format!("memory-{id}-preview-body")).is_some());
        assert!(r.find(&format!("memory-{id}-export")).is_some());
        let snapshot = r.state.intelligence.memory_preview.clone().unwrap();
        assert_eq!(snapshot, r.state.intelligence.memories[0]);
        assert!(snapshot.markdown().contains("I grow mint"));
        click(&mut r, &format!("memory-{id}-preview"));
        assert!(r.find(&format!("memory-{id}-preview-text")).is_none());
        assert!(r.state.intelligence.memory_preview.is_none());
    }
    #[test]
    fn app_menu_touch_targets_at_least_44() {
        for (width, height) in [(390.0, 640.0), (390.0, 1200.0), (1440.0, 900.0)] {
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, height),
                Env::new(false, 1.0),
            );
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            click(&mut r, "app-menu");
            for key in [
                "menu-bots",
                "menu-library",
                "menu-spaces",
                "menu-connectors",
                "menu-shortcuts",
                "menu-appearance",
                "menu-settings",
                "menu-close",
            ] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
            click(&mut r, "menu-close");
            assert!(r.state.dialog == crate::app::Dialog::None);
            click(&mut r, "app-menu");
            r.key(KeyEvent {
                key: Key::Escape,
                mods: Mods::default(),
            });
            r.frame(0.0);
            assert!(r.state.dialog == crate::app::Dialog::None);
        }
    }
    #[test]
    fn product_icon_touch_targets_at_least_44() {
        use crate::workspace::Section;
        fn assert_44(r: &Runtime<State>, key: &str, width: f32, height: f32) {
            let rect = r
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| {
                    panic!(
                        "missing {key}; section={:?} keys={:?}",
                        r.state.section,
                        r.elements()
                            .iter()
                            .filter_map(|e| e.key.clone())
                            .collect::<Vec<_>>()
                    )
                })
                .rect;
            assert!(
                rect[2] >= 44.0 && rect[3] >= 44.0,
                "{key} at {width}x{height}: {rect:?}"
            );
            assert!(
                rect[0] >= 0.0
                    && rect[1] >= 0.0
                    && rect[0] + rect[2] <= width
                    && rect[1] + rect[3] <= height,
                "{key} clipped at {width}x{height}: {rect:?}"
            );
        }
        for (width, height) in [(390.0, 4200.0), (1440.0, 4200.0)] {
            let mut r = super::boxed_test_runtime(
                State::default(),
                view,
                (width, height),
                Env::new(false, 1.0),
            );
            r.on_key = Some(State::on_key);
            r.frame(0.0);
            click(&mut r, "feed");
            assert_44(&r, "feed-save-0", width, height);
            assert_44(&r, "feed-like-0", width, height);
            click(&mut r, "feed-like-0");
            assert!(r.state.feed_liked.contains(&0));
            click(&mut r, "feed-save-0");
            assert!(
                r.state
                    .workspace_items
                    .iter()
                    .any(|i| i.section == Section::Collections)
            );
            click(&mut r, "ideas");
            assert_44(&r, "idea-save-0-0", width, height);
            click(&mut r, "idea-save-0-0");
            let id = r
                .state
                .workspace_items
                .iter()
                .find(|i| i.section == Section::Ideas)
                .expect("saved idea")
                .id;
            for _ in 0..4 {
                r.frame(0.1);
            }
            let remove_key = format!("idea-remove-{id}");
            assert_44(&r, &remove_key, width, height);
            click(&mut r, &remove_key);
            assert!(!r.state.workspace_items.iter().any(|i| i.id == id));
            assert!(r.find(&remove_key).is_none());
        }
    }
    #[test]
    fn computer_tool_touch_targets_at_least_44() {
        use crate::app::Dialog;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_computer();
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            assert!(r.state.dialog == Dialog::BotComputer);
            for i in 0..10 {
                let key = format!("computer-tool-{i}");
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[3] >= 44.0,
                    "{key} height at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }
    #[test]
    fn approval_decision_touch_targets_at_least_44() {
        use crate::runs::{Operation, Run, Status};
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            let (bot, chat) = (state.active_bot_id(), state.current().id);
            // Geometry fixture only: synthetic runs, never dispatched or decided.
            for (id, status) in [(9101, Status::AwaitingApproval), (9102, Status::Approved)] {
                state.runs.push(Run {
                    id,
                    bot,
                    chat,
                    operation: Operation::Reason,
                    payload: "synthetic geometry fixture".into(),
                    status,
                    result: None,
                    context: None,
                    error: None,
                    lease_until: None,
                });
            }
            state.show_activity = true;
            state.mobile_pane = crate::app::MobilePane::Activity;
            state.activity_tab = 1;
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.invalidate();
            r.frame(0.0);
            for key in ["run-9101-approve", "run-9101-deny", "run-9102-revoke"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }
    #[test]
    fn custody_prepare_touch_targets_at_least_44() {
        use crate::app::Dialog;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_computer();
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            assert!(r.state.dialog == Dialog::BotComputer);
            for key in [
                "browser-takeover-prepare",
                "browser-resume-prepare",
                "computer-preview",
                "computer-open-fixture",
            ] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }
    #[test]
    fn template6_touch_targets_at_least_44() {
        use crate::app::Dialog;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let db = std::env::temp_dir().join(format!(
                "tara-template6-44-{}.sqlite",
                crate::native_session_auth::nonce().unwrap()
            ));
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            state.open_bots();
            state.open_agent_builder();
            state.agent_builder.name.replace_text("Research assistant");
            state
                .agent_builder
                .objective
                .replace_text("Compare supplied records.");
            state
                .agent_builder
                .instructions
                .replace_text("Keep sources. Ask before acting.");
            state.preview_agent_builder();
            state.save_agent_template_revision();
            let old = state.agent_builder.library[0].clone();
            state
                .agent_builder
                .instructions
                .replace_text("New instructions.");
            state.preview_agent_builder();
            state.save_agent_template_revision();
            assert_eq!(state.agent_builder.library.len(), 2);
            assert!(state.agent_builder.library_base.is_some());
            let (instance, chat) = (state.agent_builder.instance, state.current().id);
            state.review_agent_template_restore(instance, chat, &old);
            assert!(state.agent_builder.restoration_review.is_some());
            assert!(state.dialog == Dialog::AgentBuilder);
            let keys = [
                "agent-template-detach".to_owned(),
                format!("agent-template-restore-{}-{}", old.id, old.revision),
                format!("template-share-select-{}-{}", old.id, old.revision),
                format!("agent-template-load-{}-{}", old.id, old.revision),
                "agent-template-restore-confirm".to_owned(),
                "template-outgoing-inspect".to_owned(),
            ];
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in &keys {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
            drop(r);
            let _ = std::fs::remove_file(db);
        }
    }
    #[test]
    fn builder_actions_touch_targets_at_least_44() {
        use crate::app::Dialog;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            for review in [false, true] {
                let db = std::env::temp_dir().join(format!(
                    "tara-builder-actions-44-{}-{review}.sqlite",
                    crate::native_session_auth::nonce().unwrap()
                ));
                let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
                state.open_bots();
                state.open_agent_builder();
                if review {
                    state.agent_builder.name.replace_text("Research assistant");
                    state
                        .agent_builder
                        .objective
                        .replace_text("Compare supplied records.");
                    state
                        .agent_builder
                        .instructions
                        .replace_text("Keep sources. Ask before acting.");
                    state.preview_agent_builder();
                    assert!(state.agent_builder.review.is_some());
                }
                assert!(
                    state.dialog
                        == if review {
                            Dialog::AgentBuilderReview
                        } else {
                            Dialog::AgentBuilder
                        }
                );
                let keys: &[&str] = if review {
                    &[
                        "agent-builder-export",
                        "agent-builder-confirm",
                        "agent-template-save",
                        "agent-builder-revise",
                    ]
                } else {
                    &["agent-builder-import", "agent-builder-ai-request"]
                };
                let mut r =
                    super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
                r.frame(0.0);
                for key in keys {
                    let rect = r
                        .elements()
                        .iter()
                        .find(|e| e.key.as_deref() == Some(*key) && !e.exiting)
                        .unwrap_or_else(|| {
                            panic!("missing {key} at {width}x{height} review={review}")
                        })
                        .rect;
                    assert!(
                        rect[2] >= 44.0 && rect[3] >= 44.0,
                        "{key} size at {width}x{height} review={review}: {rect:?}"
                    );
                    assert!(
                        rect[0] >= 0.0
                            && rect[1] >= 0.0
                            && rect[0] + rect[2] <= width
                            && rect[1] + rect[3] <= height,
                        "{key} clipped at {width}x{height} review={review}: {rect:?}"
                    );
                }
                drop(r);
                let _ = std::fs::remove_file(db);
            }
        }
    }
    #[test]
    fn builder_review_touch_target_at_least_44() {
        use crate::app::Dialog;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let db = std::env::temp_dir().join(format!(
                "tara-builder-review-44-{width}-{}.sqlite",
                crate::native_session_auth::nonce().unwrap()
            ));
            let mut state = State::from_store(Store::open(&db).unwrap()).unwrap();
            state.open_bots();
            state.open_agent_builder();
            assert!(state.dialog == Dialog::AgentBuilder);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            let rect = r
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some("agent-builder-review") && !e.exiting)
                .unwrap_or_else(|| panic!("missing agent-builder-review at {width}x{height}"))
                .rect;
            assert!(
                rect[2] >= 44.0 && rect[3] >= 44.0,
                "agent-builder-review size at {width}x{height}: {rect:?}"
            );
            assert!(
                rect[0] >= 0.0
                    && rect[1] >= 0.0
                    && rect[0] + rect[2] <= width
                    && rect[1] + rect[3] <= height,
                "agent-builder-review clipped at {width}x{height}: {rect:?}"
            );
            drop(r);
            let _ = std::fs::remove_file(db);
        }
    }
}

#[cfg(test)]
mod p0_computer_keyboard_tests {
    use super::*;
    use crate::app::Dialog;
    use crate::storage::Store;
    use rune::{Env, Key, KeyEvent, Mods, Runtime};
    fn click(r: &mut Runtime<State>, key: &str) {
        let (x, y) = r.find(key).unwrap_or_else(|| panic!("missing {key}"));
        r.pointer_move(x, y);
        r.frame(1.0 / 60.0);
        r.pointer_down(x, y);
        r.pointer_up(x, y);
        r.frame(1.0 / 60.0);
    }
    fn key(r: &mut Runtime<State>, k: Key) {
        r.key(KeyEvent {
            key: k,
            mods: Mods::default(),
        });
        r.frame(0.);
    }
    fn focused(r: &Runtime<State>, k: &str) -> bool {
        r.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some(k) && e.focused && !e.exiting)
    }
    #[test]
    fn activity_computer_restores_each_exact_launcher() {
        for width in [390., 1440.] {
            for launcher in ["bot-computer-card", "activity-tab-4"] {
                let mut s = State::default();
                s.show_activity = true;
                s.mobile_pane = crate::app::MobilePane::Activity;
                s.activity_tab = 0;
                let mut r = super::boxed_test_runtime(s, view, (width, 900.), Env::new(false, 1.));
                r.frame(0.);
                for _ in 0..100 {
                    if focused(&r, launcher) {
                        break;
                    }
                    key(&mut r, Key::Tab);
                }
                assert!(focused(&r, launcher), "{width} {launcher}");
                key(&mut r, Key::Enter);
                assert!(r.state.dialog == Dialog::BotComputer);
                assert!(focused(&r, "bot-back"));
                key(&mut r, Key::Enter);
                assert!(r.state.dialog == Dialog::None);
                assert!(focused(&r, launcher), "{width} {launcher}");
            }
        }
    }
    #[test]
    fn computer_entry_tabs_activates_and_restores_focus_on_mobile_and_desktop() {
        for width in [390., 1440.] {
            let mut s = State::default();
            s.bot_details();
            let mut r = super::boxed_test_runtime(s, view, (width, 900.), Env::new(false, 1.));
            r.frame(0.);
            assert!(
                r.elements()
                    .iter()
                    .any(|e| e.key.as_deref() == Some("bot-computer-card") && e.focusable)
            );
            for _ in 0..80 {
                if focused(&r, "bot-computer-card") {
                    break;
                }
                key(&mut r, Key::Tab);
            }
            assert!(focused(&r, "bot-computer-card"));
            key(&mut r, Key::Enter);
            assert!(r.state.dialog == Dialog::BotComputer);
            r.frame(0.);
            assert!(focused(&r, "bot-back"));
            key(&mut r, Key::Enter);
            r.frame(0.);
            assert!(r.state.dialog == Dialog::BotDetails);
            assert!(focused(&r, "bot-computer-card"));
            key(&mut r, Key::Text(" ".into()));
            assert!(r.state.dialog == Dialog::BotComputer);
        }
    }
    #[test]
    fn library_header_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Library);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            let mut keys = vec![
                "library-import",
                "library-files",
                "library-media",
                "library-search",
            ];
            if width >= 900.0 {
                keys.push("library-split-toggle");
            }
            for key in keys {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }
    #[test]
    fn library_footer_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Library);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["library-spaces", "library-collections"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn chat_floating_touch_targets_at_least_44() {
        for (width, height, key) in [
            (390.0, 900.0, "open-history"),
            (1440.0, 900.0, "floating-chats"),
        ] {
            let mut state = State::default();
            state.show_history = false;
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            let rect = r
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                .rect;
            assert!(
                rect[2] >= 44.0 && rect[3] >= 44.0,
                "{key} size at {width}x{height}: {rect:?}"
            );
            assert!(
                rect[0] >= 0.0
                    && rect[1] >= 0.0
                    && rect[0] + rect[2] <= width
                    && rect[1] + rect[3] <= height,
                "{key} clipped at {width}x{height}: {rect:?}"
            );
        }
    }

    #[test]
    fn attachment_menu_touch_targets_at_least_44() {
        for (width, height) in [(390.0, 900.0), (1440.0, 900.0)] {
            let mut state = State::default();
            state.dialog = Dialog::AttachMenu;
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["attachment-file", "attachment-library"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn bots_directory_touch_targets_at_least_44() {
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_bots();
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["bot-search", "group-discussions-open"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn catalog_pagination_touch_targets_at_least_44() {
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_marketplace();
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["catalog-previous", "catalog-next"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn workspace_input_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Notes);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["workspace-input", "workspace-add"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn frontend6_activity_library_touch_targets_at_least_44() {
        use crate::workspace::Section;
        // Inbox create-email (activity.rs), Library removal receipts and
        // Connectors provider/github input (library.rs): rendered h24/default
        // in the 42-render frontend6 audit, raised to TOUCH_TARGET.
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut inbox = State::default();
            inbox.mobile_pane = crate::app::MobilePane::Activity;
            inbox.activity_tab = 3;
            let mut library = State::default();
            library.open_section(Section::Library);
            let mut connectors = State::default();
            connectors.open_section(Section::Connectors);
            for (state, keys) in [
                (inbox, vec!["create-email"]),
                (library, vec!["library-removal-history"]),
                (connectors, vec!["connector-provider", "github-public-repo"]),
            ] {
                let mut r =
                    super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
                r.frame(0.0);
                for key in keys {
                    let rect = r
                        .elements()
                        .iter()
                        .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                        .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                        .rect;
                    assert!(
                        rect[2] >= 44.0 && rect[3] >= 44.0,
                        "{key} size at {width}x{height}: {rect:?}"
                    );
                    assert!(
                        rect[0] >= 0.0
                            && rect[1] >= 0.0
                            && rect[0] + rect[2] <= width
                            && rect[1] + rect[3] <= height,
                        "{key} clipped at {width}x{height}: {rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn connector_search_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Connectors);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in [
                "connector-search",
                "connectors-available",
                "connectors-connected",
            ] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn feed_actions_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Feed);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["feed-edit", "feed-generate"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }

    #[test]
    fn spaces_actions_touch_targets_at_least_44() {
        use crate::workspace::Section;
        for (width, height) in [(390.0, 9000.0), (1440.0, 9000.0)] {
            let mut state = State::default();
            state.open_section(Section::Spaces);
            let mut r =
                super::boxed_test_runtime(state, view, (width, height), Env::new(false, 1.0));
            r.frame(0.0);
            for key in ["create-space", "space-select"] {
                let rect = r
                    .elements()
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width}x{height}"))
                    .rect;
                assert!(
                    rect[2] >= 44.0 && rect[3] >= 44.0,
                    "{key} size at {width}x{height}: {rect:?}"
                );
                assert!(
                    rect[0] >= 0.0
                        && rect[1] >= 0.0
                        && rect[0] + rect[2] <= width
                        && rect[1] + rect[3] <= height,
                    "{key} clipped at {width}x{height}: {rect:?}"
                );
            }
        }
    }
    #[test]
    fn swarm2_task4_populated_states_touch_targets_at_least_44() {
        use crate::workspace::Section;
        fn assert44(r: &Runtime<State>, key: &str) {
            let rect = r
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some(key) && !e.exiting)
                .unwrap_or_else(|| panic!("missing {key}"))
                .rect;
            assert!(rect[2] >= 44.0 && rect[3] >= 44.0, "{key} size {rect:?}");
        }
        // Spaces tab nav, including Podcasts (filter 4).
        let mut state = State::default();
        state.open_section(Section::Spaces);
        state.space_filter = 4;
        let mut r = super::boxed_test_runtime(state, view, (1440.0, 9000.0), Env::new(false, 1.0));
        r.frame(0.0);
        for i in 0..6 {
            assert44(&r, &format!("space-filter-{i}"));
        }
        // Library populated entry card (synthetic geometry fixture only).
        let mut state = State::default();
        state.open_section(Section::Library);
        let bot = state.active_bot_id();
        state.library_entries.push(crate::library::Entry {
            id: 7,
            bot,
            name: "notes.txt".into(),
            text: Some("synthetic".into()),
            pixels: None,
            original: None,
        });
        state.library_selected = Some(7);
        let mut r = super::boxed_test_runtime(state, view, (1440.0, 9000.0), Env::new(false, 1.0));
        r.frame(0.0);
        for key in [
            "library-item-7",
            "library-rename-7",
            "library-attach-7",
            "library-read-7",
            "job-resume-7",
            "library-remove-7",
            "library-removal-history",
        ] {
            assert44(&r, key);
        }
        // Run-detail export + mail/inbox populated actions need a live store.
        let path = std::env::temp_dir().join(format!("tara-task4-{}.sqlite3", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut state = State::from_store(Store::open(&path).unwrap()).unwrap();
        let (bot, chat) = (state.active_bot_id(), state.current().id);
        state.runs.push(crate::runs::Run {
            id: 9201,
            bot,
            chat,
            operation: crate::runs::Operation::Reason,
            payload: "synthetic geometry fixture".into(),
            status: crate::runs::Status::Completed,
            result: Some("synthetic result".into()),
            context: None,
            error: None,
            lease_until: None,
        });
        state.show_activity = true;
        state.mobile_pane = crate::app::MobilePane::Activity;
        state.activity_tab = 1;
        let mut r = super::boxed_test_runtime(state, view, (1440.0, 9000.0), Env::new(false, 1.0));
        r.frame(0.0);
        assert44(&r, "run-9201-export");
        r.state.activity_tab = 3;
        r.invalidate();
        r.frame(0.0);
        for key in ["scan-deadlines", "monitor-deadlines", "deadline-history"] {
            assert44(&r, key);
        }
        // Identity card actions + Memory empty state.
        r.state.activity_tab = 2;
        r.invalidate();
        r.frame(0.0);
        assert!(r.find("identity-card").is_some());
        for key in ["identity-soul", "identity-memory", "identity-context"] {
            assert44(&r, key);
        }
        click(&mut r, "identity-memory");
        assert!(r.find("memory-empty").is_some());
        drop(r);
        let _ = std::fs::remove_file(&path);
    }
}
