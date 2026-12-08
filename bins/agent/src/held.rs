//! The agent as it runs on a server (decision 0043): claims held by the control plane until there is work or the
//! routing table moves, crons checked every second, the apps reconciled and their log lines sent every second,
//! background jobs claimed and delivered as they come due, and new previews smoke-tested once routed here, each on
//! a thread of its own, so a held claim delays none of them.

use std::sync::TryLockError;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use weft_contracts::MAX_HOLD_SECONDS;

use crate::{Agent, Done, Turn};

/// How often crons are checked, the apps reconciled and log lines sent.
const EVERY: Duration = Duration::from_secs(1);

/// Claims go at once in bursts of up to four, then one every quarter second, so a control plane that keeps
/// answering at once is not asked in a loop, and a few changes in a row each reach the router at once.
const LEAST_BETWEEN_CLAIMS: Duration = Duration::from_millis(250);
const BURST: u32 = 4;

/// When the next claim may go (a generic cell rate algorithm): `due` runs ahead of the clock by a quarter
/// second for each claim, falls back to it while none are made, and a claim waits while it is more than a
/// burst ahead.
#[derive(Debug, Default)]
struct Pace {
    due: Option<Instant>,
}

impl Pace {
    /// How long a claim about to be made at `now` waits first.
    fn wait(&mut self, now: Instant) -> Duration {
        let due = self.due.map_or(now, |due| due.max(now));
        let rest = due.saturating_duration_since(now).saturating_sub(LEAST_BETWEEN_CLAIMS * (BURST - 1));
        self.due = Some(due + LEAST_BETWEEN_CLAIMS);
        rest
    }
}

impl Agent {
    /// Runs until `stop` is set. A job under way is finished first.
    pub fn run_until(&self, stop: &AtomicBool) {
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    drop(self.run_crons());
                    pause(EVERY, stop);
                }
            });
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    self.keep_house();
                    pause(EVERY, stop);
                }
            });
            scope.spawn(|| {
                while !stop.load(Ordering::SeqCst) {
                    self.smoke_test_previews();
                    pause(EVERY, stop);
                }
            });
            scope.spawn(|| self.deliver_jobs_until(stop));
            self.run_jobs_until(stop);
        });
    }

    fn run_jobs_until(&self, stop: &AtomicBool) {
        let (mut pace, mut claimed) = (Pace::default(), None::<Instant>);
        let started = Instant::now();
        while !stop.load(Ordering::SeqCst) {
            // The table is read at once, whatever woke the agent; only the claim after it is spaced out, and
            // the table's ETag goes with it, so a change in between is still answered at once.
            let mut space_out = || {
                pause(pace.wait(Instant::now()), stop);
                claimed = Some(Instant::now());
            };
            let turn = self.turn(Some(MAX_HOLD_SECONDS), &mut space_out);
            let at_once = claimed.is_some_and(|at| at.elapsed() < EVERY);
            match turn {
                Ok(Turn::Worked(done)) => eprintln!("job {}: {}", done.job, describe(&done)),
                // Answered at once with nothing changed: a control plane that holds no claims (decision 0003).
                Ok(Turn::Nothing) if at_once => pause(self.config.poll, stop),
                // The routing table moved after it was read, or the hold ran out: the next turn reads the table
                // again and claims again.
                Ok(Turn::Changed | Turn::Nothing) => {}
                // A release to take or go back to (decision 0069): once it has moved, the agent stops, every loop
                // here with it, and systemd starts the release `current` names.
                Ok(Turn::Update(update)) => {
                    if self.move_agent(&update) {
                        stop.store(true, Ordering::SeqCst);
                    }
                }
                Err(error) => {
                    eprintln!("{}", error.message);
                    if self.give_up_on_trial(started) {
                        stop.store(true, Ordering::SeqCst);
                    }
                    pause(self.config.poll, stop);
                }
            }
        }
    }

    /// Background jobs (decision 0057): claims held while none is due, each delivery on a thread of its own. A
    /// claim answered at once with nothing (no room, or a control plane that holds no claims) waits a second
    /// before the next. Deliveries under way when the agent stops are cut off; their leases run out and they are
    /// delivered again.
    fn deliver_jobs_until(&self, stop: &AtomicBool) {
        while !stop.load(Ordering::SeqCst) {
            let asked = Instant::now();
            match self.deliver_jobs(Some(MAX_HOLD_SECONDS)) {
                Ok(started) if started.is_empty() && asked.elapsed() < EVERY => pause(EVERY, stop),
                Ok(_) => {}
                Err(error) => {
                    eprintln!("background jobs: {}", error.message);
                    pause(self.config.poll, stop);
                }
            }
        }
    }

    /// Restarts what crashed and scales replicas to the router's load, by the last routing table, unless a job
    /// is being worked on (its new processes are not in any table yet); and sends the apps' new log lines.
    fn keep_house(&self) {
        let free = match self.working.try_lock() {
            Ok(guard) => Some(guard),
            Err(TryLockError::Poisoned(poisoned)) => Some(poisoned.into_inner()),
            Err(TryLockError::WouldBlock) => None,
        };
        if let Some(_free) = free
            && let Some(table) = self.last_routes()
        {
            for problem in self.apps.reconcile(&table) {
                eprintln!("{problem}");
            }
        }
        self.ship_logs();
    }
}

