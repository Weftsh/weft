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
    let kept = router.meter.read_kept(dir.path(), &project, 0);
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
    second.meter.keep_ended(dir.path(), TWO + 2 * MINUTE_MS).unwrap();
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

/// The access lines kept on the server for the minute starting at `minute`, as the agent takes them.
fn access_lines(dir: &TempDir, minute: u64) -> Vec<String> {
    let path = dir.path().join(weft_contracts::ACCESS_LOG_DIR).join(format!("{minute}.json"));
    let lines: Vec<weft_contracts::AgentLogLine> =
        serde_json::from_slice(&std::fs::read(&path).unwrap_or_default()).unwrap_or_default();
    let mut texts: Vec<String> = lines.into_iter().map(|line| line.text).collect();
    texts.sort();
    texts
}

#[test]
fn leaves_who_it_let_in_and_refused_in_the_minute_in_progress_in_the_access_log_when_stopped() {
    use crate::access::{At, Seen};
    let dir = TempDir::new("router-stopped-access");
    let clock = Arc::new(ManualClock::at(TWO + 30_000));
    let at = At { project: "prj_shop", revision: "rev_1", host: "x--shop.preview.test" };
    let first = router(&dir, &clock);
    first.access.saw(TWO + 10_000, at, &Seen::ShareLink(Some("shl_a".to_owned())), None);
    first.access.saw(TWO + 20_000, at, &Seen::BadShareLink, None);
    first.stopped(TWO + 30_000).unwrap();
    drop(first);
    let second = router(&dir, &clock);
    second.access.saw(TWO + 40_000, at, &Seen::ShareLink(Some("shl_b".to_owned())), None);
    clock.advance(std::time::Duration::from_secs(60));
    second.report_load(TWO + 90_000).unwrap();
    assert_eq!(
        access_lines(&dir, TWO),
        [
            "allowed share link shl_a from an unknown address at x--shop.preview.test: 1 request",
            "allowed share link shl_b from an unknown address at x--shop.preview.test: 1 request",
            "refused a share link that does not work from an unknown address at x--shop.preview.test: 1 request",
        ],
        "the stopped router's part of the minute is kept beside the next router's"
    );
}

/// The agent scales each app by the report: one project's folder that took no file left it with none.
#[test]
fn tells_the_agent_how_busy_each_app_is_whatever_else_it_cannot_write() {
    let dir = TempDir::new("router-half-written");
    let clock = Arc::new(ManualClock::at(TWO + 2 * MINUTE_MS));
    let router = router(&dir, &clock);
    answered(&router, 3, TWO);
    for folder in ["metrics", weft_contracts::ACCESS_LOG_DIR] {
        std::fs::write(dir.path().join(folder), "in the way").unwrap();
    }
    let at = crate::access::At { project: "prj_shop", revision: "rev_1", host: "x--shop.preview.test" };
    router.access.saw(TWO, at, &crate::access::Seen::BypassToken, None);
    let why = router.report_load(TWO + 2 * MINUTE_MS).unwrap_err().to_string();
    assert!(why.contains("the minutes it counted: ") && why.contains("the access log: "), "{why}");
    assert_eq!(crate::load::last_minutes(dir.path()).len(), 1, "load.json says what it counted");

    // Stopping, it has no other turn: what can be written now is.
    std::fs::remove_file(dir.path().join(weft_contracts::ACCESS_LOG_DIR)).unwrap();
    router.stopped(TWO + 2 * MINUTE_MS).unwrap_err();
    assert_eq!(access_lines(&dir, TWO).len(), 1);
}
