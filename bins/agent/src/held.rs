//! The agent as it runs on a server (decision 0043): claims held by the control plane until there is work or the
//! routing table moves, that table read every two seconds while none is held (`table`), crons checked every second, the apps reconciled and their log lines sent every second,
//! background jobs claimed and delivered as they come due, new previews smoke-tested once routed here, their pictures
//! taken after, the apps that answered before a release looked at for an hour after it (decision 0069), the disk looked at every second against its floor (decision 0185), and the builds of removed previews
//! deleted (decision 1000), stopped projects watched until nothing of them is left (`stopped`), what services to run asked and how they stand said (`services`), each of those run (`services::running`), what the apps did and are doing sent as it is asked for (`sending`), each on a thread of its own, so neither a held claim nor a Chrome that never draws delays the
//! rest. A loop that panics stops the others, so the
//! agent leaves and systemd starts it again, rather than running on with no loop left to call the control plane.

use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, TryLockError};
use std::time::{Duration, Instant};

use weft_contracts::MAX_HOLD_SECONDS;

use crate::sending::Report;
use crate::table::LOOKED_AT_EVERY;
use crate::{Agent, Turn};

/// How often crons are checked, the apps reconciled and log lines sent.
pub(crate) const EVERY: Duration = Duration::from_secs(1);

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

/// One of the agent's loops ended, by a panic, and the others were stopped with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoopDied;

impl Agent {
    /// Runs until `stop` is set, or until one of its loops panics, which stops the others and says so. A job under
    /// way is finished first.
    pub fn run_until(&self, stop: &AtomicBool) -> Result<(), LoopDied> {
        // Until the job under way is done and reported, however long after `stop`, the senders are there for it.
        let asker = Mutex::new(Some(self.sending.asker()));
        let jobs = || {
            let _asks = asker.lock().unwrap_or_else(PoisonError::into_inner).take();
            self.run_jobs_until(stop);
        };
        let [minutes, disk, states] = Report::ALL.map(|report| move || self.send_as_asked(report));
        let crons = || every_second(stop, || self.beside.hold(self.run_crons()));
        let house = || every_second(stop, || self.keep_house());
        let previews = || {
            every_second(stop, || {
                self.smoke_test_previews();
            });
        };
        let pictures = || {
            every_second(stop, || {
                self.photograph_previews();
            });
        };
        let answers = || every_second(stop, || self.look_at_answers(stop));
        let deliveries = || self.deliver_jobs_until(stop);
        let floor = || every_second(stop, || self.look_at_disk());
        let stops = || every_second(stop, || self.say_what_ended());
        let gone = || every_second(stop, || self.delete_gone_builds());
        let services = || every_second(stop, || self.tend_services(Instant::now));
        let runs = || {
            let on = Arc::new(());
            every_second(stop, || self.run_services(&on));
        };
        let listener = || every_second(stop, || self.leave_if_deaf(stop));
        let table = || every(LOOKED_AT_EVERY, stop, || self.read_if_due());
        together(
            stop,
            &[
                &jobs,
                &crons,
                &house,
                &previews,
                &pictures,
                &answers,
                &deliveries,
                &floor,
                &gone,
                &stops,
                &services,
                &runs,
                &listener,
                &table,
                &minutes,
                &disk,
                &states,
            ],
        )?;
        if self.deaf.load(Ordering::SeqCst) { Err(LoopDied) } else { Ok(()) }
    }

    /// Stops the agent once the listener the router asks for freezes and wakes has ended: running on, it would leave
    /// every frozen app asleep to its visitors.
    fn leave_if_deaf(&self, stop: &AtomicBool) {
        if self.deaf.load(Ordering::SeqCst) {
            stop.store(true, Ordering::SeqCst);
        }
    }

