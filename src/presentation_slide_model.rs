//! Bounded ordered slide data. It does not render markup or produce PPTX files.

use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Slide {
    pub id: i64,
    pub title: String,
    pub bullets: Vec<String>,
    pub speaker_notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct SlideDeck {
    pub title: String,
    pub slides: Vec<Slide>,
}

pub fn validate_deck(deck: &SlideDeck) -> Result<(), &'static str> {
    let valid = |s: &str, max, multiline| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s
                .chars()
                .any(|c| c.is_control() && !(multiline && matches!(c, '\n' | '\t')))
    };
    if !valid(&deck.title, 160, false) || !(1..=30).contains(&deck.slides.len()) {
        return Err("invalid deck title or slide count");
    }
    let mut ids = BTreeSet::new();
    let mut bytes = deck.title.len();
    for s in &deck.slides {
        if s.id <= 0
            || !ids.insert(s.id)
            || !valid(&s.title, 160, false)
            || s.bullets.len() > 12
            || s.speaker_notes
                .as_deref()
                .is_some_and(|text| !valid(text, 2048, true))
        {
            return Err("invalid slide identity or content");
        }
        bytes += s.title.len() + s.speaker_notes.as_deref().map_or(0, str::len);
        for bullet in &s.bullets {
            if !valid(bullet, 320, false) {
                return Err("invalid bullet");
            }
            bytes += bullet.len();
        }
        if bytes > 64 * 1024 {
            return Err("deck exceeds 64 KiB");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn slide(id: i64) -> Slide {
        Slide {
            id,
            title: "Été".into(),
            bullets: vec!["Supplied fact".into()],
            speaker_notes: Some("Line one\nLine two".into()),
        }
    }
    #[test]
    fn accepts_explicit_order_and_optional_notes() {
        let deck = SlideDeck {
            title: "Draft".into(),
            slides: vec![
                slide(9),
                Slide {
                    speaker_notes: None,
                    ..slide(2)
                },
            ],
        };
        assert_eq!(validate_deck(&deck), Ok(()));
        assert_eq!(deck.slides[0].id, 9);
    }
    #[test]
    fn rejects_invalid_ids_counts_text_and_total() {
        for slides in [
            vec![],
            vec![slide(0)],
            vec![slide(1), slide(1)],
            (1..=31).map(slide).collect(),
            vec![Slide {
                bullets: vec!["bad\nbullet".into()],
                ..slide(1)
            }],
            (1..=30)
                .map(|id| Slide {
                    bullets: vec!["x".repeat(320); 12],
                    ..slide(id)
                })
                .collect(),
        ] {
            assert!(
                validate_deck(&SlideDeck {
                    title: "Draft".into(),
                    slides
                })
                .is_err()
            );
        }
    }
}
