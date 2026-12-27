//! The rule of what still fits into a minute, with made-up times, and whole passes on a clock of their own: a claim, a
//! look at a production and a keep each take as long as the test says. The same on a real database is
//! `http/database_trips_uptime_places_tests.rs`.

use std::sync::Mutex as Shared;

use weft_domain::TeamId;

use super::*;
use crate::side_by_side::each_in_its_turns;
use crate::team_turns::TeamTurns;

const fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn a_check_starts_only_while_it_and_all_that_are_under_way_can_still_be_kept() {
    use Next::{Late, Starts, Waits};
    // A keep that tells a team is reckoned as 12 claims: 1.68 s where a claim takes 140 ms.
    for (into, places, under_way, claim, longest_keep, next) in [
        (0, 2, 0, 0, 0, Starts),
        (48_000, 2, 0, 0, 0, Starts),
        (48_001, 2, 0, 0, 0, Late),
        (46_180, 2, 0, 140, 0, Starts),
        (46_181, 2, 0, 140, 0, Late),
        // Two places keep the one under way beside it; one place keeps it before.
        (46_180, 2, 1, 140, 0, Starts),
        (46_180, 1, 1, 140, 0, Waits),
        (44_500, 1, 1, 140, 0, Starts),
        // One of them kept makes room again.
        (0, 2, 55, 140, 0, Starts),
        (0, 2, 56, 140, 0, Waits),
        // The longest keep of this pass counts where it is more than was reckoned, and a short one never less.
        (0, 2, 23, 140, 4_000, Waits),
        (0, 2, 22, 140, 3_900, Starts),
        (0, 2, 56, 140, 200, Waits),
        (46_500, 2, 9, 140, 0, Late),
    ] {
        let pace = Pace { under_way, claims: 2, claiming: ms(2 * claim), longest_keep: ms(longest_keep) };
        let said = pace.next(ms(into), places);
        assert_eq!(said, next, "{into} ms into it, with {under_way} under way in {places} places: {pace:?}");
    }
}

#[test]
fn two_of_ten_connections_are_a_passs_and_one_of_fewer() {
    let most = |connections| UptimePlaces::among(connections).most;
    assert_eq!([5, 9, 10, 40].map(most), [1, 1, 2, 2]);
    assert_eq!(UptimePlaces::default().most, 2);
}

/// A production: whose it is, how long it takes to answer, and how long what is found takes to keep.
#[derive(Clone, Copy)]
struct Production {
    team: &'static str,
    answers: Duration,
    keeps: Duration,
}

/// What a minute's pass came to.
#[derive(Debug, Default)]
struct Minute {
    /// Whose production was claimed and whose was kept, in order.
    said: Vec<(&'static str, &'static str)>,
    /// Those there was no time for.
    late: usize,
    took: Duration,
}

impl Minute {
    fn count(&self, what: &str, team: &str) -> usize {
        self.said.iter().filter(|said| **said == (what, team)).count()
    }
}

/// A pass over `productions` in two places, a claim taking `claims`, on a clock that moves on as nothing else does.
async fn pass_over(productions: Vec<Production>, claims: Duration) -> Minute {
    let began = Instant::now();
    let pass = Arc::new(Pass::begin(&UptimePlaces::default(), began));
    let (turns, said) = (TeamTurns::new(64, 500), Arc::new(Shared::new(Vec::new())));
    let checks = productions.into_iter().map(|Production { team, answers, keeps }| {
        let (pass, said) = (Arc::clone(&pass), Arc::clone(&said));
        let check = async move {
            let claim = async {
                said.lock().unwrap().push(("claimed", team));
                tokio::time::sleep(claims).await;
            };
            let (under_way, ()) = pass.claim(claim).await?;
            tokio::time::sleep(answers).await;
            pass.keep(under_way, tokio::time::sleep(keeps)).await;
            said.lock().unwrap().push(("kept", team));
            Some(())
        };
        (turns.of(&TeamId::parse(&format!("team_{team}")).unwrap()).to_vec(), check)
    });
    let made = each_in_its_turns(checks).await;
    let late = made.iter().filter(|made| matches!(made, Some(None))).count();
    let said = std::mem::take(&mut *said.lock().unwrap());
    Minute { said, late, took: began.elapsed() }
}

fn of(count: usize, team: &'static str, answers: Duration, keeps: Duration) -> Vec<Production> {
    vec![Production { team, answers, keeps }; count]
}

/// All of them ask to be claimed at once, and places are given in the order asked.
#[tokio::test(start_paused = true)]
async fn with_five_hundred_due_a_result_waits_for_one_claim_and_never_for_all() {
    let minute = pass_over(of(500, "shop", ms(1), ms(10)), ms(10)).await;
    assert_eq!((minute.count("kept", "shop"), minute.late), (500, 0));
    let mut waiting = 0_i32;
    for (what, _) in &minute.said {
        waiting += if *what == "claimed" { 1 } else { -1 };
        assert!(waiting <= 3, "one being claimed, one being kept, and one that waits: {waiting}");
    }
}

/// The worst minute: every production has gone silent, and each is an outage to tell, with the database 70 ms away.
#[tokio::test(start_paused = true)]
async fn a_pass_over_two_hundred_silent_productions_is_over_before_the_next_minutes() {
    let teams = ["acme", "globex", "initech", "umbrella"];
    let silent = |keeps| teams.iter().flat_map(|team| of(50, team, LOOK, keeps)).collect::<Vec<_>>();
    for keeps in [ms(1_680), ms(3_000), ms(140)] {
        let minute = pass_over(silent(keeps), ms(140)).await;
        assert!(minute.took <= OVER, "each kept in {keeps:?}: {minute:?}");
        let kept: usize = teams.iter().map(|team| minute.count("kept", team)).sum();
        let claimed: usize = teams.iter().map(|team| minute.count("claimed", team)).sum();
        assert_eq!((kept, kept + minute.late), (claimed, 200), "claimed is kept, and the rest are late");
        assert!(kept >= 30, "each kept in {keeps:?}: {kept}");
    }
}

#[tokio::test(start_paused = true)]
async fn one_teams_silent_productions_keep_none_of_anothers_from_their_check() {
    let mut due = of(64, "quiet", LOOK, ms(140));
    due.extend(of(30, "shop", ms(200), ms(140)));
    let minute = pass_over(due, ms(140)).await;
    assert_eq!((minute.count("kept", "shop"), minute.count("kept", "quiet")), (30, 64), "{minute:?}");
    assert!(minute.took <= OVER, "{minute:?}");
}

/// Its check is over as it is dropped, however it ended: nothing is reckoned for it any more, and its place is free.
#[tokio::test(start_paused = true)]
async fn a_check_given_up_after_its_claim_is_no_longer_under_way() {
    let pass = Pass::begin(&UptimePlaces::among(5), Instant::now());
    let (under_way, claimed) = pass.claim(async { Err::<(), _>("the database is away") }).await.unwrap();
    assert!(claimed.is_err());
    assert_eq!((pass.pace.borrow().under_way, pass.places.free.available_permits()), (1, 1));
    drop(under_way);
    assert_eq!(pass.pace.borrow().under_way, 0);
}
