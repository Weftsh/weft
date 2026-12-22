//! Which crons are due on a server (`specs/tla/CronFiring.tla`).
//!
//! An agent checks once a minute. A check covers the minutes after its watermark (the last minute it
//! covered) up to now, and only the production builds its own server runs. A cron whose schedule matches
//! any of those minutes is called once, so a server that was down at its time calls it when it is back,
//! once, however many of its times were missed. The agent writes the new watermark before it calls
//! anything: a restart never calls a minute twice.
//!
//! The clock is the server's own, and may have been wrong. A watermark a little past now means those minutes are
//! covered, so a small step back calls nothing twice; one further past it was left by a clock that was ahead, and
//! would hold every cron back until the time passed it, so it counts as none ([`clock_was_ahead`]).

use weft_domain::{CronSchedule, CronTask, DeploySpec, Timestamp};

/// How far a check looks back, in minutes: a week. A server down for longer calls each cron once all the
/// same, if the cron's time came round in the last week.
pub const LONGEST_LOOK_BACK: u64 = 7 * 24 * 60;

/// How far past now a watermark still means its minutes are covered, in minutes: more than a clock kept by NTP is ever
/// put back, and so the longest a cron waits for a clock that was wrong.
pub const CLOCK_SLIP: u64 = 5;

/// One cron to run, for a production revision this server runs: a GET of its path from `host`, or its command in a
/// copy of the build (decision 0095).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DueCron {
    pub project: String,
    pub revision: String,
    pub host: String,
    pub task: CronTask,
}

/// A production build this server runs, and the host its production answers on.
#[derive(Debug, Clone, Copy)]
pub struct Production<'a> {
    pub project: &'a str,
    pub revision: &'a str,
    pub host: &'a str,
    pub spec: &'a DeploySpec,
}

/// The minute a moment falls in, counted from the Unix epoch.
pub const fn minute_of(at: Timestamp) -> u64 {
    at.as_millis() / 60_000
}

/// The minutes a check at `now` covers, after the watermark `mark` (the last minute covered; `None` on a
/// server's very first check, which covers the current minute alone). `None` when this minute is covered.
pub fn window(mark: Option<u64>, now: u64) -> Option<(u64, u64)> {
    let mark = mark.filter(|&mark| clock_was_ahead(mark, now).is_none());
    let after = mark.unwrap_or_else(|| now.saturating_sub(1));
    (after < now).then_some((after.max(now.saturating_sub(LONGEST_LOOK_BACK)), now))
}

/// How many minutes ahead this server's clock was when it left the watermark `mark`, when that is too far past `now` for
/// a clock put back a little: such a watermark covers nothing.
pub fn clock_was_ahead(mark: u64, now: u64) -> Option<u64> {
    mark.checked_sub(now).filter(|&minutes| minutes > CLOCK_SLIP)
}

