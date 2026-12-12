//! Workout duration/count/distance totals from supplied entries (SR-147).
//! No inferred calorie burn, medical guidance, or sensor access.

pub const MAX_WORKOUTS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workout {
    pub duration_seconds: i64,
    pub distance_meters: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FitnessSummary {
    pub workout_count: usize,
    pub total_duration_seconds: i64,
    /// Sum of distances that were supplied.
    pub known_distance_meters: i64,
    pub missing_distance: usize,
    /// `None` while any workout has no distance.
    pub total_distance_meters: Option<i64>,
}

pub fn summarize(workouts: &[Workout]) -> Result<FitnessSummary, String> {
    if workouts.len() > MAX_WORKOUTS {
        return Err(format!(
            "{} workouts, maximum is {MAX_WORKOUTS}",
            workouts.len()
        ));
    }
    let mut total_duration = 0i64;
    let mut known_distance = 0i64;
    let mut missing_distance = 0usize;
    for workout in workouts {
        if workout.duration_seconds < 0 || workout.distance_meters.is_some_and(|d| d < 0) {
            return Err("duration and distance must be nonnegative".to_string());
        }
        total_duration = total_duration
            .checked_add(workout.duration_seconds)
            .ok_or("duration total overflowed")?;
        match workout.distance_meters {
            Some(distance) => {
                known_distance = known_distance
                    .checked_add(distance)
                    .ok_or("distance total overflowed")?;
            }
            None => missing_distance += 1,
        }
    }
    Ok(FitnessSummary {
        workout_count: workouts.len(),
        total_duration_seconds: total_duration,
        known_distance_meters: known_distance,
        missing_distance,
        total_distance_meters: (missing_distance == 0).then_some(known_distance),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workout(duration_seconds: i64, distance_meters: Option<i64>) -> Workout {
        Workout {
            duration_seconds,
            distance_meters,
        }
    }

    #[test]
    fn totals_with_missing_distance_reported() {
        let s = summarize(&[workout(1800, Some(5000)), workout(600, None)]).unwrap();
        assert_eq!(s.workout_count, 2);
        assert_eq!(s.total_duration_seconds, 2400);
        assert_eq!(s.known_distance_meters, 5000);
        assert_eq!(s.missing_distance, 1);
        assert_eq!(s.total_distance_meters, None);
    }

    #[test]
    fn complete_distance_and_empty_input() {
        let s = summarize(&[workout(60, Some(100)), workout(60, Some(200))]).unwrap();
        assert_eq!(s.total_distance_meters, Some(300));
        let empty = summarize(&[]).unwrap();
        assert_eq!(empty.total_distance_meters, Some(0));
    }

    #[test]
    fn rejects_negative_overflow_and_oversized() {
        assert!(summarize(&[workout(-1, None)]).is_err());
        assert!(summarize(&[workout(0, Some(-1))]).is_err());
        assert!(summarize(&[workout(i64::MAX, None), workout(1, None)]).is_err());
        assert!(summarize(&vec![workout(0, None); MAX_WORKOUTS + 1]).is_err());
    }
}
