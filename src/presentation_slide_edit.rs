//! Exact-snapshot copy-on-write slide edit. The caller controls persistence.

use crate::presentation_slide_model::{Slide, SlideDeck, validate_deck};

#[derive(Debug, PartialEq, Eq)]
pub enum SlideEdit {
    MoveTo(usize),
    Replace(Slide),
}

#[derive(Debug, PartialEq, Eq)]
pub enum DeckEdit {
    Insert { index: usize, slide: Slide },
    Remove { id: i64 },
    Move { id: i64, to: usize },
    Replace(Slide),
    Retitle(String),
}

/// Full-draft optimistic guard, including order, notes and other slides.
/// IDs are stable within this deck; indices are final zero-based positions.
/// Persistence must separately check artifact owner and saved revision.
pub fn edit_deck(
    deck: &SlideDeck,
    expected: &SlideDeck,
    edit: DeckEdit,
) -> Result<SlideDeck, &'static str> {
    validate_deck(deck)?;
    if deck != expected {
        return Err("deck changed since review");
    }
    let index_of = |id| {
        deck.slides
            .iter()
            .position(|s| s.id == id)
            .ok_or("slide missing")
    };
    let mut next = deck.clone();
    match edit {
        DeckEdit::Insert { index, slide } => {
            if index > next.slides.len() {
                return Err("invalid insertion index");
            }
            next.slides.insert(index, slide);
        }
        DeckEdit::Retitle(title) => next.title = title,
        DeckEdit::Remove { id } => {
            next.slides.remove(index_of(id)?);
        }
        DeckEdit::Move { id, to } => {
            if to >= next.slides.len() {
                return Err("invalid destination index");
            }
            let slide = next.slides.remove(index_of(id)?);
            next.slides.insert(to, slide);
        }
        DeckEdit::Replace(slide) => {
            let index = index_of(slide.id)?;
            next.slides[index] = slide;
        }
    }
    validate_deck(&next)?;
    Ok(next)
}

