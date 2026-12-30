//! What a limit does when the machine under it stands still. Both clocks are the test's own, so none of these waits.

use std::cell::Cell;
use std::error::Error;
use std::sync::Arc;
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::{Duration, Instant as Real};

use super::{Asked, Limit, NOTED_EVERY, Notes, answered, is_real};
use crate::block_on;

const LIMIT: Duration = Duration::from_secs(10);
const MINUTE: Duration = Duration::from_secs(60);
const SECOND: Duration = Duration::from_secs(1);

thread_local! {
    /// The real clock of the machine in this test, which has a thread of its own.
    static REAL: Cell<Real> = Cell::new(Real::now());
}

/// The machine under a limit, and what its process notes.
struct Machine(Arc<Notes>);

impl Machine {
    fn new() -> Self {
        Self(Arc::new(Notes::by(|| REAL.get())))
    }

    fn limit(&self) -> Limit {
        Limit::by(Some(Arc::clone(&self.0)), LIMIT)
    }

    /// Both clocks go on, and nothing runs that could note it. A timer that is over by then is heard before anything
    /// else.
    async fn stands_still(&self, time: Duration) {
        REAL.set(REAL.get() + time);
        tokio::time::advance(time).await;
        tokio::task::yield_now().await;
    }

    /// Runs for `time`, noted all along.
    async fn runs(&self, time: Duration) {
        let until = REAL.get() + time;
        while REAL.get() < until {
            REAL.set(REAL.get() + NOTED_EVERY);
            self.0.note();
            tokio::time::advance(NOTED_EVERY).await;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_halt_between_two_looks_takes_a_second_of_the_limit() {
    let machine = Machine::new();
    let limit = machine.limit();
    machine.runs(3 * SECOND).await;
    machine.stands_still(MINUTE).await;
    // Right after it, before anything has noted it.
    assert_eq!((limit.ran(), limit.is_over()), (4 * SECOND, false));
    // The first note after it is of the halt.
    machine.runs(NOTED_EVERY).await;
    assert_eq!((limit.ran(), limit.is_over()), (4 * SECOND, false));
    machine.runs(5 * SECOND).await;
    assert_eq!((limit.ran(), limit.is_over()), (9 * SECOND, false));
}

#[tokio::test(start_paused = true)]
async fn what_comes_after_a_halt_is_waited_for() {
    let machine = Machine::new();
    let comes = async {
        machine.stands_still(MINUTE).await;
        machine.runs(5 * SECOND).await;
        "it came"
    };
    assert_eq!(machine.limit().wait_for(comes).await, Ok("it came"));
}

#[tokio::test(start_paused = true)]
async fn a_halt_before_a_limit_is_none_of_its_own() {
    let machine = Machine::new();
    machine.stands_still(MINUTE).await;
    let limit = machine.limit();
    // The first note after it is of the halt.
    machine.runs(NOTED_EVERY + 5 * SECOND).await;
    assert_eq!(limit.ran(), 5 * SECOND);
}

#[tokio::test(start_paused = true)]
async fn a_look_of_five_seconds_takes_five_seconds() {
    let machine = Machine::new();
    let limit = machine.limit();
    machine.runs(5 * SECOND).await;
    assert_eq!((limit.ran(), limit.is_over()), (5 * SECOND, false));
    machine.runs(5 * SECOND).await;
    assert_eq!((limit.ran(), limit.is_over()), (LIMIT, true));
}

#[tokio::test(start_paused = true)]
async fn what_never_comes_ends_the_wait_after_its_limit() {
    let machine = Machine::new();
    let (limit, began) = (machine.limit(), tokio::time::Instant::now());
    limit.wait_for(std::future::pending::<()>()).await.unwrap_err();
    assert_eq!((limit.ran(), began.elapsed()), (LIMIT, LIMIT));
    assert_eq!(limit.wait_for(async { "looked at once more" }).await, Ok("looked at once more"));
}

/// Each round takes a second of the limit for the halt, and for what ran a second less the first note.
#[tokio::test(start_paused = true)]
async fn what_never_comes_ends_the_wait_on_a_machine_that_stands_still_again_and_again() {
    let (machine, rounds) = (Machine::new(), Cell::new(0));
    let round = async || {
        rounds.set(rounds.get() + 1);
        machine.stands_still(MINUTE).await;
        machine.runs(SECOND).await;
    };
    let limit = machine.limit();
    while !limit.is_over() {
        round().await;
    }
    assert_eq!(rounds.take(), 6);
    let never = async {
        loop {
            round().await;
        }
    };
    machine.limit().wait_for::<()>(never).await.unwrap_err();
    assert_eq!(rounds.get(), 6);
}

/// What waits on a channel holds its thread, so its first wait is over by a halt, and the next by what ran.
#[tokio::test(start_paused = true)]
async fn what_comes_over_a_channel_after_a_halt_is_waited_for() {
    let (machine, (sender, from)) = (Machine::new(), channel());
    let (limit, mut waits) = (machine.limit(), Vec::new());
    let came = limit.look_within(|left| {
        waits.push(left);
        if waits.len() == 1 {
            block_on(machine.stands_still(MINUTE));
        } else {
            block_on(machine.runs(5 * SECOND));
            sender.send("it came").unwrap();
        }
        from.recv_timeout(Duration::ZERO)
    });
    assert_eq!((came, waits), (Ok("it came"), vec![LIMIT, LIMIT - SECOND]));
}

#[tokio::test(start_paused = true)]
async fn what_never_comes_over_a_channel_ends_the_wait_after_its_limit() {
    let (machine, (_sender, from)) = (Machine::new(), channel::<()>());
    let limit = machine.limit();
    let ended = limit.look_within(|left| {
        block_on(machine.runs(left));
        from.recv_timeout(Duration::ZERO)
    });
    assert_eq!((ended, limit.ran()), (Err(RecvTimeoutError::Timeout), LIMIT));
}

#[tokio::test(start_paused = true)]
async fn a_sender_that_is_gone_ends_the_wait_at_once() {
    let limit = Machine::new().limit();
    let (sender, from) = channel::<()>();
    drop(sender);
    assert_eq!((limit.recv(&from), limit.ran()), (Err(RecvTimeoutError::Disconnected), Duration::ZERO));
}

/// The wait goes by the real clock, and this one stands still meanwhile: asked again and again, it would never end.
#[tokio::test(start_paused = true)]
async fn a_channel_is_waited_for_once_on_a_clock_of_the_tests_own() {
    let looks = Cell::new(0);
    let ended = Limit::of(LIMIT).look_within::<()>(|_| {
        looks.set(looks.get() + 1);
        assert!(looks.get() < 3, "it goes on for ever");
        Err(RecvTimeoutError::Timeout)
    });
    assert_eq!((ended, looks.get()), (Err(RecvTimeoutError::Timeout), 1));
}

#[test]
fn a_loop_and_a_channel_have_a_limit_with_no_runtime() {
    let (limit, over) = (Limit::of(MINUTE), Limit::of(Duration::ZERO));
    assert!(limit.notes.is_some() && !limit.is_over() && over.is_over());
    let (sender, from) = channel();
    assert_eq!(over.recv(&from), Err(RecvTimeoutError::Timeout));
    sender.send("it came").unwrap();
    assert_eq!(limit.recv(&from), Ok("it came"));
    sender.send("looked at once more").unwrap();
    assert_eq!(over.recv(&from), Ok("looked at once more"));
}

/// A call that never returns, as one to a server that takes the connection and says nothing.
fn never() -> Result<(), Box<dyn Error + Send + Sync>> {
    loop {
        std::thread::park();
    }
}

#[tokio::test(start_paused = true)]
async fn a_call_that_never_returns_ends_at_its_limit_and_not_by_a_halt() {
    let machine = Machine::new();
    let asked = Asked::under(machine.limit(), never);
    machine.runs(3 * SECOND).await;
    machine.stands_still(MINUTE).await;
    assert!(asked.look().is_none(), "the halt ended it");
    // The first note after it is of the halt.
    machine.runs(NOTED_EVERY + 5 * SECOND).await;
    assert!(asked.look().is_none(), "it ended before its limit");
    machine.runs(SECOND).await;
    assert_eq!(asked.look().unwrap().unwrap_err(), "no answer in 10s");
}

#[test]
fn a_call_is_waited_for_with_no_runtime() {
    assert_eq!(answered(MINUTE, || Ok("it came")), Ok("it came"));
    assert_eq!(answered(NOTED_EVERY, never), Err("no answer in 100ms".to_owned()));
    assert_eq!(answered::<()>(MINUTE, || Err("refused".into())), Err("refused".to_owned()));
}

/// It holds its thread, so a clock of the test's own stands still for as long as it waits.
#[tokio::test(start_paused = true)]
async fn a_call_that_never_returns_ends_on_a_clock_of_the_tests_own() {
    assert_eq!(answered(NOTED_EVERY, never), Err("no answer in 100ms".to_owned()));
}

#[test]
fn a_call_that_panics_is_not_waited_for() {
    assert_eq!(answered::<()>(MINUTE, || panic!("made up")), Err("the call panicked".to_owned()));
}

#[tokio::test]
async fn halts_are_left_out_on_the_real_clock() {
    assert!(is_real() && Limit::of(LIMIT).notes.is_some());
}

/// Or a test that holds exact seconds would fail when the machine it runs on stands still.
#[tokio::test(start_paused = true)]
async fn halts_are_not_left_out_of_a_clock_that_has_none() {
    assert!(Limit::of(LIMIT).notes.is_none());
    tokio::time::advance(MINUTE).await;
    assert!(Limit::of(LIMIT).notes.is_none());
}
