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
}