/// MoveTo is the final zero-based index after the move. Legacy single-slide
/// guard; use edit_deck when the review depends on the complete draft/order.
pub fn edit_slide(
    deck: &SlideDeck,
    index: usize,
    expected: &Slide,
    edit: SlideEdit,
) -> Result<SlideDeck, &'static str> {
    validate_deck(deck)?;
    if deck.slides.get(index) != Some(expected) {
        return Err("slide changed since review");
    }
    let mut next = deck.clone();
    match edit {
        SlideEdit::MoveTo(to) => {
            if to >= next.slides.len() {
                return Err("invalid destination index");
            }
            let slide = next.slides.remove(index);
            next.slides.insert(to, slide);
        }
        SlideEdit::Replace(slide) => {
            if slide.id != expected.id {
                return Err("slide identity cannot change");
            }
            next.slides[index] = slide;
        }
    }
    validate_deck(&next)?;
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn deck() -> SlideDeck {
        let slides = (1..=3)
            .map(|id| Slide {
                id,
                title: format!("Slide {id}"),
                bullets: vec![],
                speaker_notes: None,
            })
            .collect();
        SlideDeck {
            title: "Draft".into(),
            slides,
        }
    }
    #[test]
    fn moves_and_replaces_exact_snapshot_without_mutating_original() {
        let deck = deck();
        let first = &deck.slides[0];
        let moved = edit_slide(&deck, 0, first, SlideEdit::MoveTo(2)).unwrap();
        assert_eq!(
            moved.slides.iter().map(|s| s.id).collect::<Vec<_>>(),
            [2, 3, 1]
        );
        let revised = Slide {
            title: "Revised".into(),
            ..first.clone()
        };
        let edited = edit_slide(&moved, 2, first, SlideEdit::Replace(revised.clone())).unwrap();
        assert_eq!(edited.slides[2], revised);
        assert_eq!(deck.slides[0].title, "Slide 1");
    }
    #[test]
    fn rejects_stale_edits_wrong_indices_and_invalid_replacements() {
        let deck = deck();
        let first = &deck.slides[0];
        let stale = Slide {
            title: "Wrong".into(),
            ..first.clone()
        };
        assert!(edit_slide(&deck, 0, &stale, SlideEdit::MoveTo(1)).is_err());
        assert!(edit_slide(&deck, 1, first, SlideEdit::MoveTo(2)).is_err());
        assert!(edit_slide(&deck, 0, first, SlideEdit::MoveTo(3)).is_err());
        assert!(edit_slide(&deck, 0, first, SlideEdit::Replace(deck.slides[1].clone())).is_err());
        assert!(
            edit_slide(
                &deck,
                0,
                first,
                SlideEdit::Replace(Slide {
                    title: String::new(),
                    ..first.clone()
                })
            )
            .is_err()
        );
    }

    #[test]
    fn full_snapshot_lifecycle_preserves_ids_content_and_order() {
        let original = deck();
        let added = Slide {
            id: 9,
            title: "Appendix".into(),
            ..original.slides[0].clone()
        };
        let inserted = edit_deck(
            &original,
            &original,
            DeckEdit::Insert {
                index: 1,
                slide: added,
            },
        )
        .unwrap();
        let moved = edit_deck(&inserted, &inserted, DeckEdit::Move { id: 9, to: 3 }).unwrap();
        assert_eq!(
            moved.slides.iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 2, 3, 9]
        );
        let revised = Slide {
            bullets: vec!["Reviewed content".into()],
            ..moved.slides[3].clone()
        };
        let replaced = edit_deck(&moved, &moved, DeckEdit::Replace(revised.clone())).unwrap();
        let removed = edit_deck(&replaced, &replaced, DeckEdit::Remove { id: 2 }).unwrap();
        assert_eq!(
            removed.slides.iter().map(|s| s.id).collect::<Vec<_>>(),
            [1, 3, 9]
        );
        assert_eq!(removed.slides[2], revised);
        let renamed = edit_deck(
            &removed,
            &removed,
            DeckEdit::Retitle("Reviewed pitch".into()),
        )
        .unwrap();
        assert_eq!(renamed.title, "Reviewed pitch");
        assert_eq!(original, deck());
    }

    #[test]
    fn denies_changed_deck_invalid_structure_and_last_slide_removal() {
        let original = deck();
        for field in 0..3 {
            let mut changed = original.clone();
            match field {
                0 => changed.title = "Changed title".into(),
                1 => changed.slides[2].speaker_notes = Some("Changed notes".into()),
                _ => changed.slides.swap(1, 2),
            }
            assert_eq!(
                edit_deck(&changed, &original, DeckEdit::Move { id: 1, to: 2 }),
                Err("deck changed since review")
            );
        }
        for edit in [
            DeckEdit::Insert {
                index: 0,
                slide: original.slides[0].clone(),
            },
            DeckEdit::Insert {
                index: 4,
                slide: Slide {
                    id: 9,
                    ..original.slides[0].clone()
                },
            },
            DeckEdit::Move { id: 1, to: 3 },
            DeckEdit::Remove { id: 99 },
            DeckEdit::Replace(Slide {
                id: 99,
                ..original.slides[0].clone()
            }),
            DeckEdit::Retitle(String::new()),
        ] {
            assert!(edit_deck(&original, &original, edit).is_err());
        }
        let one = SlideDeck {
            slides: vec![original.slides[0].clone()],
            ..original.clone()
        };
        assert!(edit_deck(&one, &one, DeckEdit::Remove { id: 1 }).is_err());
        let full = SlideDeck {
            slides: (1..=30)
                .map(|id| Slide {
                    id,
                    ..original.slides[0].clone()
                })
                .collect(),
            ..original.clone()
        };
        assert!(
            edit_deck(
                &full,
                &full,
                DeckEdit::Insert {
                    index: 30,
                    slide: Slide {
                        id: 31,
                        ..original.slides[0].clone()
                    }
                }
            )
            .is_err()
        );
        assert_eq!(original, deck());
    }
}
