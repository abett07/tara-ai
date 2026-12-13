//! Strict five-field cron recurrence with an explicit IANA timezone.
//!
//! Supported fields are minute, hour, day-of-month, month and day-of-week.
//! Values, ranges, lists and steps are bounded; names, seconds, `@` macros,
//! `?`, out-of-range values and empty sets are rejected. Day-of-month and
//! day-of-week use the traditional Vixie OR rule when both are restricted.
//! A nonexistent DST wall time is skipped and an ambiguous one uses the
//! reviewed earlier/later choice.
use jiff::{
    civil::Date,
    tz::{AmbiguousOffset, TimeZone as Tz},
};
use serde::{Deserialize, Serialize};

pub const MAX_EXPRESSION: usize = 128;
pub const MAX_SEARCH_DAYS: i64 = 366 * 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fold {
    Earlier,
    Later,
}

impl Fold {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "earlier" => Ok(Self::Earlier),
            "later" => Ok(Self::Later),
            _ => Err("Use earlier or later for an ambiguous DST wall time.".into()),
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Earlier => "earlier fold",
            Self::Later => "later fold",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub expression: String,
    pub zone: String,
    pub fold: Fold,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Field {
    values: Vec<u8>,
    wildcard: bool,
}

impl Field {
    fn contains(&self, value: u8) -> bool {
        self.values.binary_search(&value).is_ok()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Expression {
    minutes: Field,
    hours: Field,
    days: Field,
    months: Field,
    weekdays: Field,
}

fn parse_value(raw: &str, min: u8, max: u8) -> Result<u8, String> {
    let value: u8 = raw
        .parse()
        .map_err(|_| "Cron values must be decimal integers.".to_string())?;
    if !(min..=max).contains(&value) {
        return Err(format!("Cron value {value} is outside {min}–{max}."));
    }
    Ok(value)
}

fn parse_field(raw: &str, min: u8, max: u8, weekday: bool) -> Result<Field, String> {
    if raw.is_empty() || raw.len() > 64 {
        return Err("Cron field is empty or too long.".into());
    }
    let wildcard = raw == "*";
    let mut seen = [false; 60];
    for part in raw.split(',') {
        if part.is_empty() || part.len() > 64 {
            return Err("Cron list contains an empty item.".into());
        }
        let (base, step) = match part.split_once('/') {
            Some((base, step)) => {
                if step.contains('/') {
                    return Err("Cron steps may not nest.".into());
                }
                let step: u8 = step
                    .parse()
                    .map_err(|_| "Cron step must be a positive integer.".to_string())?;
                if step == 0 {
                    return Err("Cron step must be positive.".into());
                }
                (base, step)
            }
            None => (part, 1),
        };
        let (low, high) = if base == "*" {
            (min, max)
        } else if let Some((low, high)) = base.split_once('-') {
            let low = parse_value(low, min, max)?;
            let high = parse_value(high, min, max)?;
            if low > high {
                return Err("Cron range start must not exceed its end.".into());
            }
            (low, high)
        } else {
            let value = parse_value(base, min, max)?;
            if step != 1 {
                return Err("A cron step requires a wildcard or range.".into());
            }
            (value, value)
        };
        if step > max - min + 1 {
            return Err("Cron step exceeds the field span.".into());
        }
        let mut value = low;
        loop {
            seen[value as usize] = true;
            match value.checked_add(step) {
                Some(next) if next <= high => value = next,
                _ => break,
            }
        }
    }
    let mut values = seen
        .iter()
        .enumerate()
        .filter_map(|(value, on)| on.then_some(value as u8))
        .collect::<Vec<_>>();
    if weekday {
        // 7 is an accepted spelling of Sunday; normalize to 0.
        if let Some(position) = values.iter().position(|v| *v == 7) {
            values.remove(position);
            if !values.contains(&0) {
                values.push(0);
                values.sort_unstable();
            }
        }
    }
    if values.is_empty() || values.len() > (max - min + 1) as usize {
        return Err("Cron field has no usable values.".into());
    }
    Ok(Field { values, wildcard })
}

fn parse_expression(expression: &str) -> Result<Expression, String> {
    let fields = expression.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 5 || expression.len() > MAX_EXPRESSION || !expression.is_ascii() {
        return Err("Use exactly five ASCII cron fields: minute hour day month weekday.".into());
    }
    Ok(Expression {
        minutes: parse_field(fields[0], 0, 59, false)?,
        hours: parse_field(fields[1], 0, 23, false)?,
        days: parse_field(fields[2], 1, 31, false)?,
        months: parse_field(fields[3], 1, 12, false)?,
        weekdays: parse_field(fields[4], 0, 7, true)?,
    })
}

fn valid_zone(zone: &str) -> bool {
    zone.len() <= 64
        && (zone == "UTC" || zone.contains('/'))
        && zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

impl Rule {
    pub fn parse(expression: &str, zone: &str, fold: &str) -> Result<Self, String> {
        if !valid_zone(zone) {
            return Err("Enter a valid IANA timezone name.".into());
        }
        Tz::get(zone).map_err(|_| "Timezone unavailable in the system database.".to_string())?;
        let rule = Self {
            expression: expression.trim().to_owned(),
            zone: zone.to_owned(),
            fold: Fold::parse(fold)?,
        };
        rule.parse_expression()?;
        rule.next_after(0)?;
        Ok(rule)
    }

    fn parse_expression(&self) -> Result<Expression, String> {
        parse_expression(&self.expression)
    }

    fn day_matches(&self, expression: &Expression, date: Date) -> bool {
        if !expression.months.contains(date.month() as u8) {
            return false;
        }
        let dom = expression.days.contains(date.day() as u8);
        let dow = expression
            .weekdays
            .contains(date.weekday().to_sunday_zero_offset() as u8);
        match (expression.days.wildcard, expression.weekdays.wildcard) {
            (true, true) => true,
            (true, false) => dow,
            (false, true) => dom,
            (false, false) => dom || dow,
        }
    }

    /// First occurrence strictly after `after` (UTC epoch seconds). Missed
    /// slots are not replayed; callers persist only the returned occurrence.
    pub fn next_after(&self, after: i64) -> Result<crate::zoned_calendar::Occurrence, String> {
        let expression = self.parse_expression()?;
        if !valid_zone(&self.zone) {
            return Err("Invalid named timezone rule.".into());
        }
        let tz = Tz::get(&self.zone).map_err(|_| "Timezone unavailable.".to_string())?;
        let local = jiff::Timestamp::from_second(after)
            .map_err(|_| "Unsupported current time.".to_string())?
            .to_zoned(tz.clone())
            .datetime();
        let mut date = local.date();
        for _ in 0..MAX_SEARCH_DAYS {
            if self.day_matches(&expression, date) {
                for hour in &expression.hours.values {
                    for minute in &expression.minutes.values {
                        let candidate = date.at(*hour as i8, *minute as i8, 0, 0);
                        let ambiguous = tz.to_ambiguous_timestamp(candidate);
                        let timestamp = match ambiguous.offset() {
                            AmbiguousOffset::Unambiguous { .. } => ambiguous.unambiguous(),
                            AmbiguousOffset::Gap { .. } => continue,
                            AmbiguousOffset::Fold { .. } => match self.fold {
                                Fold::Earlier => ambiguous.earlier(),
                                Fold::Later => ambiguous.later(),
                            },
                        };
                        let timestamp = match timestamp {
                            Ok(timestamp) => timestamp,
                            Err(_) => continue,
                        };
                        if timestamp.as_second() <= after {
                            continue;
                        }
                        let offset = timestamp.to_zoned(tz.clone()).offset().seconds();
                        if offset % 60 != 0 || !(-50_400..=50_400).contains(&offset) {
                            return Err("Unsupported historical timezone offset.".into());
                        }
                        return Ok(crate::zoned_calendar::Occurrence {
                            due: timestamp.as_second(),
                            offset: (offset / 60) as i16,
                            label: format!("{candidate} {} · {}", self.zone, self.fold.label()),
                        });
                    }
                }
            }
            date = date
                .checked_add(jiff::Span::new().days(1))
                .map_err(|_| "Cron recurrence left the supported date range.".to_string())?;
        }
        Err("No cron occurrence within five years.".into())
    }

    pub fn label(&self) -> String {
        format!("{} · {}", self.expression, self.zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::DateTime;

    fn epoch(local: &str, zone: &str) -> i64 {
        local
            .parse::<DateTime>()
            .unwrap()
            .to_zoned(Tz::get(zone).unwrap())
            .unwrap()
            .timestamp()
            .as_second()
    }

    fn local(epoch: i64, zone: &str) -> String {
        jiff::Timestamp::from_second(epoch)
            .unwrap()
            .to_zoned(Tz::get(zone).unwrap())
            .datetime()
            .to_string()
    }

    #[test]
    fn every_minute_is_strictly_after_and_advances() {
        let rule = Rule::parse("* * * * *", "UTC", "earlier").unwrap();
        let first = rule.next_after(0).unwrap();
        assert_eq!(first.due, 60);
        let second = rule.next_after(first.due).unwrap();
        assert_eq!(second.due, 120);
        assert_eq!(rule.next_after(125).unwrap().due, 180);
    }

    #[test]
    fn ranges_steps_lists_and_weekday_seven_are_supported() {
        let rule = Rule::parse("0,30 9-11 * * 1-5", "UTC", "earlier").unwrap();
        let first = rule.next_after(epoch("2027-01-04 00:00", "UTC")).unwrap();
        assert_eq!(local(first.due, "UTC"), "2027-01-04T09:00:00");
        let sunday = Rule::parse("0 0 * * 7", "UTC", "earlier").unwrap();
        let next = sunday.next_after(epoch("2027-01-04 00:00", "UTC")).unwrap();
        assert_eq!(local(next.due, "UTC"), "2027-01-10T00:00:00");
        assert!(Rule::parse("*/15 * * * *", "UTC", "earlier").is_ok());
    }

    #[test]
    fn malformed_names_seconds_and_out_of_range_values_are_rejected() {
        for bad in [
            "",
            "* * * *",
            "0 0 1 1 1 2027",
            "60 * * * *",
            "0 24 * * *",
            "0 0 0 * *",
            "0 0 * 13 *",
            "0 0 * * 8",
            "*/0 * * * *",
            "5/10 * * * *",
            "1-0 * * * *",
            "MON * * * *",
            "? * * * *",
            "@daily",
            "0 0 * * *,",
        ] {
            assert!(Rule::parse(bad, "UTC", "earlier").is_err(), "{bad}");
        }
        assert!(Rule::parse("* * * * *", "Invalid/Zone", "earlier").is_err());
        assert!(Rule::parse("* * * * *", "UTC", "nearest").is_err());
        assert!(Rule::parse("* * * * *", "../../etc/passwd", "earlier").is_err());
    }

    #[test]
    fn day_of_month_and_weekday_use_or_semantics() {
        let rule = Rule::parse("0 0 13 * 5", "UTC", "earlier").unwrap();
        let jan13 = epoch("2027-01-13 00:00", "UTC");
        assert_eq!(rule.next_after(jan13 - 1).unwrap().due, jan13);
        let friday = epoch("2027-01-15 00:00", "UTC");
        assert_eq!(rule.next_after(jan13).unwrap().due, friday);
        let both = Rule::parse("0 0 1 * *", "UTC", "earlier").unwrap();
        assert_eq!(
            local(
                both.next_after(epoch("2027-01-01 00:00", "UTC"))
                    .unwrap()
                    .due,
                "UTC"
            ),
            "2027-02-01T00:00:00"
        );
    }

    #[test]
    fn dst_gap_is_skipped_and_fold_uses_reviewed_choice() {
        let zone = "America/Chicago";
        let gap = Rule::parse("30 2 * * *", zone, "earlier").unwrap();
        let next = gap.next_after(epoch("2027-03-14 01:00", zone)).unwrap();
        assert_eq!(local(next.due, zone), "2027-03-15T02:30:00");

        let earlier = Rule::parse("30 1 * * *", zone, "earlier").unwrap();
        let later = Rule::parse("30 1 * * *", zone, "later").unwrap();
        let start = epoch("2027-11-07 00:00", zone);
        let a = earlier.next_after(start).unwrap();
        let b = later.next_after(start).unwrap();
        assert_eq!(b.due - a.due, 3600);
        assert_eq!(local(a.due, zone), "2027-11-07T01:30:00");
        assert_eq!(local(b.due, zone), "2027-11-07T01:30:00");
    }

    #[test]
    fn missed_slots_coalesce_to_the_next_future_occurrence() {
        let rule = Rule::parse("0 9 * * *", "UTC", "earlier").unwrap();
        let now = epoch("2027-01-10 12:00", "UTC");
        let next = rule.next_after(now).unwrap();
        assert_eq!(local(next.due, "UTC"), "2027-01-11T09:00:00");
    }

    #[test]
    fn impossible_calendar_date_is_bounded() {
        // Reject impossible dates at creation; persisted/tampered rules must also stay bounded.
        assert!(Rule::parse("0 0 30 2 *", "UTC", "earlier").is_err());
        let rule = Rule {
            expression: "0 0 30 2 *".into(),
            zone: "UTC".into(),
            fold: Fold::Earlier,
        };
        assert!(rule.next_after(0).is_err());
    }

    #[test]
    fn rule_round_trips_through_json() {
        let rule = Rule::parse("0 9 * * 1-5", "Europe/Berlin", "later").unwrap();
        let encoded = serde_json::to_string(&rule).unwrap();
        let decoded: Rule = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, rule);
        assert!(
            serde_json::from_str::<Rule>(
                r#"{"expression":"* * * * *","zone":"UTC","fold":"earlier","extra":1}"#
            )
            .is_err()
        );
    }
}
