//! Show a local grant move without revealing its private fingerprint or implying connection.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standalone {
    Present,
    Removed { evidence_id: i64 },
    Unknown,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Proposed,
    Ambiguous,
    Moved {
        owned_grant_id: i64,
        evidence_id: i64,
    },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub selected_owner: i64,
    pub review_id: i64,
    pub standalone: Standalone,
    pub outcome: Move,
}

pub fn grant_move_card(owner: i64, card: Card) -> Result<Card, &'static str> {
    let valid = match card.standalone {
        Standalone::Removed { evidence_id } => evidence_id > 0,
        _ => true,
    };
    let consistent = match card.outcome {
        Move::Proposed => !matches!(card.standalone, Standalone::Removed { .. }),
        Move::Ambiguous => true,
        Move::Moved {
            owned_grant_id,
            evidence_id,
        } => {
            owned_grant_id > 0
                && evidence_id > 0
                && matches!(card.standalone, Standalone::Removed { .. })
        }
    };
    if owner < 0 || card.selected_owner != owner || card.review_id <= 0 || !valid || !consistent {
        return Err("invalid or contradictory local grant-move display");
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const C: Card = Card {
        selected_owner: 0,
        review_id: 1,
        standalone: Standalone::Unknown,
        outcome: Move::Proposed,
    };
    #[test]
    fn removal_alone_can_still_be_ambiguous() {
        assert_eq!(grant_move_card(0, C), Ok(C));
        let x = Card {
            standalone: Standalone::Removed { evidence_id: 2 },
            outcome: Move::Ambiguous,
            ..C
        };
        assert_eq!(grant_move_card(0, x), Ok(x));
    }
    #[test]
    fn moved_requires_removal_and_the_selected_owner() {
        let moved = Move::Moved {
            owned_grant_id: 3,
            evidence_id: 4,
        };
        assert!(
            grant_move_card(
                0,
                Card {
                    outcome: moved,
                    ..C
                }
            )
            .is_err()
        );
        let x = Card {
            standalone: Standalone::Removed { evidence_id: 2 },
            outcome: moved,
            ..C
        };
        assert_eq!(grant_move_card(0, x), Ok(x));
        assert!(grant_move_card(1, x).is_err());
    }
}
