//! Exact-snapshot copy-on-write slide edit. The caller controls persistence.

use crate::presentation_slide_model::{Slide, SlideDeck, validate_deck};

#[derive(Debug, PartialEq, Eq)]
pub enum SlideEdit {
    MoveTo(usize),
    Replace(Slide),
}

/// MoveTo is the final zero-based index after the move.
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
}
