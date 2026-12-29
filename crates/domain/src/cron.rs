//! Cron schedules as Vercel reads them: five fields (minute, hour, day of month, month, day of week), in
//! UTC, with `*`, lists (`1,15`), ranges (`1-5`) and steps (`*/15`, `0-30/10`). Names (`MON`, `JAN`) and the
//! non-standard `L`, `W`, `#` and `?` are refused, as Vercel refuses them. When both day fields are
//! restricted, a day matching either one matches, as in standard cron.

use std::fmt;

use crate::time::Timestamp;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("`{expression}` is not a cron schedule: {problem}")]
pub struct CronError {
    expression: String,
    problem: String,
}

/// One field: which of its values match, as a bit set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Field {
    allowed: u64,
    /// `*`, or a step over the whole range: the field places no restriction.
    any: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CronSchedule {
    expression: String,
    minute: Field,
    hour: Field,
    day: Field,
    month: Field,
    weekday: Field,
}

/// Field names and their ranges, in order.
const FIELDS: [(&str, u32, u32); 5] =
    [("minute", 0, 59), ("hour", 0, 23), ("day of month", 1, 31), ("month", 1, 12), ("day of week", 0, 7)];

impl CronSchedule {
    pub fn parse(expression: &str) -> Result<Self, CronError> {
        let error = |problem: String| CronError { expression: expression.trim().to_owned(), problem };
        let parts: Vec<&str> = expression.split_whitespace().collect();
        let [minute, hour, day, month, weekday] = parts.as_slice() else {
            let fields = if parts.len() == 1 { "field" } else { "fields" };
            return Err(error(format!("it has {} {fields}, and a schedule has five", parts.len())));
        };
        let parsed: Vec<Field> = [*minute, *hour, *day, *month, *weekday]
            .into_iter()
            .zip(FIELDS)
            .map(|(text, (name, low, high))| {
                field(text, low, high).map_err(|problem| error(format!("{name}: {problem}")))
            })
            .collect::<Result<_, _>>()?;
        let [minute, hour, day, month, mut weekday]: [Field; 5] =
            parsed.try_into().map_err(|_| error("a schedule has five fields".to_owned()))?;
        // Sunday is 0, and 7 too.
        if weekday.allowed & (1 << 7) != 0 {
            weekday.allowed = (weekday.allowed & !(1 << 7)) | 1;
        }
        Ok(Self {
            expression: expression.split_whitespace().collect::<Vec<_>>().join(" "),
            minute,
            hour,
            day,
            month,
            weekday,
        })
    }

    /// Whether the schedule fires in the minute that `at` falls in (UTC).
    pub fn matches(&self, at: Timestamp) -> bool {
        let t = Civil::of(at);
        let has = |field: Field, value: u32| field.allowed & (1 << value) != 0;
        let day_matches = match (self.day.any, self.weekday.any) {
            (true, true) => true,
            (false, true) => has(self.day, t.day),
            (true, false) => has(self.weekday, t.weekday),
            (false, false) => has(self.day, t.day) || has(self.weekday, t.weekday),
        };
        has(self.minute, t.minute) && has(self.hour, t.hour) && has(self.month, t.month) && day_matches
    }

    /// The first minute it fires in past the one `at` falls in; `None` when no day of the next nine years is one it names,
    /// such as 31 February. A day is looked through minute by minute only where the first minute the schedule names is one:
    /// `matches` asks the day the same thing at every minute.
    pub fn next_after(&self, at: Timestamp) -> Option<Timestamp> {
        const DAY: u64 = 1_440;
        let minute = |minute: u64| Timestamp::from_millis(minute.saturating_mul(60_000));
        let first = u64::from(self.hour.allowed.trailing_zeros() * 60 + self.minute.allowed.trailing_zeros());
        let (now, today) = (at.as_millis() / 60_000, at.as_millis() / 60_000 / DAY * DAY);
        (0..366 * 9)
            .map(|ahead| today + ahead * DAY)
            .filter(|day| self.matches(minute(day + first)))
            .flat_map(|day| day..day + DAY)
            .find(|at| *at > now && self.matches(minute(*at)))
            .map(minute)
    }
}

impl fmt::Display for CronSchedule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.expression)
    }
}

/// The values one field names. Its numbers are whatever a deploy file says, so none is added to: a step near the largest a
/// number can be wrapped round, and the cron fired at minutes it does not name.
#[deny(clippy::arithmetic_side_effects)]
fn field(text: &str, low: u32, high: u32) -> Result<Field, String> {
    let mut allowed = 0_u64;
    let mut any = false;
    for part in text.split(',') {
        let (range, step) = match part.split_once('/') {
            Some((range, step)) => (range, Some(number(step)?)),
            None => (part, None),
        };
        if step == Some(0) {
            return Err("a step of 0 never moves".to_owned());
        }
        let (from, to) = if range == "*" {
            any |= step.is_none_or(|s| s == 1);
            (low, high)
        } else if let Some((a, b)) = range.split_once('-') {
            (number(a)?, number(b)?)
        } else {
            let start = number(range)?;
            // `5/15` means from 5 to the end, every 15.
            (start, if step.is_some() { high } else { start })
        };
        if from < low || to > high || from > to {
            return Err(format!("`{part}` is outside {low}-{high}"));
        }
        let step = usize::try_from(step.unwrap_or(1)).unwrap_or(usize::MAX);
        for value in (from..=to).step_by(step) {
            allowed |= 1_u64.checked_shl(value).unwrap_or(0);
        }
    }
    Ok(Field { allowed, any })
}

fn number(text: &str) -> Result<u32, String> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return Err(format!("`{text}` is not a number (names such as MON or JAN are not supported)"));
    }
    text.parse().map_err(|_| format!("`{text}` is too large"))
}

/// A moment's calendar fields in UTC.
struct Civil {
    minute: u32,
    hour: u32,
    day: u32,
    month: u32,
    /// 0 is Sunday.
    weekday: u32,
}

impl Civil {
    /// Howard Hinnant's `civil_from_days`, for days since 1970-01-01 (the year is not needed).
    fn of(at: Timestamp) -> Self {
        let minutes = at.as_millis() / 60_000;
        let days = minutes / 1_440;
        let in_day = minutes % 1_440;
        let z = i64::try_from(days).unwrap_or(i64::MAX / 2) + 719_468;
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let small = |n: i64| u32::try_from(n).unwrap_or(0);
        Self {
            minute: small(i64::try_from(in_day % 60).unwrap_or(0)),
            hour: small(i64::try_from(in_day / 60).unwrap_or(0)),
            day: small(day),
            month: small(month),
            // 1970-01-01 was a Thursday.
            weekday: small(i64::try_from((days + 4) % 7).unwrap_or(0)),
        }
    }
}

#[cfg(test)]
#[path = "cron_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "cron_answers_tests.rs"]
mod answers_tests;
