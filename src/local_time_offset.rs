//! Fixed-offset Gregorian conversion for local years 1970–2100, inclusive.
//! Offset is minutes east of UTC (±14 hours). No clock, leap seconds or DST.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalTime {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
}

fn month_days(year: i32, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}
fn year_days(year: i32) -> i64 {
    337 + i64::from(month_days(year, 2))
}
fn offset_seconds(minutes: i16) -> Result<i64, &'static str> {
    if !(-840..=840).contains(&minutes) {
        return Err("UTC offset outside ±14 hours");
    }
    Ok(i64::from(minutes) * 60)
}

pub fn to_epoch_seconds(local: LocalTime, offset_minutes: i16) -> Result<i64, &'static str> {
    let LocalTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    } = local;
    if !(1970..=2100).contains(&year)
        || !(1..=month_days(year, month)).contains(&day)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return Err("invalid local Gregorian date or time");
    }
    let days = (1970..year).map(year_days).sum::<i64>()
        + (1..month)
            .map(|m| i64::from(month_days(year, m)))
            .sum::<i64>()
        + i64::from(day - 1);
    let seconds =
        days * 86_400 + i64::from(hour) * 3600 + i64::from(minute) * 60 + i64::from(second);
    seconds
        .checked_sub(offset_seconds(offset_minutes)?)
        .ok_or("epoch overflow")
}

pub fn from_epoch_seconds(epoch: i64, offset_minutes: i16) -> Result<LocalTime, &'static str> {
    let local = epoch
        .checked_add(offset_seconds(offset_minutes)?)
        .ok_or("local time overflow")?;
    let mut days = local.div_euclid(86_400);
    if days < 0 {
        return Err("local time before 1970");
    }
    let mut year = 1970;
    while year <= 2100 && days >= year_days(year) {
        days -= year_days(year);
        year += 1;
    }
    if year > 2100 {
        return Err("local time after 2100");
    }
    let mut month = 1;
    while days >= i64::from(month_days(year, month)) {
        days -= i64::from(month_days(year, month));
        month += 1;
    }
    let time = local.rem_euclid(86_400);
    Ok(LocalTime {
        year,
        month,
        day: (days + 1) as u8,
        hour: (time / 3600) as u8,
        minute: (time / 60 % 60) as u8,
        second: (time % 60) as u8,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    const START: LocalTime = LocalTime {
        year: 1970,
        month: 1,
        day: 1,
        hour: 0,
        minute: 0,
        second: 0,
    };
    #[test]
    fn converts_leap_days_and_crosses_utc_date_boundaries() {
        let leap = LocalTime {
            year: 2000,
            month: 2,
            day: 29,
            ..START
        };
        assert_eq!(to_epoch_seconds(leap, 0), Ok(951_782_400));
        assert_eq!(to_epoch_seconds(START, 60), Ok(-3600));
        assert_eq!(from_epoch_seconds(-3600, 60), Ok(START));
        let end = LocalTime {
            year: 2100,
            month: 12,
            day: 31,
            hour: 23,
            minute: 59,
            second: 59,
        };
        for local in [START, leap, end] {
            for offset in [-840, -330, 0, 345, 840] {
                assert_eq!(
                    from_epoch_seconds(to_epoch_seconds(local, offset).unwrap(), offset),
                    Ok(local)
                );
            }
        }
    }
    #[test]
    fn rejects_invalid_dates_offsets_and_extreme_epochs() {
        for local in [
            LocalTime {
                year: 2100,
                month: 2,
                day: 29,
                ..START
            },
            LocalTime { month: 0, ..START },
            LocalTime { day: 0, ..START },
            LocalTime {
                second: 60,
                ..START
            },
            LocalTime {
                year: 2101,
                ..START
            },
        ] {
            assert!(to_epoch_seconds(local, 0).is_err());
        }
        assert!(to_epoch_seconds(START, 841).is_err());
        assert!(from_epoch_seconds(i64::MAX, 60).is_err());
        assert!(from_epoch_seconds(-1, 0).is_err());
    }
}
