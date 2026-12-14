//! Finite recurrence expansion with the system IANA zone database via Jiff.
use jiff::{
    civil::DateTime,
    tz::{AmbiguousOffset, TimeZone},
};
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Occurrence {
    pub due: i64,
    pub offset: i16,
    pub label: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expanded {
    pub dates: Vec<Occurrence>,
    pub skipped: Vec<String>,
}
pub fn expand(input: &str, zone_spec: &str) -> Result<Expanded, String> {
    let fields = zone_spec.split(';').map(str::trim).collect::<Vec<_>>();
    if fields.len() != 3
        || !matches!(fields[1], "earlier" | "later" | "reject")
        || !matches!(fields[2], "skip" | "reject")
    {
        return Err("Use IANA zone;earlier/later/reject;skip/reject (fold;gap).".into());
    }
    let zone = fields[0];
    if zone.len() > 64
        || !zone
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
        || !(zone == "UTC" || zone.contains('/'))
    {
        return Err("Enter a valid IANA timezone name.".into());
    }
    let tz = TimeZone::get(zone).map_err(|_| "Timezone unavailable in system database.")?;
    let lines = input
        .lines()
        .filter(|s| !s.trim().is_empty())
        .map(str::trim)
        .collect::<Vec<_>>();
    if lines.is_empty() || lines.len() > 50 {
        return Err("Supply 1–50 dates.".into());
    }
    let parse = |s: &str| -> Result<DateTime, String> {
        if s.len() != 16 || !s.is_ascii() || &s[10..11] != " " {
            return Err("Use YYYY-MM-DD HH:MM.".into());
        }
        s.parse::<DateTime>()
            .map_err(|_| "Invalid local date/time.".into())
    };
    let local = if lines.len() == 2
        && (lines[1].starts_with("daily ") || lines[1].starts_with("weekly "))
    {
        let (kind, n) = lines[1].split_once(' ').unwrap();
        let n = n
            .parse::<i32>()
            .ok()
            .filter(|n| (1..=50).contains(n))
            .ok_or("Recurrence count must be 1–50.")?;
        let start = parse(lines[0])?;
        (0..n)
            .map(|i| {
                start
                    .checked_add(jiff::Span::new().days(i * if kind == "weekly" { 7 } else { 1 }))
                    .map_err(|_| "Date outside supported range.".into())
            })
            .collect::<Result<Vec<_>, String>>()?
    } else {
        lines
            .iter()
            .map(|s| parse(s))
            .collect::<Result<Vec<_>, _>>()?
    };
    if local.windows(2).any(|p| p[0] >= p[1]) {
        return Err("Local dates must be strictly increasing.".into());
    }
    let mut dates = Vec::new();
    let mut skipped = Vec::new();
    for dt in local {
        let a = tz.to_ambiguous_timestamp(dt);
        let (ts, choice) = match a.offset() {
            AmbiguousOffset::Unambiguous { .. } => (a.unambiguous(), "unique"),
            AmbiguousOffset::Gap { .. } if fields[2] == "skip" => {
                skipped.push(format!("{dt} {zone}: skipped DST gap"));
                continue;
            }
            AmbiguousOffset::Gap { .. } => return Err(format!("{dt} does not exist in {zone}.")),
            AmbiguousOffset::Fold { .. } => match fields[1] {
                "earlier" => (a.earlier(), "earlier fold"),
                "later" => (a.later(), "later fold"),
                _ => {
                    return Err(format!(
                        "{dt} is ambiguous in {zone}; choose earlier or later."
                    ));
                }
            },
        };
        let ts = ts.map_err(|_| "Invalid occurrence instant.")?;
        let seconds = ts.to_zoned(tz.clone()).offset().seconds();
        if seconds % 60 != 0 || !(-50400..=50400).contains(&seconds) {
            return Err("Unsupported historical offset.".into());
        }
        dates.push(Occurrence {
            due: ts.as_second(),
            offset: (seconds / 60) as i16,
            label: format!("{dt} {zone} · {choice}"),
        });
    }
    if dates.is_empty() || dates.windows(2).any(|p| p[0].due >= p[1].due) {
        return Err("No unique increasing UTC occurrences.".into());
    }
    Ok(Expanded { dates, skipped })
}
/// A persistent daily or weekly wall-clock rule. The explicit DST policy
/// selects one side of a fold and skips nonexistent times.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub anchor: String,
    pub zone: String,
    pub days: i32,
}
impl Rule {
    pub fn parse(input: &str, zone: &str) -> Result<Option<Self>, String> {
        let lines = input
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>();
        if lines.len() != 2 || !matches!(lines[1], "daily forever" | "weekly forever") {
            return Ok(None);
        }
        let fields = zone.split(';').map(str::trim).collect::<Vec<_>>();
        if fields.len() != 3 || !matches!(fields[1], "earlier" | "later") || fields[2] != "skip" {
            return Err(
                "Indefinite routines require an explicit earlier/later fold and skip gap policy."
                    .into(),
            );
        }
        let rule = Self {
            anchor: lines[0].into(),
            zone: zone.into(),
            days: if lines[1] == "daily forever" { 1 } else { 7 },
        };
        rule.next_after(0)?;
        Ok(Some(rule))
    }
    pub fn next_after(&self, after: i64) -> Result<Occurrence, String> {
        if !matches!(self.days, 1 | 7) || self.anchor.len() != 16 || self.zone.len() > 96 {
            return Err("Invalid wall-clock rule.".into());
        }
        let f = self.zone.split(';').map(str::trim).collect::<Vec<_>>();
        if f.len() != 3
            || !matches!(f[1], "earlier" | "later")
            || f[2] != "skip"
            || !(f[0] == "UTC" || f[0].contains('/'))
            || !f[0]
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
        {
            return Err("Invalid named timezone rule.".into());
        }
        let tz = TimeZone::get(f[0]).map_err(|_| "Timezone unavailable.")?;
        let anchor = self
            .anchor
            .parse::<DateTime>()
            .map_err(|_| "Invalid anchor.")?;
        if !(1970..=2100).contains(&anchor.year())
            || anchor.second() != 0
            || anchor.subsec_nanosecond() != 0
        {
            return Err("Unsupported anchor.".into());
        }
        let at = jiff::Timestamp::from_second(after)
            .map_err(|_| "Invalid current time.")?
            .to_zoned(tz.clone())
            .datetime();
        // Jump over elapsed days in civil time, then resolve the candidate
        // against the named zone. Work remains bounded after years offline.
        let civil_epoch = |dt: DateTime| {
            TimeZone::UTC
                .to_timestamp(dt)
                .map(|t| t.as_second())
                .map_err(|_| "Invalid civil date.")
        };
        let days = (civil_epoch(at)? - civil_epoch(anchor)?)
            .div_euclid(86400)
            .max(0);
        let base = days.div_euclid(i64::from(self.days)) * i64::from(self.days);
        for i in 0..8 {
            let n = i32::try_from(base + i * i64::from(self.days))
                .map_err(|_| "Routine date limit.")?;
            let dt = anchor
                .checked_add(jiff::Span::new().days(n))
                .map_err(|_| "Routine date limit.")?;
            if dt.year() > 2100 {
                return Err("Routine exceeds supported year 2100.".into());
            }
            let a = tz.to_ambiguous_timestamp(dt);
            let (ts, choice) = match a.offset() {
                AmbiguousOffset::Gap { .. } => continue,
                AmbiguousOffset::Unambiguous { .. } => (a.unambiguous(), "unique"),
                AmbiguousOffset::Fold { .. } if f[1] == "earlier" => (a.earlier(), "earlier fold"),
                AmbiguousOffset::Fold { .. } => (a.later(), "later fold"),
            };
            let ts = ts.map_err(|_| "Invalid occurrence.")?;
            if ts.as_second() <= after {
                continue;
            }
            let secs = ts.to_zoned(tz.clone()).offset().seconds();
            if secs % 60 != 0 || !(-50400..=50400).contains(&secs) {
                return Err("Unsupported offset.".into());
            }
            return Ok(Occurrence {
                due: ts.as_second(),
                offset: (secs / 60) as i16,
                label: format!("{dt} {} · {choice}", f[0]),
            });
        }
        Err("No occurrence within bounded search.".into())
    }
}
/// Recheck resolved local/UTC binding using the immutable reviewed rule.
pub fn validate_identity(rule: &Rule, bot: i64, id: i64, o: &Occurrence) -> Result<(), String> {
    use crate::routine_occurrence_identity::{OccurrenceKey, RecurrenceKey, validate_occurrences};
    use crate::zoned_occurrence_policy::UtcCandidate;
    let zone = rule.zone.split(';').next().ok_or("Missing zone.")?.trim();
    let key = RecurrenceKey {
        owner_agent: bot,
        routine_id: id,
        revision: 1,
        zone,
    };
    let original_local =
        crate::local_time_offset::from_epoch_seconds(o.due, o.offset).map_err(str::to_owned)?;
    validate_occurrences(
        key,
        &[OccurrenceKey {
            recurrence: key,
            original_local,
            instant: UtcCandidate {
                epoch_seconds: o.due,
                offset_minutes: o.offset,
            },
        }],
    )
    .map_err(str::to_owned)
}
pub fn migrate(tx: &rusqlite::Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch("CREATE TABLE IF NOT EXISTS zoned_schedule_rules(schedule_id INTEGER PRIMARY KEY REFERENCES scheduled_proposals(id),rule TEXT NOT NULL CHECK(length(rule)<=512));")
}
pub fn rule(c: &rusqlite::Connection, id: i64) -> rusqlite::Result<Option<Rule>> {
    use rusqlite::OptionalExtension;
    let raw: Option<String> = c
        .query_row(
            "SELECT rule FROM zoned_schedule_rules WHERE schedule_id=?",
            [id],
            |r| r.get(0),
        )
        .optional()?;
    raw.map(|s| serde_json::from_str::<Rule>(&s).map_err(|_| rusqlite::Error::InvalidQuery))
        .transpose()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weekly_recurrence_handles_dst_gap_and_fold() {
        let e = expand("2027-03-07 02:30\nweekly 3", "America/Chicago;earlier;skip").unwrap();
        assert_eq!(e.dates.len(), 2);
        assert_eq!(e.skipped.len(), 1);
        assert_eq!(e.dates[0].offset, -360);
        assert_eq!(e.dates[1].offset, -300);
        assert!(expand("2027-03-14 02:30", "America/Chicago;earlier;reject").is_err());
        let a = expand("2027-11-07 01:30", "America/Chicago;earlier;reject").unwrap();
        let b = expand("2027-11-07 01:30", "America/Chicago;later;reject").unwrap();
        assert_eq!(b.dates[0].due - a.dates[0].due, 3600);
        assert!(expand("2027-11-07 01:30", "America/Chicago;reject;reject").is_err());
        assert!(expand("2027-01-01 00:00", "Invalid/Zone;earlier;skip").is_err());
    }
    fn rule(anchor: &str, cadence: &str, zone: &str) -> Rule {
        Rule::parse(
            &format!(
                "{anchor}
{cadence}"
            ),
            zone,
        )
        .unwrap()
        .unwrap()
    }
    #[test]
    fn daily_rule_skips_dst_gap_and_never_fabricates_local_time() {
        let r = rule(
            "2027-03-13 02:30",
            "daily forever",
            "America/Chicago;earlier;skip",
        );
        let first = r.next_after(0).unwrap();
        assert_eq!(first.offset, -360);
        assert!(first.label.contains("2027-03-13"));
        // 2027-03-14 02:30 does not exist in Chicago (spring forward):
        // next is 2027-03-15 02:30 CDT, exactly 47 elapsed hours later.
        let next = r.next_after(first.due).unwrap();
        assert!(next.label.contains("2027-03-15"), "{}", next.label);
        assert_eq!(next.offset, -300);
        assert_eq!(next.due - first.due, 47 * 3600);
    }
    #[test]
    fn daily_rule_fold_choice_is_single_and_exact() {
        let mut dues = Vec::new();
        for fold in ["earlier", "later"] {
            let r = rule(
                "2027-11-06 01:30",
                "daily forever",
                &format!("America/Chicago;{fold};skip"),
            );
            let first = r.next_after(0).unwrap();
            let folded = r.next_after(first.due).unwrap();
            assert!(folded.label.contains("2027-11-07"), "{}", folded.label);
            assert!(folded.label.contains(&format!("{fold} fold")));
            // No second dispatch at the other fold instant.
            let after = r.next_after(folded.due).unwrap();
            assert!(after.label.contains("2027-11-08"), "{}", after.label);
            dues.push(folded);
        }
        assert_eq!(dues[0].offset, -300);
        assert_eq!(dues[1].offset, -360);
        assert_eq!(dues[1].due - dues[0].due, 3600);
    }
    #[test]
    fn rule_boundary_is_strict_and_clock_skew_never_regresses() {
        let r = rule("2027-01-04 09:00", "weekly forever", "UTC;earlier;skip");
        let first = r.next_after(0).unwrap();
        assert_eq!(r.next_after(first.due - 1).unwrap(), first);
        assert_eq!(r.next_after(first.due - 86_400).unwrap(), first);
        let next = r.next_after(first.due).unwrap();
        assert_eq!(next.due - first.due, 7 * 86_400);
        assert_eq!(next.offset, 0);
    }
    #[test]
    fn rule_long_offline_jump_lands_on_next_natural_due_only() {
        let r = rule("2020-01-06 09:00", "weekly forever", "UTC;earlier;skip");
        let first = r.next_after(0).unwrap();
        // Exactly on the 52nd weekly occurrence after a long offline gap:
        // only the next natural due is returned, no catch-up burst.
        let on_slot = first.due + 52 * 7 * 86_400;
        let next = r.next_after(on_slot).unwrap();
        assert_eq!(next.due, on_slot + 7 * 86_400);
        let daily = rule(
            "2020-01-01 02:30",
            "daily forever",
            "America/Chicago;later;skip",
        );
        let d0 = daily.next_after(0).unwrap();
        let jumped = daily.next_after(d0.due + 2000 * 86_400).unwrap();
        assert!(jumped.due > d0.due + 2000 * 86_400);
        assert!(jumped.due <= d0.due + 2002 * 86_400);
    }
    #[test]
    fn weekly_interval_elapsed_hours_shrink_and_stretch_across_dst() {
        // Spring: 2027-03-07 09:00 CST -> 2027-03-14 09:00 CDT = 167h.
        let spring = rule(
            "2027-03-07 09:00",
            "weekly forever",
            "America/Chicago;earlier;skip",
        );
        let a = spring.next_after(0).unwrap();
        let b = spring.next_after(a.due).unwrap();
        assert_eq!((a.offset, b.offset), (-360, -300));
        assert_eq!(b.due - a.due, 167 * 3600);
        // Fall: 2027-10-31 09:00 CDT -> 2027-11-07 09:00 CST = 169h.
        let fall = rule(
            "2027-10-31 09:00",
            "weekly forever",
            "America/Chicago;earlier;skip",
        );
        let a = fall.next_after(0).unwrap();
        let b = fall.next_after(a.due).unwrap();
        assert_eq!((a.offset, b.offset), (-300, -360));
        assert_eq!(b.due - a.due, 169 * 3600);
    }
    #[test]
    fn iterated_daily_next_after_is_monotonic_across_both_dst_transitions() {
        let r = rule(
            "2027-01-01 02:30",
            "daily forever",
            "America/Chicago;earlier;skip",
        );
        let mut prev = r.next_after(0).unwrap();
        let mut gaps = std::collections::BTreeSet::new();
        for _ in 0..400 {
            let next = r.next_after(prev.due).unwrap();
            assert!(next.due > prev.due, "non-monotonic at {}", next.label);
            gaps.insert((next.due - prev.due) / 3600);
            prev = next;
        }
        // 23h never occurs at 02:30 (gap day is skipped whole): the matrix
        // is exactly normal 24h, fold-stretched 25h, gap-skip 47h.
        assert_eq!(gaps, std::collections::BTreeSet::from([24, 25, 47]));
    }
    #[test]
    fn weekly_anchor_inside_dst_gap_skips_to_next_week_not_fabricated() {
        // Anchor itself is nonexistent (2027-03-14 02:30 Chicago).
        let r = rule(
            "2027-03-14 02:30",
            "weekly forever",
            "America/Chicago;earlier;skip",
        );
        let first = r.next_after(0).unwrap();
        assert!(first.label.contains("2027-03-21"), "{}", first.label);
        assert_eq!(first.offset, -300);
    }
    #[test]
    fn next_after_before_anchor_returns_anchor_never_a_past_occurrence() {
        let r = rule("2027-06-01 09:00", "daily forever", "UTC;earlier;skip");
        let first = r.next_after(0).unwrap();
        assert_eq!(r.next_after(first.due - 10 * 365 * 86_400).unwrap(), first);
        assert_eq!(r.next_after(-1).unwrap(), first);
        // Extreme hostile clock values fail closed, never panic.
        assert!(r.next_after(i64::MAX).is_err());
    }
    #[test]
    fn rule_rejects_unsafe_or_malformed_policies() {
        assert!(
            Rule::parse(
                "2027-01-01 09:00
daily forever",
                "UTC;reject;skip"
            )
            .is_err()
        );
        assert!(
            Rule::parse(
                "2027-01-01 09:00
daily forever",
                "UTC;earlier;reject"
            )
            .is_err()
        );
        assert!(
            Rule::parse(
                "2027-01-01 09:00
hourly forever",
                "UTC;earlier;skip"
            )
            .unwrap()
            .is_none()
        );
        let bad_days = Rule {
            anchor: "2027-01-01 09:00".into(),
            zone: "UTC;earlier;skip".into(),
            days: 2,
        };
        assert!(bad_days.next_after(0).is_err());
        let bad_zone = Rule {
            anchor: "2027-01-01 09:00".into(),
            zone: "Invalid/Zone;earlier;skip".into(),
            days: 1,
        };
        assert!(bad_zone.next_after(0).is_err());
    }
}
