use super::*;
use crate::ids::TeamId;
use crate::rollout::{Instruction, Moved, QUIET_SECONDS, Stage, TAKE_WITHIN_SECONDS};

const WHY: &str = "https://releases.example/v1.4.0/SHA256SUMS answered 503";

fn moved() -> Vec<Moved> {
    // Two teams' servers, the operator's first.
    let team = |n: u32| if n < 2 { TeamId::first() } else { TeamId::parse("team_other").unwrap() };
    let server = |n: u32| ServerId::parse(&format!("srv_{n}")).unwrap();
    (0..4).map(|n| Moved { server: server(n), team: team(n) }).collect()
}

/// A rollout whose canary, the first of `moved`, was told to take the release at `at`.
fn told(moved: &[Moved], at: u64) -> Rollout {
    let mut rollout = Rollout::new("1.4.0", 0);
    take(&mut rollout, &moved[0], at);
    rollout
}

fn take(rollout: &mut Rollout, m: &Moved, at: u64) {
    rollout.took((&m.server, &m.team), "1.3.0", at);
}

fn instruction(rollout: &Rollout, m: &Moved, moved: &[Moved], now: u64) -> Option<Instruction> {
    rollout.instruction((&m.server, &m.team), "1.3.0", moved, now)
}

#[test]
fn a_release_that_could_not_be_fetched_is_held_against_nobody_and_offered_again() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    assert!(rollout.unfetched(&moved[0].server, "1.4.0", WHY));
    rollout.overdue(100 + 10 * TAKE_WITHIN_SECONDS, 0);
    rollout.settle(&moved, 200);
    assert!(!rollout.halted && rollout.held_back().is_empty());
    assert_eq!(rollout.stage, Stage::Canary, "nor has it been tried");
    let taken = &rollout.taken()[&moved[0].server];
    assert_eq!(taken.health, Some(Health::Unfetched));
    assert!(taken.detail.as_deref().is_some_and(|said| said.ends_with(WHY)), "{taken:?}");
    assert_eq!(instruction(&rollout, &moved[0], &moved, 200), Some(Instruction::Take), "once it asks");
    assert_eq!(instruction(&rollout, &moved[1], &moved, 200), None, "the canary goes first all the same");
    // Told again, it has ten minutes from then: silent for as long, it counts as any other.
    take(&mut rollout, &moved[0], 5_000);
    let taken = &rollout.taken()[&moved[0].server];
    assert_eq!((taken.at, taken.health), (5_000, Some(Health::Retaking)));
    assert!(taken.detail.as_deref().is_some_and(|said| said.ends_with(WHY)), "still said: {taken:?}");
    assert_eq!(
        instruction(&rollout, &moved[0], &moved, 5_100),
        Some(Instruction::Take),
        "its answer was lost"
    );
    rollout.overdue(5_000 + TAKE_WITHIN_SECONDS - 1, 0);
    assert!(rollout.held_back().is_empty());
    rollout.overdue(5_000 + TAKE_WITHIN_SECONDS, 0);
    assert_eq!(rollout.held_back().len(), 1);
}

#[test]
fn a_server_that_gets_it_in_the_end_runs_it_or_does_not_as_any_other() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    rollout.unfetched(&moved[0].server, "1.4.0", WHY);
    take(&mut rollout, &moved[0], 200);
    let mut fails = rollout.clone();
    rollout.heard(&moved[0].server, "1.4.0", None);
    assert!(rollout.unfetched(&moved[0].server, "1.4.0", WHY), "late word of an earlier try");
    assert_eq!(rollout.taken()[&moved[0].server].health, Some(Health::Healthy), "it runs it");
    rollout.settle(&moved, 200);
    assert_eq!(rollout.stage, Stage::All, "the canary is the early stage of four");
    fails.heard(&moved[0].server, "1.3.0", Some(("1.4.0", "it did not start")));
    assert_eq!(fails.held_back().len(), 1);
    assert!(!fails.unfetched(&moved[0].server, "1.3.9", WHY), "of a release before this one");
}