/// Waits `length`, or less if `stop` is set meanwhile.
fn pause(length: Duration, stop: &AtomicBool) {
    let started = std::time::Instant::now();
    while started.elapsed() < length && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50).min(length));
    }
}

fn describe(done: &Done) -> String {
    let what = match &done.outcome {
        Ok(()) => "succeeded".to_owned(),
        Err(reason) => format!("failed: {reason}"),
    };
    if done.reported { what } else { format!("{what} (not reported: the lease was lost)") }
}

#[cfg(test)]
mod tests {
    use std::sync::PoisonError;

    use super::*;

    #[test]
    fn four_claims_go_at_once_then_four_a_second() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let waits: Vec<Duration> = (0..6).map(|_| pace.wait(start)).collect();
        let quarter = LEAST_BETWEEN_CLAIMS;
        assert_eq!(
            waits,
            [Duration::ZERO, Duration::ZERO, Duration::ZERO, Duration::ZERO, quarter, quarter * 2]
        );
        // Made a quarter second apart from then on, each claim waits for nothing more.
        let at = |quarters: u32| start + quarter * quarters;
        assert_eq!((pace.wait(at(3)), pace.wait(at(4))), (Duration::ZERO, Duration::ZERO));
        // Two at once, they are spaced out again.
        assert_eq!((pace.wait(at(5)), pace.wait(at(5))), (Duration::ZERO, quarter));
    }

    #[test]
    fn a_quiet_second_allows_a_burst_again() {
        let (mut pace, start) = (Pace::default(), Instant::now());
        let waited: Duration = (0..8).map(|_| pace.wait(start)).sum();
        assert_eq!(waited, LEAST_BETWEEN_CLAIMS * (1 + 2 + 3 + 4));
        let later = start + Duration::from_secs(3);
        let waits: Vec<Duration> = (0..4).map(|_| pace.wait(later)).collect();
        assert!(waits.iter().all(Duration::is_zero), "{waits:?}");
    }

    #[test]
    fn a_poisoned_lock_still_lets_the_house_be_kept() {
        let lock = std::sync::Mutex::new(());
        drop(std::panic::catch_unwind(|| {
            let _held = lock.lock().unwrap_or_else(PoisonError::into_inner);
            std::panic::resume_unwind(Box::new("a job's thread panicked"));
        }));
        assert!(matches!(lock.try_lock(), Err(TryLockError::Poisoned(_))));
    }
}
