//! The one time format GitHub sends: `2026-12-03T10:00:00Z`, always in UTC.

/// Milliseconds since 1970 for a time GitHub wrote, or `None` for anything else.
pub(crate) fn millis_of(text: &str) -> Option<u64> {
    let text = text.strip_suffix('Z')?;
    let (date, time) = text.split_once('T')?;
    let mut date = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (date.next()?.ok()?, date.next()?.ok()?, date.next()?.ok()?);
    let time = time.split('.').next()?;
    let mut time = time.splitn(3, ':').map(str::parse::<i64>);
    let (hour, minute, second) = (time.next()?.ok()?, time.next()?.ok()?, time.next()?.ok()?);
    let fits =
        (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60 && second < 61;
    if !fits || year < 1970 {
        return None;
    }
    let seconds = days_since_1970(year, month, day) * 86_400 + hour * 3_600 + minute * 60 + second;
    u64::try_from(seconds).ok()?.checked_mul(1_000)
}

/// Howard Hinnant's days-from-civil, for the proleptic Gregorian calendar.
fn days_since_1970(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year - era * 400;
    let of_year = (153 * (month + if month > 2 { -3 } else { 9 }) + 2) / 5 + day - 1;
    let of_cycle = of_era * 365 + of_era / 4 - of_era / 100 + of_year;
    era * 146_097 + of_cycle - 719_468
}

#[cfg(test)]
mod tests {
    use super::millis_of;

    #[test]
    fn reads_the_times_github_writes() {
        assert_eq!(millis_of("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(millis_of("2000-03-01T00:00:01Z"), Some(951_868_801_000));
        assert_eq!(millis_of("2026-12-03T10:00:00Z"), Some(1_796_292_000_000));
        assert_eq!(millis_of("2024-02-29T23:59:59.123Z"), Some(1_709_251_199_000));
    }

    #[test]
    fn refuses_anything_else() {
        for odd in
            ["", "2026-12-03", "2026-12-03T10:00:00", "2026-13-03T10:00:00Z", "1969-12-31T23:59:59Z", "soon"]
        {
            assert_eq!(millis_of(odd), None, "{odd}");
        }
    }
}
