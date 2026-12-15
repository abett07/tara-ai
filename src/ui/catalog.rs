use crate::{
    app::{Dialog, State},
    catalog::{PAGE_SIZE, catalog},
    widgets::icon_action,
};
use rune::{El, ScrollSpec, TextStyle, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, ScrollBar, TextInput};

fn heading(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(24.0, 600.0))
        .color(k.c.text_base)
        .wrap()
}
fn title(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(16.0, 550.0))
        .color(k.c.text_base)
        .wrap()
}
fn detail(s: &str, k: &Kit) -> El {
    text(s)
        .font(TextStyle::new(14.0, 400.0).lh(21.0))
        .color(k.c.text_muted)
        .wrap()
}
fn header(name: &str, k: &Kit) -> El {
    row()
        .w_full()
        .center_y()
        .gap(10.0)
        .child(
            icon_action(k.glyph.close, "Back")
                .on_press(State::close_dialog)
                .build(k)
                .key("catalog-back")
                .size(crate::theme::TOUCH_TARGET, crate::theme::TOUCH_TARGET)
                .radius(22.0)
                .fill(k.c.layer_01),
        )
        .child(heading(name, k).grow(1.0))
}
fn frame(key: &str, content: El, k: &Kit) -> El {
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
                .max_w(720.0)
                .padding(20.0)
                .gap(15.0)
                .child(content),
        )
        .scroll_bar(k)
}
pub fn marketplace(s: &State, k: &Kit) -> El {
    let c = catalog();
    let results = c.matching(&s.catalog_query.text, s.catalog_division.as_deref());
    let pages = results.len().div_ceil(PAGE_SIZE).max(1);
    let page = s.catalog_page.min(pages - 1);
    let mut content = col()
        .instant_changes()
        .gap(14.0)
        .child(header("Agent Marketplace", k))
        .child(detail(
            "Discover 268 specialist roles. Review and import a template as your own bot.",
            k,
        ))
        .child(
            TextInput::new(&s.catalog_query)
                .label("Search agents")
                .placeholder("Name, role, skill or division")
                .width(None)
                .on_edit(|s: &mut State| {
                    s.catalog_page = 0;
                    &mut s.catalog_query
                })
                .build(k)
                .key("catalog-search")
                .h(crate::theme::TOUCH_TARGET),
        )
        .child(
            Button::new(
                s.catalog_division
                    .as_deref()
                    .map(|d| c.division_label(d))
                    .unwrap_or("All divisions"),
            )
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.dialog = Dialog::MarketplaceDivisions)
            .build(k)
            .key("catalog-divisions")
            .w_full()
            .h(crate::theme::TOUCH_TARGET)
            .radius(22.0)
            .fill(k.c.layer_01),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(8.0)
                .child(detail(&format!("{} agents", results.len()), k).grow(1.0))
                .child(
                    Button::new("Previous")
                        .variant(ButtonVariant::Ghost)
                        .disabled(page == 0)
                        .on_press(move |s: &mut State| s.catalog_page = page.saturating_sub(1))
                        .build(k)
                        .key("catalog-previous")
                        .h(crate::theme::TOUCH_TARGET),
                )
                .child(detail(&format!("{} / {}", page + 1, pages), k))
                .child(
                    Button::new("Next")
                        .variant(ButtonVariant::Ghost)
                        .disabled(page + 1 >= pages)
                        .on_press(move |s: &mut State| s.catalog_page = page + 1)
                        .build(k)
                        .key("catalog-next")
                        .h(crate::theme::TOUCH_TARGET),
                ),
        );
    if results.is_empty() {
        content = content.child(detail(
            "No matching agents. Try another search or division.",
            k,
        ));
    }
    for i in results
        .iter()
        .skip(page * PAGE_SIZE)
        .take(PAGE_SIZE)
        .copied()
    {
        let t = &c.templates[i];
        content = content.child(
            col()
                .w_full()
                .gap(6.0)
                .padding(14.0)
                .radius(18.0)
                .fill(k.c.layer_01)
                .key(format!("catalog-agent-{i}"))
                .instant_changes()
                .role("button")
                .label(&t.name)
                .focusable(true)
                .tab_always(true)
                .press_on_return()
                .on_press(move |s: &mut State| s.review_template(i))
                .child(
                    row()
                        .w_full()
                        .center_y()
                        .gap(8.0)
                        .child(title(&t.name, k).grow(1.0))
                        .child(rune::icon(k.glyph.caret_right, 18.0).color(k.c.icon_muted)),
                )
                .child(detail(c.division_label(&t.division), k))
                .child(detail(&t.description, k)),
        );
    }
    frame("marketplace-page", content, k)
}
pub fn divisions(k: &Kit) -> El {
    let mut content = col().gap(9.0).child(header("Divisions", k)).child(
        Button::new("All divisions")
            .variant(ButtonVariant::Ghost)
            .on_press(|s: &mut State| s.select_catalog_division(None))
            .build(k)
            .key("division-all")
            .w_full()
            .justify_start()
            .h(crate::theme::TOUCH_TARGET),
    );
    for (id, label) in &catalog().divisions {
        let value = id.clone();
        content = content.child(
            Button::new(label)
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut State| s.select_catalog_division(Some(value.clone())))
                .build(k)
                .key(format!("division-{id}"))
                .w_full()
                .justify_start()
                .h(crate::theme::TOUCH_TARGET)
                .radius(14.0)
                .fill(k.c.layer_01),
        );
    }
    frame("catalog-divisions-page", content, k)
}
pub fn review(index: usize, k: &Kit) -> El {
    let Some(t) = catalog().templates.get(index) else {
        return frame("template-review", header("Template unavailable", k), k);
    };
    let content=col().gap(13.0)
        .child(header("Review template",k))
        .child(heading(&t.name,k))
        .child(detail(catalog().division_label(&t.division),k))
        .child(detail(&t.description,k))
        .child(col().padding(14.0).radius(18.0).fill(k.c.layer_01).gap(7.0)
            .child(title("Permissions: none",k))
            .child(detail("Import copies instructions into a new local bot. No browser, shell, external account or tool access is granted. Instructions are editable; agent execution is not connected.",k)))
        .child(Button::new("Import as bot").variant(ButtonVariant::Submit)
            .on_press(move|s:&mut State|s.import_template(index)).build(k).key("catalog-import").w_full().h(crate::theme::TOUCH_TARGET).radius(22.0))
        .child(title("Original instructions",k))
        .child(detail(&format!("Agency Agents · MIT · {}",t.id),k))
        .child(detail(&format!("Revision: {}",crate::catalog::REVISION),k))
        .child(col().gap(10.0).children(t.instructions.split("\n\n").filter(|p|!p.trim().is_empty())
            .map(|p|detail(p,k))));
    frame("template-review", content, k)
}

