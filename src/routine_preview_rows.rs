//! Present scheduler-computed occurrences for dry-run review after access
//! checks. Even Active rows are previews, not runnable proposals.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoutineState {
    Active,
    Paused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoutinePreviewRow {
    pub owner_agent: i64,
    pub schedule_id: i64,
    pub occurrence: u64,
    pub state: RoutineState,
}

/// Occurrences are already computed positive Unix seconds through year 9999.
pub fn routine_preview_rows(
    owner_agent: i64,
    schedule_id: i64,
    state: RoutineState,
    occurrences: &[u64],
) -> Result<Vec<RoutinePreviewRow>, &'static str> {
    if owner_agent < 0 || schedule_id <= 0 || occurrences.len() > 50 {
        return Err("invalid owner, schedule or occurrence count");
    }
    if occurrences
        .iter()
        .any(|time| !(1..=253_402_300_799).contains(time))
        || occurrences.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err("occurrences must be in bounds and strictly increasing");
    }
    Ok(occurrences
        .iter()
        .map(|&occurrence| RoutinePreviewRow {
            owner_agent,
            schedule_id,
            occurrence,
            state,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_identity_order_and_pause_status() {
        let rows = routine_preview_rows(0, 2, RoutineState::Paused, &[1, 9]).unwrap();
        assert_eq!(
            rows.iter().map(|r| r.occurrence).collect::<Vec<_>>(),
            [1, 9]
        );
        assert_eq!(
            rows[0],
            RoutinePreviewRow {
                owner_agent: 0,
                schedule_id: 2,
                occurrence: 1,
                state: RoutineState::Paused
            }
        );
        assert!(
            routine_preview_rows(0, 2, RoutineState::Active, &[])
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn rejects_malformed_or_unsorted_supplied_schedule() {
        let state = RoutineState::Active;
        for times in [
            &[4, 4][..],
            &[9, 1],
            &[0],
            &[253_402_300_800],
            &[u64::MAX],
            &[1; 51],
        ] {
            assert!(routine_preview_rows(0, 2, state, times).is_err());
        }
        assert!(routine_preview_rows(-1, 2, state, &[4]).is_err());
        assert!(routine_preview_rows(0, 0, state, &[4]).is_err());
    }
}
