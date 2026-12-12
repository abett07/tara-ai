//! Bounded sequence ordering and exclusive cursor paging for supplied events.

const MAX_EVENTS: usize = 500;
const MAX_PAGE: usize = 50;
const MAX_LABEL_BYTES: usize = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event<'a> {
    pub sequence: i64,
    pub timestamp: i64,
    pub label: &'a str,
}

#[derive(Debug, PartialEq, Eq)]
pub struct TimelinePage<'a> {
    pub events: Vec<Event<'a>>,
    /// Pass this as 'before' for the next page; None means the window is exhausted.
    pub next_cursor: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineError {
    TooManyEvents,
    InvalidLimit,
    InvalidCursor,
    InvalidSequence,
    InvalidLabel,
    DuplicateSequence,
}

pub fn timeline_page<'a>(
    events: &[Event<'a>],
    before: Option<i64>,
    limit: usize,
) -> Result<TimelinePage<'a>, TimelineError> {
    if events.len() > MAX_EVENTS {
        return Err(TimelineError::TooManyEvents);
    }
    if !(1..=MAX_PAGE).contains(&limit) {
        return Err(TimelineError::InvalidLimit);
    }
    if before.is_some_and(|id| id <= 0) {
        return Err(TimelineError::InvalidCursor);
    }

    for event in events {
        if event.sequence <= 0 {
            return Err(TimelineError::InvalidSequence);
        }
        if event.label.len() > MAX_LABEL_BYTES
            || event.label.trim().is_empty()
            || event.label.chars().any(char::is_control)
        {
            return Err(TimelineError::InvalidLabel);
        }
    }

    let mut ordered = events.to_vec();
    ordered.sort_unstable_by_key(|event| std::cmp::Reverse(event.sequence));
    if ordered.windows(2).any(|p| p[0].sequence == p[1].sequence) {
        return Err(TimelineError::DuplicateSequence);
    }
    if let Some(cursor) = before {
        ordered.retain(|event| event.sequence < cursor);
    }
    let next_cursor = (ordered.len() > limit).then(|| ordered[limit - 1].sequence);
    ordered.truncate(limit);
    Ok(TimelinePage {
        events: ordered,
        next_cursor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(sequence: i64, timestamp: i64) -> Event<'static> {
        Event {
            sequence,
            timestamp,
            label: "Synthetic event",
        }
    }

    #[test]
    fn pages_by_sequence_not_timestamp() {
        let data = [event(2, 60), event(9, 5), event(1, 35), event(6, 40)];
        let first = timeline_page(&data, None, 2).unwrap();
        assert_eq!(first.events, [data[1], data[3]]);
        assert_eq!(first.next_cursor, Some(6));
        let second = timeline_page(&data, first.next_cursor, 2).unwrap();
        assert_eq!(second.events, [data[0], data[2]]);
        assert_eq!(second.next_cursor, None);
        assert!(timeline_page(&data, Some(1), 2).unwrap().events.is_empty());
    }

    #[test]
    fn rejects_invalid_rows_even_outside_the_window() {
        assert_eq!(
            timeline_page(&[event(9, 0), event(9, 1)], Some(3), 1),
            Err(TimelineError::DuplicateSequence)
        );
        assert_eq!(
            timeline_page(&[event(0, 1)], None, 1),
            Err(TimelineError::InvalidSequence)
        );
        let long = "🗂".repeat(41);
        for label in [" ", "line\nbreak", &long] {
            assert_eq!(
                timeline_page(
                    &[Event {
                        label,
                        ..event(9, 0)
                    }],
                    Some(3),
                    1
                ),
                Err(TimelineError::InvalidLabel)
            );
        }
    }

    #[test]
    fn bounds_input_page_size_and_cursor() {
        let mut data: Vec<_> = (1..=500).map(|id| event(id, 0)).collect();
        let page = timeline_page(&data, None, 50).unwrap();
        assert_eq!((page.events.len(), page.next_cursor), (50, Some(451)));
        data.push(event(501, 0));
        assert_eq!(
            timeline_page(&data, None, 50),
            Err(TimelineError::TooManyEvents)
        );
        assert_eq!(
            timeline_page(&[], None, 51),
            Err(TimelineError::InvalidLimit)
        );
        assert_eq!(
            timeline_page(&[], None, 0),
            Err(TimelineError::InvalidLimit)
        );
        assert_eq!(
            timeline_page(&[], Some(0), 1),
            Err(TimelineError::InvalidCursor)
        );
    }
}
