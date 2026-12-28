//! A team's turn over its moves, a drain, one that a person stops and a move off a busy server read that team's rows
//! alone: two teams in one database, each with a server that drains, a move nobody took on in time and a spread that has
//! to end. No statement of what the first does takes every team's, and nothing of the second's changes.

use std::collections::BTreeSet;
use std::sync::Arc;

use weft_adapter_fakes::ManualClock;
use weft_application::{InBucket, MoveStep};
use weft_domain::{EnvTarget, Move, Placement, ServerRecord, Spread, Standing};
use weft_ports::{MoveStore as _, ServerStore as _, SpreadStore as _};

use super::super::super::relay::{Relay, new_database, run};
use super::super::super::teams::plane;
use super::{Team, read_by_team};

impl Team<'_> {
    /// Its first server drains, as a person asked or by whoever left it so.
    async fn drains(&self) {
        let (servers, first) = (&self.state.servers, self.server(1));
        assert!(servers.stand(&first, Standing::Active, Standing::Draining, false).await.unwrap());
    }

    /// Its servers and what is on them, going between them and spread over them.
    async fn has(&self) -> (Vec<ServerRecord>, Vec<Placement>, Vec<Move>, Vec<Spread>) {
        let (servers, id) = (&self.state.servers, self.id());
        (
            servers.list(&id).await.unwrap(),
            servers.placements_in(&id).await.unwrap(),
            servers.moving_in(&id).await.unwrap(),
            servers.spreads_in(&id).await.unwrap(),
        )
    }
}

/// The relay sees a team's placements as a read of `servers` (`database_trips_servers_teams_tests.rs`): that a move was
/// booked says that they were read.
#[tokio::test]
async fn no_statement_of_a_turn_a_drain_or_a_move_off_reads_what_every_team_has() {
    let database = new_database("turn_own_rows").await;
    let relay = Relay::to(&database).await;
    let mut state = plane(&relay.url).await;
    // An hour on, so that a move booked at the start of time is overdue.
    state.clock = Arc::new(ManualClock::at(60 * 60 * 1_000));
    // The other team's rows are the older ones: whoever takes the first of all takes theirs.
    let theirs = Team::of(&state, "hubot", 4_096).await;
    let ours = Team::of(&state, "octocat", 4_096).await;
    let stays = ours.stays("stays").await;
    for team in [&theirs, &ours] {
        // Before the move: nothing starts to spread to a server while an app moves there.
        team.spreads("spread").await;
        team.moves("moving").await;
        team.drains().await;
    }
    // A private app runs on its home alone, and a move has 45 minutes to switch.
    run(&database, "UPDATE projects SET private = true WHERE name = 'spread'").await;
    run(&database, "UPDATE moves SET booked_at = 1").await;
    let before = theirs.has().await;
    assert_eq!((before.0.len(), before.1.len(), before.2.len(), before.3.len()), (2, 2, 1, 1));

    let id = ours.id();
    let (moving, builds) = (state.moving(&id), state.builds_kept(&InBucket::Held));
    let (from, to) = (ours.server(1), ours.server(2));
    let every = BTreeSet::from(["spreads", "moves"]);
    // The target of the move under way says that it cannot run the app, which ends the move and any drain.
    let fails = async || {
        let booked = state.servers.moving_in(&id).await.unwrap().remove(0);
        assert!(moving.report(&to, &booked.id, MoveStep::Failed("no".to_owned())).await.unwrap());
        relay.take();
    };

    relay.take();
    assert!(moving.end_unrouted_spreads(&*state.reports).await.unwrap(), "the private app's spread ends");
    assert_eq!(read_by_team(&relay, "as spreads are ended"), BTreeSet::from(["spreads"]));

    assert!(moving.step(true, &builds).await.unwrap(), "the overdue move is cancelled");
    assert_eq!(read_by_team(&relay, "in a turn that cancels a move"), every);
    assert!(state.servers.moving_in(&id).await.unwrap().is_empty());

    relay.take();
    let drained = moving.drain(from.as_str(), "octocat", &builds).await.unwrap();
    assert_eq!((drained.apps, drained.moving.map(|m| m.to)), (3, Some(to.clone())));
    assert_eq!(read_by_team(&relay, "in a drain"), every);

    let undrained = moving.undrain(from.as_str(), "octocat").await.unwrap();
    assert!(undrained.was_draining && undrained.moving.is_some_and(|m| m.team == id));
    assert_eq!(read_by_team(&relay, "as a drain is stopped"), BTreeSet::from(["moves"]));

    fails().await;
    ours.drains().await;
    assert!(moving.step(true, &builds).await.unwrap(), "the drain books its next move");
    assert_eq!(read_by_team(&relay, "in a turn that goes on with a drain"), every);

    fails().await;
    let relieved =
        moving.relieve(&from, &to, &stays.id, EnvTarget::Production, &builds, "it is busy").await.unwrap();
    assert_eq!(relieved.map(|(m, _)| m.project), Some(stays.id));
    assert_eq!(
        read_by_team(&relay, "as an app moves off a busy server"),
        BTreeSet::from(["placements", "spreads"])
    );

    assert_eq!(theirs.has().await, before, "the other team's are as they were");
}