    pub(crate) fn run_jobs_until(&self, stop: &AtomicBool) {
        let (mut pace, mut claimed) = (Pace::default(), None::<Instant>);
        let started = Instant::now();
        // Whether the last claim says that the table is still the one this server has.
        let mut current = false;
        while !stop.load(Ordering::SeqCst) {
            // The table is read at once, whatever woke the agent; only the claim after it is spaced out, and
            // the table's ETag goes with it, so a change in between is still answered at once. After a hold that ran
            // out nothing is read: that claim's ETag goes with the next one (`HeldClaim.tla`, `ClaimAgain`).
            let mut space_out = || {
                pause(pace.wait(Instant::now()), stop);
                claimed = Some(Instant::now());
            };
            let synced = if current { self.sync_as_it_stands() } else { self.sync() };
            let turn = self.turn_after(synced, Some(MAX_HOLD_SECONDS), &mut space_out);
            current = matches!(turn, Ok(Turn::RanOut));
            let at_once = claimed.is_some_and(|at| at.elapsed() < EVERY);
            match turn {
                // Answered at once with nothing changed: a control plane that holds no claims (decision 0003).
                Ok(Turn::Nothing) if at_once => pause(self.config.poll, stop),
                // A job, whose end was said in its span (decision 0172), or the routing table moved after it was read:
                // the next turn reads the table again and claims again. Or the hold ran out: it claims again.
                Ok(Turn::Worked(_) | Turn::Changed | Turn::Nothing | Turn::RanOut) => {}
                // A release to take or go back to (decision 0069): once it has moved, the agent stops, every loop
                // here with it, and systemd starts the release `current` names.
                Ok(Turn::Update(update)) => {
                    if self.move_agent(&update) {
                        stop.store(true, Ordering::SeqCst);
                    } else {
                        // It is told again at once with every claim, for as long as it cannot do it.
                        pause(self.config.poll, stop);
                    }
                }
                Err(error) => {
                    // Of a report too, which holds what the build said.
                    tracing::warn!(reason = %error.message, "a turn ended early");
                    if self.give_up_on_trial(started) {
                        stop.store(true, Ordering::SeqCst);
                    }
                    pause(self.config.poll, stop);
                }
            }
        }
        self.leave_owed();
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
                Ok(started) => self.beside.hold(started),
                Err(error) => {
                    // Of an answer that holds what the app queued.
                    tracing::warn!(reason = %error.message, "background jobs were not claimed, trying again");
                    pause(self.config.poll, stop);
                }
            }
        }
    }

    /// Sends the apps' new log lines; restarts what crashed and scales replicas to the router's load, by the last
    /// routing table; and sends the server's hygiene when no job was in the way. A job under way leaves only the
    /// revision it builds alone (`building`). The lines go first, and nothing after them waits for a deploy's launch, so
    /// how it goes and what every other app prints is seen meanwhile; a crashed app's last lines go before it starts
    /// again, which begins its output afresh.
    pub(crate) fn keep_house(&self) {
        self.ship_logs();
        self.table_for_the_house();
        for problem in self.apps.not_said_lately(self.apps.keep_routed_unless_busy()) {
            tracing::error!(reason = %problem, "an app here is not run as its route says");
        }
        // Server Hygiene & Patch Status goes off the path of a deploy going live, never from sync (decision 0212); and
        // with `working` let go: the control plane may be slow to answer, and a job claimed meanwhile waits for it.
        if self.tidy() {
            self.ship_hygiene();
        }
    }

    /// Prunes the images nothing uses, unless a job is being worked on, which may be using one: whether none was. Calls
    /// nobody, as a claim waits for it.
    fn tidy(&self) -> bool {
        let _free = match self.working.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(poisoned)) => poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => return false,
        };
        self.prune_images_if_due();
        true
    }
}

/// Runs `loops` side by side, the first on this thread and each other on one of its own, until `stop` is set or one
/// of them panics, which sets it. Before, a loop that panicked ended alone: once the disk filled, `eprintln!` panicked
/// in the loops that call in, the ones that never print stayed, and the agent ran on calling nobody, so its server
/// read offline and systemd, which starts it again only once it ends, never did.
fn together(stop: &AtomicBool, loops: &[&(dyn Fn() + Sync)]) -> Result<(), LoopDied> {
    let Some((first, rest)) = loops.split_first() else { return Ok(()) };
    let ran = std::panic::catch_unwind(AssertUnwindSafe(|| {
        std::thread::scope(|scope| {
            for each in rest {
                scope.spawn(move || {
                    let _stops = StopsOnPanic(stop);
                    each();
                });
            }
            let _stops = StopsOnPanic(stop);
            first();
        });
    }));
    ran.map_err(|_| LoopDied)
}

