//! Inert standalone-grant adoption review. Availability is not connection.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Missing,
    Unknown,
    Revoked,
    Available { grant_id: i64, revision: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Proposed,
    Approved { review_id: i64 },
    Declined { review_id: i64 },
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub grant_id: i64,
    pub revision: i64,
    pub target_owner: i64,
    pub decision: Decision,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdoptionCard {
    pub availability: Availability,
    pub review: Option<Selection>,
}

pub fn adoption_card(owner: i64, card: AdoptionCard) -> Result<AdoptionCard, &'static str> {
    if owner < 0 {
        return Err("invalid target owner");
    }
    if let Availability::Available { grant_id, revision } = card.availability {
        if grant_id <= 0 || revision <= 0 {
            return Err("invalid standalone grant");
        }
    }
    if let Some(r) = card.review {
        let expected = Availability::Available {
            grant_id: r.grant_id,
            revision: r.revision,
        };
        if r.target_owner != owner
            || card.availability != expected
            || matches!(r.decision, Decision::Approved { review_id } | Decision::Declined { review_id } if review_id <= 0)
        {
            return Err("adoption review does not match the chosen owner and grant");
        }
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: AdoptionCard = AdoptionCard {
        availability: Availability::Available {
            grant_id: 1,
            revision: 2,
        },
        review: Some(Selection {
            grant_id: 1,
            revision: 2,
            target_owner: 0,
            decision: Decision::Proposed,
        }),
    };
    #[test]
    fn preserves_available_proposal_and_unknown_without_connection_state() {
        assert_eq!(adoption_card(0, A), Ok(A));
        let empty = AdoptionCard {
            availability: Availability::Unknown,
            review: None,
        };
        assert_eq!(adoption_card(0, empty), Ok(empty));
    }
    #[test]
    fn prevents_claiming_adoption_of_missing_revoked_or_foreign_grant() {
        assert!(adoption_card(1, A).is_err());
        for availability in [Availability::Missing, Availability::Revoked] {
            assert!(adoption_card(0, AdoptionCard { availability, ..A }).is_err());
        }
    }
}
