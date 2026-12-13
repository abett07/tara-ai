//! Bounded ordered slide data shared by the native editor and exporters.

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

/// User-supplied pitch content, never inferred financial or market claims.
/// This command input is not a new persisted artifact schema.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PitchDeckBrief {
    pub title: String,
    pub summary: Vec<String>,
    pub problem: Vec<String>,
    pub solution: Vec<String>,
    pub audience: Vec<String>,
    pub business_model: Vec<String>,
    pub evidence: Vec<String>,
    pub go_to_market: Vec<String>,
    pub ask: Vec<String>,
}

/// Build a populated, editable eight-slide pitch using only supplied text.
/// Missing sections fail instead of silently inventing claims or placeholders.
pub fn pitch_deck(brief: PitchDeckBrief) -> Result<SlideDeck, &'static str> {
    let sections = [
        (brief.title.clone(), brief.summary),
        ("Problem".into(), brief.problem),
        ("Solution".into(), brief.solution),
        ("Audience and market".into(), brief.audience),
        ("Business model".into(), brief.business_model),
        ("Evidence and traction".into(), brief.evidence),
        ("Go to market".into(), brief.go_to_market),
        ("The ask".into(), brief.ask),
    ];
    if sections.iter().any(|(_, bullets)| bullets.is_empty()) {
        return Err("pitch sections require supplied content");
    }
    let deck = SlideDeck {
        title: brief.title,
        slides: sections
            .into_iter()
            .enumerate()
            .map(|(i, (title, bullets))| Slide {
                id: i as i64 + 1,
                title,
                bullets,
                speaker_notes: None,
            })
            .collect(),
    };
    validate_basic_layout(&deck)?;
    Ok(deck)
}

/// Conservative shared 16:9 text budget, not a font shaping/rendering guarantee.
/// Keep storage validation independent so existing larger drafts remain editable.
pub fn validate_basic_layout(deck: &SlideDeck) -> Result<(), &'static str> {
    validate_deck(deck)?;
    let units = |s: &str| {
        s.chars()
            .map(|c| if c.is_ascii() { 1usize } else { 2 })
            .sum::<usize>()
    };
    if deck.slides.iter().any(|slide| {
        units(&slide.title) > 100
            || slide
                .bullets
                .iter()
                .map(|b| (units(b) + 2).div_ceil(65).max(1))
                .sum::<usize>()
                > 10
    }) {
        return Err("slide exceeds basic 16:9 text layout; shorten title or bullets");
    }
    Ok(())
}

pub fn validate_deck(deck: &SlideDeck) -> Result<(), &'static str> {
    let valid = |s: &str, max, multiline| {
        s.len() <= max
            && !s.trim().is_empty()
            && !s.chars().any(|c| matches!(c, '\u{fffe}' | '\u{ffff}'))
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

    fn pitch_brief() -> PitchDeckBrief {
        PitchDeckBrief {
            title: "Synthetic repair cooperative".into(),
            summary: vec!["A supplied local repair service concept".into()],
            problem: vec!["Residents report difficulty booking repairs".into()],
            solution: vec!["Offer scheduled neighborhood repair sessions".into()],
            audience: vec!["Initial audience: one volunteer neighborhood".into()],
            business_model: vec!["Proposed per-session fee; pricing unvalidated".into()],
            evidence: vec!["Synthetic example only; no measured traction".into()],
            go_to_market: vec!["Proposed opt-in pilot through community groups".into()],
            ask: vec!["Seeking feedback on a one-session pilot".into()],
        }
    }

    #[test]
    fn pitch_is_populated_ordered_and_uses_existing_json_schema() {
        let deck = pitch_deck(pitch_brief()).unwrap();
        assert_eq!(deck.slides.len(), 8);
        assert_eq!(deck.slides[0].title, deck.title);
        assert_eq!(deck.slides[7].title, "The ask");
        assert_eq!(
            deck.slides[5].bullets,
            ["Synthetic example only; no measured traction"]
        );
        assert!(
            deck.slides
                .iter()
                .enumerate()
                .all(|(i, s)| s.id == i as i64 + 1)
        );
        let raw = serde_json::to_string(&deck).unwrap();
        assert_eq!(serde_json::from_str::<SlideDeck>(&raw).unwrap(), deck);
        let legacy = r#"{"title":"Legacy","slides":[{"id":9,"title":"Title","bullets":[],"speaker_notes":null}]}"#;
        assert!(validate_deck(&serde_json::from_str(legacy).unwrap()).is_ok());
        let mut missing = pitch_brief();
        missing.evidence.clear();
        assert!(pitch_deck(missing).is_err());
        let mut overfull = pitch_brief();
        overfull.ask = vec!["x".repeat(320); 3];
        assert!(pitch_deck(overfull).is_err());
    }

    #[test]
    fn xml_invalid_text_rejected_everywhere_and_layout_is_separate_from_storage() {
        let original = pitch_deck(pitch_brief()).unwrap();
        for field in 0..4 {
            let mut deck = original.clone();
            match field {
                0 => deck.title.push('\u{fffe}'),
                1 => deck.slides[0].title.push('\u{ffff}'),
                2 => deck.slides[0].bullets[0].push('\u{fffe}'),
                _ => deck.slides[0].speaker_notes = Some("Bad\u{ffff}".into()),
            }
            assert!(validate_deck(&deck).is_err());
        }
        let mut overfull = original;
        overfull.slides[0].bullets = vec!["x".repeat(320); 3];
        assert!(validate_deck(&overfull).is_ok());
        assert!(validate_basic_layout(&overfull).is_err());
        overfull.slides[0].bullets = vec!["Short line".into(); 10];
        assert!(validate_basic_layout(&overfull).is_ok());
        overfull.slides[0].bullets.push("One line too many".into());
        assert!(validate_basic_layout(&overfull).is_err());
    }
}
