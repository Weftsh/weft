use std::sync::Arc;

use weft_adapter_fakes::ManualClock;
use weft_domain::ProjectId;
use weft_testkit::TempDir;

use crate::meter::Asked;
use crate::state::RouterState;

const MINUTE_MS: u64 = 60_000;
/// 14:00 on some day, in milliseconds.
const TWO: u64 = 29_413_440 * MINUTE_MS;

fn router(dir: &TempDir, clock: &Arc<ManualClock>) -> RouterState {
    RouterState::new(dir.path()).with_clock(Arc::clone(clock))
}

fn answered(router: &RouterState, requests: u64, at: u64) {
    for _ in 0..requests {
        router.meter.answered("prj_shop/rev_1", &Asked::of("GET", "/"), at, 200, 900);
    }
}

/// The requests in `dir`'s kept minutes and the router's not yet kept, as `/.weft/metrics` reads them.
fn read(dir: &TempDir, router: &RouterState) -> u64 {
    let project = ProjectId::parse("prj_shop").unwrap();
    let files = crate::kept_metrics::read(dir.path(), &project, 0);
    let kept = crate::kept_metrics::together(files, router.meter.unkept("prj_shop"));
    kept.iter().map(|minute| minute.all.totals.requests).sum()
}

#[test]
fn leaves_every_minute_it_counted_for_the_router_after_it_when_stopped() {
    let dir = TempDir::new("router-stopped");
    let clock = Arc::new(ManualClock::at(TWO + 30_000));
    let first = router(&dir, &clock);
    answered(&first, 3, TWO + 10_000);
    first.stopped(TWO + 30_000).unwrap();
    assert_eq!(read(&dir, &first), 3, "the minute in progress is kept, and counted once");
    drop(first);
    let second = router(&dir, &clock);
    answered(&second, 2, TWO + 40_000);
    let [reported] = second.meter.report(TWO + 40_000).try_into().unwrap();
    assert_eq!(reported.totals.requests, 5, "the agent is told the minute's whole count");
    assert_eq!(read(&dir, &second), 5, "the first router's line and the second's count, each once");
    let ended = second.meter.ended(TWO + 2 * MINUTE_MS);
    crate::kept_metrics::keep(dir.path(), ended, TWO + 2 * MINUTE_MS).unwrap();
    assert_eq!(read(&dir, &second), 5, "and once both are kept");
}

#[test]
fn carries_on_from_the_router_it_took_over_from_once_that_one_is_done() {
    let dir = TempDir::new("router-carry-on");
    let clock = Arc::new(ManualClock::at(TWO + 30_000));
    let old = router(&dir, &clock);
    answered(&old, 1, TWO + 5_000);
    old.report_load(TWO + 6_000).unwrap();
    // The next release's router starts while the old one still serves, and both take visitors for a moment.
    let new = router(&dir, &clock);
    answered(&old, 2, TWO + 10_000);
    answered(&new, 2, TWO + 20_000);
    old.stopped(TWO + 30_000).unwrap();
    new.carry_on();
    let [reported] = new.meter.report(TWO + 40_000).try_into().unwrap();
    assert_eq!(reported.totals.requests, 5, "the old router's whole count and the new one's, each once");
    assert_eq!(read(&dir, &new), 5, "and the minutes kept on the server say the same");
}
