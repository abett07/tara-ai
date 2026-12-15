#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Ordered,
    Shipped,
    Delivered,
    Cancelled,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    PastExpectedDate,
    DueToday,
    Upcoming,
    UnknownExpectedDate,
    UnknownStatus,
    Terminal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observation {
    pub id: u64,
    pub observed_day: i32,
    pub status: Status,
    pub expected_day: Option<i32>,
}

pub fn classify(
    as_of: i32,
    history: &[Observation],
) -> Result<(Observation, Attention), &'static str> {
    if history.is_empty() || history.len() > 100 {
        return Err("invalid history length");
    }
    let mut seen_ids = std::collections::HashSet::new();
    let mut seen_days = std::collections::HashSet::new();
    let mut best: Option<&Observation> = None;
    for o in history {
        if o.id == 0 {
            return Err("invalid id");
        }
        if !seen_ids.insert(o.id) {
            return Err("duplicate id");
        }
        if o.observed_day < 0 {
            return Err("invalid observed_day");
        }
        if o.observed_day > as_of {
            return Err("future observation");
        }
        if !seen_days.insert(o.observed_day) {
            return Err("duplicate observed_day");
        }
        if let Some(e) = o.expected_day {
            if e < 0 {
                return Err("invalid expected_day");
            }
        }
        if best.is_none() || o.observed_day > best.unwrap().observed_day {
            best = Some(o);
        }
    }
    let latest = *best.unwrap();
    let attention = match latest.status {
        Status::Delivered | Status::Cancelled => Attention::Terminal,
        Status::Unknown => Attention::UnknownStatus,
        Status::Ordered | Status::Shipped => match latest.expected_day {
            None => Attention::UnknownExpectedDate,
            Some(e) => {
                if e < as_of {
                    Attention::PastExpectedDate
                } else if e == as_of {
                    Attention::DueToday
                } else {
                    Attention::Upcoming
                }
            }
        },
    };
    Ok((latest, attention))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unordered_selection() {
        let obs = vec![
            Observation {
                id: 1,
                observed_day: 5,
                status: Status::Ordered,
                expected_day: Some(10),
            },
            Observation {
                id: 2,
                observed_day: 3,
                status: Status::Shipped,
                expected_day: Some(7),
            },
            Observation {
                id: 3,
                observed_day: 8,
                status: Status::Ordered,
                expected_day: Some(12),
            },
        ];
        let (sel, att) = classify(10, &obs).unwrap();
        assert_eq!(sel.observed_day, 8);
        assert_eq!(sel.status, Status::Ordered);
        assert_eq!(sel.expected_day, Some(12));
        assert_eq!(att, Attention::Upcoming);
    }

    #[test]
    fn no_inheritance() {
        let obs = vec![
            Observation {
                id: 1,
                observed_day: 2,
                status: Status::Delivered,
                expected_day: Some(5),
            },
            Observation {
                id: 2,
                observed_day: 6,
                status: Status::Ordered,
                expected_day: None,
            },
        ];
        let (sel, att) = classify(6, &obs).unwrap();
        assert_eq!(sel.expected_day, None);
        assert_eq!(sel.status, Status::Ordered);
        assert_eq!(att, Attention::UnknownExpectedDate);
    }

    #[test]
    fn terminal_precedence() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 3,
            status: Status::Delivered,
            expected_day: None,
        }];
        let (_, att) = classify(3, &obs).unwrap();
        assert_eq!(att, Attention::Terminal);
    }

    #[test]
    fn cancelled_terminal() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 4,
            status: Status::Cancelled,
            expected_day: Some(10),
        }];
        let (_, att) = classify(10, &obs).unwrap();
        assert_eq!(att, Attention::Terminal);
    }

    #[test]
    fn unknown_status_precedence() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 5,
            status: Status::Unknown,
            expected_day: Some(8),
        }];
        let (_, att) = classify(8, &obs).unwrap();
        assert_eq!(att, Attention::UnknownStatus);
    }

    #[test]
    fn due_today() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 3,
            status: Status::Shipped,
            expected_day: Some(7),
        }];
        let (_, att) = classify(7, &obs).unwrap();
        assert_eq!(att, Attention::DueToday);
    }

    #[test]
    fn past_expected() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 2,
            status: Status::Ordered,
            expected_day: Some(5),
        }];
        let (_, att) = classify(6, &obs).unwrap();
        assert_eq!(att, Attention::PastExpectedDate);
    }

    #[test]
    fn duplicate_ids_rejected() {
        let obs = vec![
            Observation {
                id: 1,
                observed_day: 2,
                status: Status::Ordered,
                expected_day: Some(5),
            },
            Observation {
                id: 1,
                observed_day: 3,
                status: Status::Shipped,
                expected_day: Some(7),
            },
        ];
        assert!(classify(5, &obs).is_err());
    }

    #[test]
    fn duplicate_days_rejected() {
        let obs = vec![
            Observation {
                id: 1,
                observed_day: 3,
                status: Status::Ordered,
                expected_day: Some(5),
            },
            Observation {
                id: 2,
                observed_day: 3,
                status: Status::Shipped,
                expected_day: Some(7),
            },
        ];
        assert!(classify(5, &obs).is_err());
    }

    #[test]
    fn future_observation_rejected() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 10,
            status: Status::Ordered,
            expected_day: Some(15),
        }];
        assert!(classify(5, &obs).is_err());
    }

    #[test]
    fn invalid_id_rejected() {
        let obs = vec![Observation {
            id: 0,
            observed_day: 2,
            status: Status::Ordered,
            expected_day: Some(5),
        }];
        assert!(classify(5, &obs).is_err());
    }

    #[test]
    fn invalid_expected_day_rejected() {
        let obs = vec![Observation {
            id: 1,
            observed_day: 2,
            status: Status::Ordered,
            expected_day: Some(-1),
        }];
        assert!(classify(5, &obs).is_err());
    }

    #[test]
    fn empty_history_rejected() {
        assert!(classify(5, &[]).is_err());
    }
}
