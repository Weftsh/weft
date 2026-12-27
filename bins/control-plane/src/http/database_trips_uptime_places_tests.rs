//! How much of the database an uptime pass takes (decision 0055): of the ten connections the control plane has, so few
//! that whoever opens a page finds one, however many productions there are and however far away the database is.

use std::sync::atomic::{AtomicU16, Ordering};

use weft_ports::{ActivityStore as _, ProjectStore};

use super::super::sweep_places::stale_uploads;
use super::*;
use crate::upload_sweep::sweep;
use crate::uptime_places::TELLING;

/// A few milliseconds: enough for every check that may go on beside another to do so.
const AWAY: Duration = Duration::from_millis(5);

/// Every production answers with the same status, and how often any was asked is kept.
#[derive(Debug)]
struct AllSay {
    status: AtomicU16,
    asked: Mutex<Vec<String>>,
}

impl AllSay {
    fn status(status: u16) -> Arc<Self> {
        Arc::new(Self { status: AtomicU16::new(status), asked: Mutex::default() })
    }
}

impl UptimeProbe for AllSay {
    async fn check(&self, url: &str) -> Found {
        self.asked.lock().unwrap().push(url.to_owned());
        Found::Answered { status: self.status.load(Ordering::Relaxed), took_ms: 7 }
    }
}

/// A control plane that may open `connections` to the database at `url`, which is `away`.
async fn far(url: &str, connections: u32, away: Duration) -> (Relay, World) {
    let relay = Relay::slow(url, away).await;
    let world = World::sharing(&relay.url, Shares::of(connections).unwrap()).await;
    (relay, world)
}

/// The most connections a pass over `each` productions of each of `teams` had at once, on a control plane that may open
/// `connections`. All were up the minute before, so each check is kept in one statement, as nearly every one is.
async fn most_out((teams, each): (usize, usize), connections: u32, away: Duration) -> usize {
    let url = new_database(&format!("uptime_places_{each}_{connections}")).await;
    filled(&World::on(&url).await, teams, each).await;
    let up = "INSERT INTO uptime_standing (project, down, since, fails, last_minute, ever_healthy) \
              SELECT id, false, 0, 0, 0, true FROM projects";
    run(&url, up).await;
    let (relay, world) = far(&url, connections, away).await;
    assert_eq!(world.pass().await.len(), teams * each);
    relay.most_out()
}

/// Until 27 December 2026 thirty of them had all ten.
#[tokio::test]
async fn a_pass_holds_two_connections_at_most_however_many_productions_it_checks() {
    assert!(most_out((1, 1), 10, AWAY).await <= 2);
    assert_eq!(most_out((1, 30), 10, AWAY).await, 2);
}

#[tokio::test]
async fn a_pass_over_five_hundred_productions_holds_no_more() {
    assert_eq!(most_out((4, 125), 10, Duration::from_millis(1)).await, 2);
}

#[tokio::test]
async fn a_control_plane_with_fewer_than_ten_connections_gives_a_pass_one() {
    assert_eq!(most_out((1, 30), 9, AWAY).await, 1);
}

/// Each has two places of its own (decision 1288).
#[tokio::test]
async fn a_pass_and_the_uploads_sweep_at_once_hold_four_connections_at_most() {
    let url = new_database("uptime_and_sweep").await;
    let before = World::on(&url).await;
    filled(&before, 1, 30).await;
    let buckets = Arc::default();
    stale_uploads(&before.state, &buckets, 32).await;
    let (relay, mut world) = far(&url, 10, AWAY).await;
    world.state = world.state.with_buckets(buckets);
    let (checked, swept) = tokio::join!(world.pass(), sweep(&world.state));
    assert_eq!((checked.len(), swept), (30, 64));
    let most = relay.most_out();
    assert!((3..=4).contains(&most), "{most}: fewer than three, and the two were not at work at once");
}