/// Somebody installs the release there by hand meanwhile: it runs it, however it came.
#[test]
fn a_server_that_runs_it_all_the_same_is_healthy() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    rollout.unfetched(&moved[0].server, "1.4.0", WHY);
    rollout.heard(&moved[0].server, "1.4.0", None);
    assert_eq!(rollout.taken()[&moved[0].server].health, Some(Health::Healthy));
}

/// A server that can never reach the releases' host, and says so at once each time: an hour into the rollout, however
/// often it has asked since, another takes its place, and the stage is over a quiet hour after that one took it.
#[test]
fn a_server_that_never_gets_it_has_another_take_its_place_after_an_hour() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    for at in [100, 1_900, 3_700] {
        take(&mut rollout, &moved[0], at);
        rollout.unfetched(&moved[0].server, "1.4.0", WHY);
        rollout.settle(&moved, at);
    }
    assert_eq!(rollout.stage, Stage::Canary);
    assert_eq!(instruction(&rollout, &moved[2], &moved, QUIET_SECONDS - 1), None);
    assert_eq!(instruction(&rollout, &moved[2], &moved, QUIET_SECONDS), Some(Instruction::Take));
    take(&mut rollout, &moved[2], QUIET_SECONDS);
    rollout.heard(&moved[2].server, "1.4.0", None);
    rollout.settle(&moved, 2 * QUIET_SECONDS);
    assert_eq!(rollout.stage, Stage::All, "one that runs it stands in for the one that has not tried it");
}

/// The rollout finishes while the one that once could not get the release tries it again, as nobody waits for that: its
/// word is then its own alone, as that of one told afterwards is.
#[test]
fn one_trying_it_again_as_the_rollout_finishes_fails_alone() {
    let moved = moved();
    let mut rollout = told(&moved, 100);
    rollout.unfetched(&moved[0].server, "1.4.0", WHY);
    for (m, at) in moved[1..].iter().zip([200, 300, 400]) {
        take(&mut rollout, m, at);
        rollout.heard(&m.server, "1.4.0", None);
    }
    rollout.stage = Stage::All;
    take(&mut rollout, &moved[0], 400 + QUIET_SECONDS - 1);
    assert_eq!(rollout.finished_at, None);
    let late = Moved { server: ServerId::parse("srv_late").unwrap(), team: moved[3].team.clone() };
    take(&mut rollout, &late, 400 + QUIET_SECONDS);
    assert_eq!(rollout.finished_at, Some(400 + QUIET_SECONDS));
    rollout.heard(&moved[0].server, "1.3.0", Some(("1.4.0", "it did not start")));
    assert_eq!(rollout.taken()[&moved[0].server].health, Some(Health::Unhealthy));
    assert!(rollout.held_back().is_empty(), "its team's others run it, and keep it");
}

/// What one team's servers do, first in the order and first to ask each time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Theirs {
    NeverAsk,
    /// Told to take the release, they say as late as they may that they could not get it, and ask again at once.
    AskAgainAtOnce,
}

/// A rollout to fifteen servers of `teams` that do as the agent does, and to `theirs`, of one team more.
#[derive(Debug, Clone, Copy)]
struct Played {
    theirs: u32,
    teams: u32,
    they: Theirs,
    /// Until when the releases' host answers nobody.
    down_until: u64,
    /// Whether the release starts anywhere.
    good: bool,
}

/// What came of it among the others, in minutes from the start.
#[derive(Debug, Default, PartialEq, Eq)]
struct Outcome {
    first_told: Option<u64>,
    all_run_it: Option<u64>,
    /// How many of them have run it, well or not.
    tried: usize,
}

const TICK: u64 = 60;
/// How long a server that got the release takes to say how it goes.
const SAYS_AFTER: u64 = 180;

