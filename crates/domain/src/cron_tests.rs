use proptest::prelude::*;

use super::*;

/// Milliseconds at a UTC date and time: days from 1970-01-01 counted the slow, obvious way.
fn utc(year: u32, month: u32, day: u32, hour: u32, minute: u32) -> Timestamp {
    let leap = |y: u32| (y.is_multiple_of(4) && !y.is_multiple_of(100)) || y.is_multiple_of(400);
    let month_days = |y: u32, m: u32| match m {
        2 if leap(y) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let mut days: u64 = 0;
    for y in 1970..year {
        days += if leap(y) { 366 } else { 365 };
    }
    for m in 1..month {
        days += month_days(year, m);
    }
    days += u64::from(day - 1);
    Timestamp::from_millis(((days * 24 + u64::from(hour)) * 60 + u64::from(minute)) * 60_000)
}

fn cron(expression: &str) -> CronSchedule {
    CronSchedule::parse(expression).unwrap()
}

#[test]
fn fires_daily_at_the_hour_vercel_examples_use() {
    let daily = cron("0 8 * * *");
    assert!(daily.matches(utc(2026, 12, 2, 8, 0)));
    assert!(!daily.matches(utc(2026, 12, 2, 8, 1)));
    assert!(!daily.matches(utc(2026, 12, 2, 9, 0)));
}

#[test]
fn reads_steps_ranges_and_lists() {
    let every_quarter = cron("*/15 * * * *");
    for minute in [0, 15, 30, 45] {
        assert!(every_quarter.matches(utc(2026, 1, 1, 3, minute)), "{minute}");
    }
    assert!(!every_quarter.matches(utc(2026, 1, 1, 3, 20)));
    let office = cron("0 9-17/4 * * 1-5");
    // 2026-12-02 is a Wednesday.
    assert!(office.matches(utc(2026, 12, 2, 13, 0)));
    assert!(!office.matches(utc(2026, 12, 2, 15, 0)));
    assert!(!office.matches(utc(2026, 12, 6, 13, 0)), "a Sunday");
    let twice = cron("30 6,18 1,15 * *");
    assert!(twice.matches(utc(2026, 3, 15, 18, 30)));
    assert!(!twice.matches(utc(2026, 3, 16, 18, 30)));
}

#[test]
fn counts_sunday_as_zero_or_seven() {
    // 2026-12-06 is a Sunday.
    assert!(cron("0 0 * * 0").matches(utc(2026, 12, 6, 0, 0)));
    assert!(cron("0 0 * * 7").matches(utc(2026, 12, 6, 0, 0)));
    assert!(!cron("0 0 * * 7").matches(utc(2026, 12, 7, 0, 0)));
}

#[test]
fn matches_either_day_when_both_are_restricted() {
    // The 13th, or any Friday: 2026-11-13 is a Friday, 2026-12-13 a Sunday, 2026-12-04 a Friday.
    let either = cron("0 0 13 * 5");
    assert!(either.matches(utc(2026, 12, 13, 0, 0)));
    assert!(either.matches(utc(2026, 12, 4, 0, 0)));
    assert!(!either.matches(utc(2026, 12, 5, 0, 0)));
}

#[test]
fn knows_leap_days_and_month_ends() {
    assert!(cron("0 12 29 2 *").matches(utc(2028, 2, 29, 12, 0)));
    assert!(cron("59 23 31 12 *").matches(utc(2026, 12, 31, 23, 59)));
    assert!(cron("0 0 1 1 *").matches(utc(2027, 1, 1, 0, 0)));
}

#[test]
fn refuses_what_vercel_refuses() {
    for bad in [
        "* * * *",
        "* * * * * *",
        "61 * * * *",
        "* 24 * * *",
        "0 0 0 * *",
        "0 0 * 13 *",
        "0 0 * * MON",
        "0 0 * JAN *",
        "0 0 L * *",
        "*/0 * * * *",
        "5-1 * * * *",
        "0 0 ? * *",
        "",
    ] {
        assert!(CronSchedule::parse(bad).is_err(), "{bad}");
    }
    let message = CronSchedule::parse("0 0 * * MON").unwrap_err().to_string();
    assert!(message.contains("day of week") && message.contains("MON"), "{message}");
}

proptest! {
    #[test]
    fn a_fixed_minute_and_hour_fire_once_a_day(minute in 0_u32..60, hour in 0_u32..24, day in 1_u32..29) {
        let schedule = CronSchedule::parse(&format!("{minute} {hour} * * *")).unwrap();
        let start = utc(2026, 2, day, 0, 0).as_millis();
        let fired = (0..1_440_u64).filter(|m| schedule.matches(Timestamp::from_millis(start + m * 60_000))).count();
        prop_assert_eq!(fired, 1);
    }

    #[test]
    fn a_step_of_any_size_fires_at_the_minutes_it_lands_on_and_no_others(
        from in 0_u32..60, length in 0_u32..60, step in prop_oneof![1_u32..70, 1_u32..=u32::MAX, u32::MAX - 60..=u32::MAX],
    ) {
        let to = (from + length).min(59);
        let schedule = CronSchedule::parse(&format!("{from}-{to}/{step} * * * *")).unwrap();
        for minute in 0..60 {
            let lands = (from..=to).contains(&minute) && (minute - from) % step == 0;
            prop_assert_eq!(schedule.matches(utc(2026, 2, 1, 5, minute)), lands, "minute {}", minute);
        }
    }

    #[test]
    fn every_minute_fires_every_minute(minutes in 0_u64..10_000_000) {
        prop_assert!(CronSchedule::parse("* * * * *").unwrap().matches(Timestamp::from_millis(minutes * 60_000)));
    }
}