/// `specs/tla/Uptime.tla` with two planes: a minute's check is made once, by whichever claimed it first
/// (`UptimeMC.must-fail-unclaimed.cfg`), and a change is told once, in the order of the minutes
/// (`UptimeMC.must-fail-split.cfg`, `UptimeMC.must-fail-unordered.cfg`), with each pass in places of its own.
#[tokio::test]
async fn two_control_planes_at_once_check_each_production_once_and_tell_each_change_once() {
    let url = new_database("uptime_two_planes").await;
    filled(&World::on(&url).await, 2, 15).await;
    let ((one_relay, one), (other_relay, other)) = (far(&url, 10, AWAY).await, far(&url, 10, AWAY).await);
    let probe = AllSay::status(200);
    let mut both_checked = false;
    for status in [200, 502, 502, 502, 200, 200] {
        probe.status.store(status, Ordering::Relaxed);
        let (mine, theirs) = tokio::join!(
            check_every_production(&one.state, &probe),
            check_every_production(&other.state, &probe)
        );
        let made = [&mine, &theirs].map(|pass| {
            assert!(pass.iter().all(|(_, checked)| checked.is_ok()), "{pass:?}");
            pass.iter().filter(|(_, checked)| matches!(checked, Ok(Some(_)))).count()
        });
        assert_eq!(made[0] + made[1], 30, "{made:?}");
        both_checked |= made.iter().all(|made| *made > 0);
        let mut asked = std::mem::take(&mut *probe.asked.lock().unwrap());
        asked.sort();
        asked.dedup();
        assert_eq!(asked.len(), 30, "each once");
        for world in [&one, &other] {
            world.clock.advance(Duration::from_secs(60));
        }
    }
    assert!(both_checked, "never both at work: this showed nothing");
    assert_eq!((one_relay.most_out(), other_relay.most_out()), (2, 2));
    for team in ["t0", "t1"] {
        let told = one.state.activity.recent(&id(team), 200).await.unwrap();
        let count = |what: &str| told.iter().filter(|entry| entry.what.contains(what)).count();
        assert_eq!((count("production is down"), count("back up")), (15, 15), "{told:?}");
    }
}

/// One whose minute cannot be claimed, and then one whose check cannot be kept.
#[tokio::test]
async fn a_production_whose_claim_or_result_fails_keeps_no_other_from_its_check_and_no_place() {
    let url = new_database("uptime_one_fails").await;
    filled(&World::on(&url).await, 1, 12).await;
    run(
        &url,
        "CREATE FUNCTION refuse() RETURNS trigger LANGUAGE plpgsql AS 'BEGIN RAISE EXCEPTION ''made up''; END'",
    )
    .await;
    let (relay, world) = far(&url, 10, AWAY).await;
    let probe = AllSay::status(200);
    let bad = ProjectStore::all(&*world.state.projects).await.unwrap().remove(3).id;
    for (when, asked) in [("INSERT", 11), ("UPDATE", 12)] {
        let refuses = format!(
            "CREATE TRIGGER refuses BEFORE {when} ON uptime_checks FOR EACH ROW WHEN (NEW.project = '{bad}') \
             EXECUTE FUNCTION refuse()"
        );
        run(&url, &refuses).await;
        let checked = check_every_production(&world.state, &probe).await;
        assert_eq!((checked.len(), probe.asked.lock().unwrap().drain(..).count()), (12, asked), "{when}");
        for (project, checked) in checked {
            assert_eq!(checked.is_err(), project.id == bad, "{when}: {} {checked:?}", project.name);
        }
        run(&url, "DROP TRIGGER refuses ON uptime_checks").await;
        world.clock.advance(Duration::from_secs(60));
    }
    assert_eq!(world.pass().await.len(), 12, "and it is checked again as soon as it can be");
    assert_eq!(relay.most_out(), 2);
}

/// What a pass reckons a check may still cost before any was kept: one that takes production down, by what a claim took.
#[tokio::test]
async fn keeping_an_outage_takes_as_many_claims_as_a_pass_reckons() {
    let url = new_database("uptime_telling").await;
    filled(&World::on(&url).await, 1, 1).await;
    let (relay, world) = far(&url, 9, AWAY).await;
    let probe = AllSay::status(200);
    // Once up, so that going down is mailed, and then down until no connection prepares a statement for it.
    for _ in 0..MOST_CALLS {
        let (mut trips, mut down) = (Vec::new(), false);
        for status in [200, 502, 502] {
            probe.status.store(status, Ordering::Relaxed);
            relay.take();
            let checked = check_every_production(&world.state, &probe).await;
            let [(_, Ok(Some(checked)))] = checked.as_slice() else { panic!("{checked:?}") };
            down = matches!(checked.change, Some(UptimeChange::Down { .. }));
            trips = relay.take().trips;
            world.clock.advance(Duration::from_secs(60));
        }
        assert!(down);
        let claims_it = |words: &str| words.starts_with("INSERT INTO uptime_checks (project, minute) ");
        let claim = |trip: &Trip| matches!(trip, Trip::Ran(words) if claims_it(words));
        let kept = trips.split_off(trips.iter().position(claim).unwrap() + 1);
        if kept.iter().any(|trip| matches!(trip, Trip::Prepared(_))) {
            continue;
        }
        // A claim is a statement, and a ping as its connection goes back; after a transaction there are two.
        let claims = (kept.len() + usize::from(GIVEN_BACK_WITH)).div_ceil(2);
        assert_eq!(claims, TELLING as usize, "make TELLING what it is: {kept:#?}");
        return;
    }
    panic!("an outage still prepares a statement after {MOST_CALLS} of them");
}