/// Every cron of `production` whose schedule matches a minute in `(after, through]`, once each.
pub fn due_crons<'a>(
    production: impl IntoIterator<Item = Production<'a>>,
    after: u64,
    through: u64,
) -> Vec<DueCron> {
    let mut due = Vec::new();
    for build in production {
        for cron in &build.spec.crons {
            // A schedule was checked when its config was read; one that fails now is left alone.
            let Ok(schedule) = CronSchedule::parse(&cron.schedule) else { continue };
            let came_round = (after.saturating_add(1)..=through)
                .any(|minute| schedule.matches(Timestamp::from_millis(minute.saturating_mul(60_000))));
            if came_round {
                due.push(DueCron {
                    project: build.project.to_owned(),
                    revision: build.revision.to_owned(),
                    host: build.host.to_owned(),
                    task: cron.task.clone(),
                });
            }
        }
    }
    due
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;
    use weft_domain::{ConfigKind, Cron};

    use super::*;

    /// 2026-12-02 08:00 UTC, in minutes.
    const EIGHT: u64 = 29_410_560 + 8 * 60;

    fn spec(crons: &[(&str, &str)]) -> DeploySpec {
        let mut spec = DeploySpec::empty(ConfigKind::Vercel);
        spec.crons = crons.iter().map(|(p, s)| Cron::path(*p, *s)).collect();
        spec
    }

    fn production(spec: &DeploySpec) -> Production<'_> {
        Production { project: "prj_1", revision: "rev_1", host: "shop.weft.test", spec }
    }

    #[test]
    fn eight_is_eight_oclock_on_the_second_of_december() {
        assert!(CronSchedule::parse("0 8 2 12 *").unwrap().matches(Timestamp::from_millis(EIGHT * 60_000)));
    }

    #[test]
    fn calls_a_cron_whose_time_is_in_the_window() {
        let spec =
            spec(&[("/api/digest", "0 8 * * *"), ("/api/hourly", "0 * * * *"), ("/api/never", "0 3 * * *")]);
        let due = due_crons([production(&spec)], EIGHT - 1, EIGHT);
        let tasks: Vec<&CronTask> = due.iter().map(|d| &d.task).collect();
        assert_eq!(
            tasks,
            [&CronTask::Path("/api/digest".to_owned()), &CronTask::Path("/api/hourly".to_owned())]
        );
        assert_eq!(due[0].host, "shop.weft.test");
        let digest = CronTask::Path("/api/digest".to_owned());
        assert!(due_crons([production(&spec)], EIGHT, EIGHT + 1).iter().all(|d| d.task != digest));
    }

    #[test]
    fn a_command_cron_is_due_as_a_path_cron_is() {
        let mut spec = spec(&[]);
        spec.crons = vec![Cron::command("node digest.js", "0 8 * * *")];
        let due = due_crons([production(&spec)], EIGHT - 1, EIGHT);
        assert_eq!(
            due.iter().map(|d| &d.task).collect::<Vec<_>>(),
            [&CronTask::Command("node digest.js".to_owned())]
        );
        assert!(due_crons([production(&spec)], EIGHT, EIGHT + 1).is_empty());
    }

    #[test]
    fn calls_a_cron_once_however_many_of_its_times_were_missed() {
        let spec = spec(&[("/api/tick", "* * * * *")]);
        assert_eq!(due_crons([production(&spec)], EIGHT - 90, EIGHT).len(), 1);
    }

    #[test]
    fn covers_the_minutes_after_the_watermark_up_to_now() {
        assert_eq!(window(Some(EIGHT - 3), EIGHT), Some((EIGHT - 3, EIGHT)));
        assert_eq!(window(Some(EIGHT), EIGHT), None, "this minute is covered");
        assert_eq!(window(None, EIGHT), Some((EIGHT - 1, EIGHT)), "a first check covers the current minute");
        assert_eq!(window(Some(0), EIGHT), Some((EIGHT - LONGEST_LOOK_BACK, EIGHT)));
    }

    #[test]
    fn a_watermark_left_by_a_clock_that_was_ahead_holds_no_cron_back() {
        assert_eq!(
            window(Some(EIGHT + 24 * 60), EIGHT),
            Some((EIGHT - 1, EIGHT)),
            "a day ahead, set right since"
        );
        assert_eq!(window(Some(EIGHT + 1), EIGHT), None, "a small step back runs no minute twice");
        assert_eq!(clock_was_ahead(EIGHT + 24 * 60, EIGHT), Some(24 * 60));
    }

    proptest! {
        #[test]
        fn no_watermark_holds_crons_back_longer_than_a_clocks_small_step(
            mark in prop_oneof![EIGHT - 20..EIGHT + 20, any::<u64>()], back in 0..=CLOCK_SLIP,
        ) {
            match window(Some(mark), EIGHT) {
                Some((after, through)) => prop_assert!(
                    through == EIGHT && after < through && through - after <= LONGEST_LOOK_BACK
                        && (after >= mark || mark > EIGHT + CLOCK_SLIP)
                ),
                None => prop_assert!((EIGHT..=EIGHT + CLOCK_SLIP).contains(&mark), "{mark}"),
            }
            let next = window(Some(mark), EIGHT).or(window(Some(mark), EIGHT + CLOCK_SLIP + 1));
            prop_assert!(next.is_some(), "{mark} holds them back longer");
            prop_assert_eq!(window(Some(EIGHT), EIGHT - back), None, "put back a little, a minute stays covered");
        }
    }
}
