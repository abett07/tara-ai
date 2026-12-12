//! Show the latest-only briefing metadata, not fabricated delivery history.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Active,
    Paused,
    Cancelled,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snapshot {
    pub owner_agent: i64,
    pub briefing_id: i64,
    pub state: State,
    pub stored_next_due: Option<i64>,
    pub latest_generated_at: Option<i64>,
    pub delivery_count: Option<u64>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Card {
    pub state: State,
    pub next_due: Option<i64>,
    pub latest_generated_at: Option<i64>,
    pub delivery_count: Option<u64>,
    pub latest_only: bool,
}

pub fn briefing_card(owner: i64, observed_at: i64, s: Snapshot) -> Result<Card, &'static str> {
    if owner < 0
        || s.owner_agent != owner
        || s.briefing_id <= 0
        || observed_at < 0
        || s.stored_next_due
            .is_some_and(|t| !(1..=253_402_300_799).contains(&t))
        || s.latest_generated_at
            .is_some_and(|t| !(0..=observed_at).contains(&t))
        || (s.delivery_count == Some(0) && s.latest_generated_at.is_some())
    {
        return Err("invalid briefing snapshot metadata");
    }
    let next_due = if s.state == State::Active {
        s.stored_next_due
    } else {
        None
    };
    Ok(Card {
        state: s.state,
        next_due,
        latest_generated_at: s.latest_generated_at,
        delivery_count: s.delivery_count,
        latest_only: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const S: Snapshot = Snapshot {
        owner_agent: 0,
        briefing_id: 2,
        state: State::Active,
        stored_next_due: Some(20),
        latest_generated_at: Some(10),
        delivery_count: Some(4),
    };
    #[test]
    fn keeps_latest_metadata_but_suppresses_inactive_next_due() {
        assert_eq!(briefing_card(0, 11, S).unwrap().next_due, Some(20));
        for state in [State::Paused, State::Cancelled] {
            let c = briefing_card(0, 11, Snapshot { state, ..S }).unwrap();
            assert_eq!(
                (
                    c.next_due,
                    c.latest_generated_at,
                    c.delivery_count,
                    c.latest_only
                ),
                (None, Some(10), Some(4), true)
            );
        }
    }
    #[test]
    fn unknowns_do_not_become_zero_and_mismatches_fail() {
        let s = Snapshot {
            latest_generated_at: None,
            delivery_count: None,
            ..S
        };
        assert_eq!(briefing_card(0, 11, s).unwrap().delivery_count, None);
        assert!(briefing_card(1, 11, S).is_err());
        assert!(briefing_card(0, 9, S).is_err());
    }
}