/// Sets `stop` when the thread holding it unwinds from a panic.
struct StopsOnPanic<'a>(&'a AtomicBool);

impl Drop for StopsOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.store(true, Ordering::SeqCst);
        }
    }
}

/// `work`, then a second's pause, until `stop` is set.
fn every_second(stop: &AtomicBool, work: impl Fn()) {
    every(EVERY, stop, work);
}

/// `work`, then a pause of `length`, until `stop` is set.
pub(crate) fn every(length: Duration, stop: &AtomicBool, work: impl Fn()) {
    while !stop.load(Ordering::SeqCst) {
        work();
        pause(length, stop);
    }
}

/// Waits `length`, or less if `stop` is set meanwhile.
fn pause(length: Duration, stop: &AtomicBool) {
    let started = std::time::Instant::now();
    while started.elapsed() < length && !stop.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(50).min(length));
    }
}

#[cfg(test)]
mod tests {
    use weft_testkit::time_that_ran::Limit;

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

    /// What `together` returned for `loops`, or the wait's error if it had not returned within ten seconds; `stop` is
    /// set after, so a test that fails still ends.
    fn ended(
        stop: &AtomicBool,
        loops: &[&(dyn Fn() + Sync)],
    ) -> Result<Result<(), LoopDied>, std::sync::mpsc::RecvTimeoutError> {
        let (tell, told) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                let _sent = tell.send(together(stop, loops));
            });
            let ended = Limit::of(Duration::from_secs(10)).recv(&told);
            stop.store(true, Ordering::SeqCst);
            ended
        })
    }

    #[test]
    fn a_loop_that_panics_stops_the_others_so_the_agent_leaves_for_systemd_to_start_again() {
        let stop = &AtomicBool::new(false);
        let waits = || {
            while !stop.load(Ordering::SeqCst) {
                pause(Duration::from_millis(5), stop);
            }
        };
        // What `eprintln!` does once the disk its output goes to is full.
        let dies = || panic!("failed printing to stderr: No space left on device (os error 28)");
        assert_eq!(ended(stop, &[&waits, &dies, &waits]), Ok(Err(LoopDied)));
        // The first loop is the one on the calling thread: it dying stops the others too.
        let stop = &AtomicBool::new(false);
        let waits = || {
            while !stop.load(Ordering::SeqCst) {
                pause(Duration::from_millis(5), stop);
            }
        };
        assert_eq!(ended(stop, &[&dies, &waits]), Ok(Err(LoopDied)));
    }

    #[test]
    fn an_agent_whose_router_nobody_listens_to_any_more_leaves_so_systemd_starts_it_again() {
        let data = weft_testkit::TempDir::new("agent-deaf");
        let agent =
            &crate::tests::stranded(&data, std::sync::Arc::new(weft_adapter_fakes::MemoryRuntime::default()));
        // As the listener's thread sets it when it ends (`listen`), however it ends.
        agent.deaf.store(true, Ordering::SeqCst);
        // Held, so the house-keeping does nothing it does only on a server with nothing to do.
        let _busy = agent.working.lock().unwrap();
        let (tell, told) = std::sync::mpsc::channel();
        let stop = &AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(move || tell.send(agent.run_until(stop)).unwrap());
            let ended = Limit::of(Duration::from_secs(10)).recv(&told);
            stop.store(true, Ordering::SeqCst);
            assert_eq!(ended, Ok(Err(LoopDied)));
        });
    }

    #[test]
    fn every_loop_ends_once_stop_is_set() {
        let stop = &AtomicBool::new(false);
        let waits = || {
            while !stop.load(Ordering::SeqCst) {
                pause(Duration::from_millis(5), stop);
            }
        };
        let stops = || stop.store(true, Ordering::SeqCst);
        assert_eq!(ended(stop, &[&waits, &stops, &waits]), Ok(Ok(())));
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
