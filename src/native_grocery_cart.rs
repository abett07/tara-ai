//! Reviewed native grocery list and LOCAL draft-cart lifecycle. Source excerpts are supplied attribution.
use crate::{
    app::State,
    domain_revision_store as store,
    meal_grocery::cart_plan::{self, Draft, Edit, ListInput, Scope, SourceSnapshot},
    structured_store::{self, Content},
    workspace::Section,
};
use rune::TextEdit;
use rusqlite::{Connection, Transaction};
use std::time::{Duration, Instant};
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidQuery
}
fn scope_ok(c: &Connection, s: &Scope) -> Result<(), String> {
    if !store::owned(c, s.owner_id, s.chat_id).map_err(|_| "Scope unavailable.")? {
        return Err("Open a current owned conversation.".into());
    }
    Ok(())
}
fn catalog(c: &Connection, s: &Scope) -> Result<Vec<SourceSnapshot>, String> {
    scope_ok(c, s)?;
    let docs =
        structured_store::list(c, s.owner_id).map_err(|_| "Owned source inventory unavailable.")?;
    let mut out = vec![];
    for r in docs {
        if let Content::Document(d) = r.content {
            for b in d.blocks {
                out.push(SourceSnapshot {
                    scope: s.clone(),
                    source_id: format!("doc-{}:{}", r.id, b.id),
                    revision: r
                        .revision
                        .try_into()
                        .map_err(|_| "Invalid source revision.")?,
                    text: b.text,
                });
            }
        }
    }
    if out.len() > cart_plan::MAX_ITEMS * 8 {
        return Err("Source catalog exceeds bounded review capacity.".into());
    }
    Ok(out)
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    pub record: store::Record,
    pub title: String,
    pub export: String,
}
fn saved(row: store::Record, s: &Scope, sources: &[SourceSnapshot]) -> Result<Saved, String> {
    if row.kind != "grocery" || row.bot != s.owner_id || row.chat != s.chat_id {
        return Err("Foreign grocery record.".into());
    }
    let d = Draft::reopen_json(s, &row.body, sources)?;
    if d.fence().list_id != row.key
        || d.fence().revision != row.revision as u64
        || d.save_json(s, sources)? != row.body
    {
        return Err("Stored grocery revision changed.".into());
    }
    let view = d.inspect(s, sources)?;
    Ok(Saved {
        record: row,
        title: view.title,
        export: d.export_json(s, sources)?,
    })
}
pub fn list(c: &Connection, s: &Scope) -> Result<Vec<Saved>, String> {
    let sources = catalog(c, s)?;
    store::heads(c, "grocery", s.owner_id, s.chat_id)
        .map_err(|_| "Grocery history unavailable.".to_owned())?
        .into_iter()
        .map(|r| saved(r, s, &sources))
        .collect()
}
pub fn exact_saved(c: &Connection, expected: &Saved) -> bool {
    let s = Scope {
        owner_id: expected.record.bot,
        chat_id: expected.record.chat,
    };
    list(c, &s).is_ok_and(|rows| rows.contains(expected))
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Review {
    scope: Scope,
    old: Option<Saved>,
    raw: String,
    key: String,
    body: String,
    display: String,
}
fn prepare(c: &Connection, s: &Scope, old: Option<&Saved>, raw: &str) -> Result<Review, String> {
    if raw.len() > cart_plan::MAX_JSON_BYTES {
        return Err("Grocery input too large.".into());
    }
    let sources = catalog(c, s)?;
    let rows = store::heads(c, "grocery", s.owner_id, s.chat_id)
        .map_err(|_| "Grocery inventory unavailable.")?;
    let d = if let Some(old) = old {
        let row = rows
            .into_iter()
            .find(|r| r.key == old.record.key)
            .ok_or("Saved list missing.")?;
        if saved(row.clone(), s, &sources)? != *old {
            return Err("Saved list changed; reopen.".into());
        }
        let mut d = Draft::reopen_json(s, &row.body, &sources)?;
        let edit: Edit = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        d.edit(s, &d.fence(), edit, &sources)?;
        d
    } else {
        let input: ListInput = serde_json::from_str(raw).map_err(|e| e.to_string())?;
        if rows.iter().any(|r| r.key == input.list_id) {
            return Err("List identity already exists.".into());
        }
        Draft::build(s.clone(), input, &sources)?
    };
    Ok(Review {
        scope: s.clone(),
        old: old.cloned(),
        raw: raw.into(),
        key: d.fence().list_id,
        body: d.save_json(s, &sources)?,
        display: d.export_json(s, &sources)?,
    })
}
fn save(tx: &Transaction<'_>, r: &Review) -> rusqlite::Result<()> {
    if prepare(tx, &r.scope, r.old.as_ref(), &r.raw).map_err(|_| invalid())? != *r {
        return Err(invalid());
    }
    store::append(
        tx,
        "grocery",
        r.scope.owner_id,
        r.scope.chat_id,
        &r.key,
        r.old.as_ref().map(|r| &r.record),
        &r.body,
    )?;
    Ok(())
}
#[derive(Default)]
pub struct Panel {
    pub rows: Vec<Saved>,
    pub input: TextEdit,
    pub selected: Option<Saved>,
    scope: Option<Scope>,
    review: Option<(Review, String, Instant)>,
    pub notice: Option<String>,
}
impl Panel {
    pub fn clear(&mut self) {
        self.scope = None;
        self.selected = None;
        self.review = None;
        self.input.replace_text("");
    }
}
impl State {
    fn grocery_scope(&self) -> Option<Scope> {
        (self.live_allowed()
            && self.section == Some(Section::Spaces)
            && self.space_filter == 0
            && !self.current().archived
            && !self.space_select
            && self.table_edit.is_none()
            && self.structured_edit.is_none()
            && self.document_edit.is_none()
            && self.dashboard_edit.is_none())
        .then(|| Scope {
            owner_id: self.active_bot_id(),
            chat_id: self.current().id,
        })
    }
    pub fn refresh_grocery(&mut self) {
        self.grocery.rows.clear();
        let s = Scope {
            owner_id: self.active_bot_id(),
            chat_id: self.current().id,
        };
        if self.grocery.scope.as_ref().is_some_and(|old| old != &s) {
            self.grocery.clear();
        }
        if let Some(store) = &self.store {
            match list(store.connection(), &s) {
                Ok(v) => self.grocery.rows = v,
                Err(e) => self.grocery.notice = Some(e),
            }
        }
    }
    pub fn begin_grocery(&mut self) {
        let Some(s) = self.grocery_scope() else {
            return;
        };
        self.grocery.clear();
        self.grocery.scope = Some(s);
        self.grocery
            .input
            .replace_text(r#"{"list_id":"list-1","title":"Grocery list","items":[]}"#);
    }
    pub fn open_grocery(&mut self, record: &Saved) {
        let Some(s) = self.grocery_scope() else {
            return;
        };
        if record.record.bot != s.owner_id
            || record.record.chat != s.chat_id
            || !self.grocery.rows.contains(record)
            || !self
                .store
                .as_ref()
                .is_some_and(|db| exact_saved(db.connection(), record))
        {
            return;
        }
        self.grocery.clear();
        self.grocery.scope = Some(s);
        self.grocery.selected = Some(record.clone());
        self.grocery
            .input
            .replace_text(r#"{"operation":"PrepareCart","item_ids":[]}"#);
    }
    pub fn review_grocery(&mut self) {
        self.grocery.review = None;
        let Some(s) = self.grocery_scope() else {
            return;
        };
        if self.grocery.scope.as_ref() != Some(&s) {
            return;
        }
        let result = prepare(
            self.store.as_ref().unwrap().connection(),
            &s,
            self.grocery.selected.as_ref(),
            &self.grocery.input.text,
        )
        .and_then(|r| {
            Ok((
                r,
                crate::native_session_auth::nonce().map_err(|_| "Review token unavailable.")?,
                Instant::now() + Duration::from_secs(300),
            ))
        });
        match result {
            Ok(v) => {
                self.grocery.review = Some(v);
                self.grocery.notice = None;
            }
            Err(e) => self.grocery.notice = Some(e),
        }
    }
    pub fn confirm_grocery(&mut self, token: &str) {
        if self.grocery.review.as_ref().is_none_or(|r| r.1 != token) {
            return;
        }
        let (r, _, until) = self.grocery.review.take().unwrap();
        if Instant::now() >= until
            || self.grocery_scope().as_ref() != Some(&r.scope)
            || self.grocery.scope.as_ref() != Some(&r.scope)
            || self.grocery.selected != r.old
            || self.grocery.input.text != r.raw
        {
            return;
        }
        self.checkpoint();
        if !self.backend_snapshot_ready() {
            return;
        }
        let result = self
            .store
            .as_mut()
            .unwrap()
            .intelligence_write(|tx| save(tx, &r));
        if result.is_ok() {
            self.grocery.clear();
            self.grocery.notice = Some(
                "Exact reviewed local grocery revision saved. No merchant cart or purchase.".into(),
            );
        } else {
            self.grocery.notice = Some("Source or revision changed; review again.".into());
        }
        self.refresh_grocery();
    }
}
pub fn card(s: &State, k: &rune_kit::Kit) -> rune::El {
    use rune_kit::{Button, ButtonVariant, TextInput};
    let mut c = rune::col()
        .w_full()
        .gap(8.)
        .key("local-grocery-panel")
        .child(
            rune::text("Grocery lists and local draft carts")
                .font(k.ty.ui_medium)
                .color(k.c.text_base),
        )
        .child(
            rune::text(cart_plan::LIMITATIONS)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        )
        .child(
            Button::new("New local grocery list")
                .variant(ButtonVariant::Outline)
                .on_press(State::begin_grocery)
                .build(k)
                .key("grocery-new"),
        );
    if let Some(n) = &s.grocery.notice {
        c = c.child(
            rune::text(n)
                .font(k.ty.small)
                .color(k.c.text_base)
                .wrap_anywhere(),
        );
    }
    if let Some(scope) = s.grocery_scope() {
        for row in &s.grocery.rows {
            let r = row.clone();
            let e = row.clone();
            let id = &row.record.key;
            c = c.child(
                rune::col()
                    .gap(6.)
                    .key(format!("grocery-row-{id}"))
                    .child(
                        rune::text(format!("{} · revision {}", row.title, row.record.revision))
                            .font(k.ty.ui_medium)
                            .color(k.c.text_base),
                    )
                    .child(
                        rune::text(&row.export)
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Open local list/cart edit")
                            .on_press(move |s: &mut State| s.open_grocery(&r))
                            .build(k)
                            .key(format!("grocery-open-{id}")),
                    )
                    .child(
                        Button::new("Export local grocery JSON")
                            .on_press(move |s: &mut State, tx: &mut rune::Tx| {
                                s.pick_generated_export(
                                    crate::reviewed_file_export::GeneratedSource::Grocery(
                                        e.clone(),
                                    ),
                                    "json",
                                    tx,
                                )
                            })
                            .build(k)
                            .key(format!("grocery-export-{id}")),
                    ),
            );
        }
        if s.grocery.scope.as_ref() == Some(&scope) {
            c=c.child(rune::text(if s.grocery.selected.is_some(){"Edit JSON operations: Rename, Add, Replace, Remove, PrepareCart (explicit item IDs), ClearCart."}else{"List JSON: list_id,title,items. Each item needs id,name,unit,quantity,price,sources (source_id,revision,excerpt). Supplied values are not verified prices."}).font(k.ty.small).color(k.c.text_base).wrap_anywhere());
            for r in s
                .structured_artifacts
                .iter()
                .filter(|r| r.bot == scope.owner_id)
                .take(8)
            {
                if let Content::Document(d) = &r.content {
                    for b in d.blocks.iter().take(4) {
                        c = c.child(
                            rune::text(format!(
                                "Source doc-{}:{} r{} — {}",
                                r.id,
                                b.id,
                                r.revision,
                                b.text.chars().take(160).collect::<String>()
                            ))
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .wrap_anywhere(),
                        );
                    }
                }
            }
            c = c
                .child(
                    TextInput::new(&s.grocery.input)
                        .label("Grocery list/edit JSON")
                        .width(None)
                        .height(160.)
                        .on_edit(|s: &mut State| &mut s.grocery.input)
                        .build(k)
                        .key("grocery-input"),
                )
                .child(
                    Button::new("Review local grocery revision")
                        .on_press(State::review_grocery)
                        .build(k)
                        .key("grocery-review"),
                )
                .child(
                    Button::new("Discard grocery draft")
                        .on_press(|s: &mut State| s.grocery.clear())
                        .build(k),
                );
            if let Some((r, token, _)) = &s.grocery.review {
                let token = token.clone();
                c = c
                    .child(
                        rune::text(&r.display)
                            .font(k.ty.small)
                            .color(k.c.text_base)
                            .wrap_anywhere(),
                    )
                    .child(
                        Button::new("Save exact reviewed local list/cart")
                            .variant(ButtonVariant::Submit)
                            .on_press(move |s: &mut State| s.confirm_grocery(&token))
                            .build(k)
                            .key("grocery-save"),
                    );
            }
        }
    }
    c
}