#[cfg(test)]
mod tests {
    use crate::app::{Dialog, State};

    fn height_of(r: &rune::Runtime<State>, label: &str) -> f64 {
        r.accessibility_tree()
            .nodes
            .iter()
            .map(|(_, n)| n)
            .filter(|n| n.label() == Some(label))
            .filter_map(|n| n.bounds())
            .map(|b| b.y1 - b.y0)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    #[test]
    fn catalog_touch_targets_at_least_44() {
        for (dialog, labels) in [
            (Dialog::Marketplace, vec!["Back", "All divisions"]),
            (Dialog::MarketplaceDivisions, vec!["Back", "All divisions"]),
        ] {
            let mut state = State::default();
            state.dialog = dialog;
            let mut r = Box::new(rune::Runtime::new(
                state,
                crate::view::view,
                (1440.0, 1050.0),
                rune::Env::new(false, 1.0),
            ));
            r.frame(0.0);
            for label in labels {
                assert!(
                    height_of(&r, label) >= 44.0,
                    "{label} height {}",
                    height_of(&r, label)
                );
            }
        }
    }
    #[test]
    fn catalog_search_and_card_touch_targets_at_least_44() {
        for (width, height) in [(390.0, 900.0), (1440.0, 900.0)] {
            let mut state = State::default();
            state.dialog = Dialog::Marketplace;
            let mut r = Box::new(rune::Runtime::new(
                state,
                crate::view::view,
                (width, height),
                rune::Env::new(false, 1.0),
            ));
            r.frame(0.0);
            let search = r
                .elements()
                .iter()
                .find(|e| e.key.as_deref() == Some("catalog-search") && !e.exiting)
                .unwrap_or_else(|| panic!("missing catalog-search at {width}x{height}"))
                .rect;
            assert!(
                search[2] >= 44.0 && search[3] >= 44.0,
                "catalog-search size at {width}x{height}: {search:?}"
            );
            assert!(
                search[0] >= 0.0
                    && search[1] >= 0.0
                    && search[0] + search[2] <= width
                    && search[1] + search[3] <= height,
                "catalog-search clipped at {width}x{height}: {search:?}"
            );
            let card_el = r
                .elements()
                .iter()
                .find(|e| {
                    e.key
                        .as_deref()
                        .is_some_and(|k| k.starts_with("catalog-agent-"))
                        && !e.exiting
                })
                .unwrap_or_else(|| panic!("missing catalog card at {width}x{height}"));
            assert!(
                card_el.focusable,
                "catalog card not keyboard-focusable at {width}x{height}"
            );
            let card = card_el.rect;
            assert!(
                card[2] >= 44.0 && card[3] >= 44.0,
                "catalog card size at {width}x{height}: {card:?}"
            );
        }
    }
}