impl Played {
    fn play(self, hours: u64) -> Outcome {
        let server = |n: u32, team: u32| Moved {
            server: ServerId::parse(&format!("srv_{n}")).unwrap(),
            team: TeamId::parse(&format!("team_{team}")).unwrap(),
        };
        let hostile: Vec<Moved> = (0..self.theirs).map(|n| server(n, 0)).collect();
        let honest: Vec<Moved> = (0..15).map(|n| server(100 + n, 1 + n % self.teams)).collect();
        let moved = [hostile.clone(), honest.clone()].concat();
        let mut rollout = Rollout::new("1.4.0", 0);
        let mut outcome = Outcome::default();
        // When each of the others asks again after it could not get the release, and how long it waited for that.
        let mut waits = vec![(0, 0); honest.len()];
        for now in (0..hours * 3600).step_by(usize::try_from(TICK).unwrap()) {
            // As the control plane hears a claim: what was said is taken in, and only then is it answered.
            let asks = |rollout: &mut Rollout, m: &Moved| {
                rollout.overdue(now, 0);
                rollout.settle(&moved, now);
                let told = instruction(rollout, m, &moved, now) == Some(Instruction::Take);
                if told {
                    take(rollout, m, now);
                }
                told
            };
            for m in hostile.iter().filter(|_| self.they == Theirs::AskAgainAtOnce) {
                if rollout.taken().get(&m.server).is_some_and(|t| now >= t.at + TAKE_WITHIN_SECONDS - TICK) {
                    rollout.unfetched(&m.server, "1.4.0", WHY);
                }
                asks(&mut rollout, m);
            }
            for (m, (until, waited)) in honest.iter().zip(&mut waits) {
                let told = rollout.taken().get(&m.server).filter(|t| t.is_trying()).map(|t| t.at);
                if told.is_some() && now < self.down_until {
                    rollout.unfetched(&m.server, "1.4.0", WHY);
                    *waited = (*waited * 2).clamp(60, 1_800);
                    *until = now + *waited;
                } else if let Some(told) = told {
                    if now < told + SAYS_AFTER {
                        continue;
                    }
                    outcome.tried += 1;
                    let failed = (!self.good).then_some(("1.4.0", "it did not start"));
                    rollout.heard(&m.server, if self.good { "1.4.0" } else { "1.3.0" }, failed);
                } else if now >= *until && asks(&mut rollout, m) {
                    outcome.first_told = outcome.first_told.or(Some(now / 60));
                }
            }
            if outcome.tried == honest.len() {
                outcome.all_run_it = Some(now / 60);
                break;
            }
        }
        assert_eq!(rollout.held_back().is_empty(), self.good || outcome.tried == 0);
        outcome
    }
}

/// The attack: the server a rollout reaches first, or every one of a team's, is told to take the release, says that it
/// could not get it, and asks again, for ever. It keeps the release from the other teams for no longer than servers
/// that never ask for work do, but for the ten minutes the first of them is given to call in.
#[test]
fn a_team_that_asks_again_for_ever_holds_up_no_team_but_its_own() {
    for theirs in [1, 5] {
        let idle = Played { theirs, teams: 3, they: Theirs::NeverAsk, down_until: 0, good: true };
        let (idle, asking) = (idle.play(6), Played { they: Theirs::AskAgainAtOnce, ..idle }.play(6));
        assert_eq!(idle.first_told, Some(QUIET_SECONDS / 60), "another stands in after an hour");
        let as_soon = |it: Option<u64>, idle: Option<u64>| it.unwrap() <= idle.unwrap() + 10;
        assert!(as_soon(asking.first_told, idle.first_told), "{theirs}: {asking:?}, {idle:?}");
        assert!(as_soon(asking.all_run_it, idle.all_run_it), "{theirs}: {asking:?}, {idle:?}");
    }
}

/// The releases' host was down for hours, so that every team has a server that missed the release. They still take it
/// one after another once it is there: one that starts nowhere is tried by no more of them than if it had been there from
/// the start. And a team that never stops asking keeps none of them from it.
#[test]
fn a_release_every_team_once_missed_is_still_tried_by_one_server_at_a_time() {
    for (theirs, teams, down_hours) in [(0, 1, 5), (0, 15, 0), (0, 15, 5), (5, 15, 5), (5, 3, 5)] {
        let down_until = down_hours * 3600;
        let bad = Played { theirs, teams, they: Theirs::AskAgainAtOnce, down_until, good: false };
        let (good, bad) = (Played { good: true, ..bad }.play(down_hours + 4), bad.play(down_hours + 4));
        assert!((1..=3).contains(&bad.tried), "{theirs}, {teams}, {down_hours}: {bad:?}");
        assert!(
            good.all_run_it.unwrap() <= (down_hours + 3) * 60,
            "{theirs}, {teams}, {down_hours}: {good:?}"
        );
    }
}
