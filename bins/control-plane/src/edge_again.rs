//! Reading a team's edge address again soon after its provider said yes to a move (decision 0086): the provider makes the
//! move seconds later, and the next look at every edge comes half a minute later. It runs beside that loop, so a move
//! that never ends keeps no other look waiting, and holds the team's edge lock and a place for looks only while it reads.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, MissedTickBehavior};
use weft_domain::{CloudKind, TeamId};

use crate::edge::say;
use crate::side_by_side::teams_together;
use crate::state::{AppState, Stores};

/// From a yes to the first read, and from each read to the next.
const EVERY: Duration = Duration::from_secs(2);
/// From a yes to the last read. The next look at every edge asks for the move again.
const AT_MOST: Duration = Duration::from_secs(20);

/// Reads the address of each team that `moving` names, whose move `cloud`'s provider said yes to, until it is at its
/// holder, `AT_MOST` has passed or a read fails. A team named again meanwhile is read for `AT_MOST` from then, by the
/// same reads.
pub(crate) async fn read_again<S: Stores>(
    state: &AppState<S>,
    cloud: CloudKind,
    mut moving: UnboundedReceiver<TeamId>,
) {
    let mut until: BTreeMap<TeamId, Instant> = BTreeMap::new();
    let mut turns = tokio::time::interval(EVERY);
    turns.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            named = moving.recv() => {
                let Some(team) = named else { return };
                if until.is_empty() {
                    turns.reset();
                }
                until.insert(team, Instant::now() + AT_MOST);
            }
            turn = turns.tick(), if !until.is_empty() => {
                until.retain(|_, until| turn <= *until);
                for (team, read) in read_each(state, cloud, until.keys().cloned().collect()).await {
                    if !matches!(read, Ok(true)) {
                        until.remove(&team);
                    }
                    say(vec![(Some(team), read.map(|_| Vec::new()))]);
                }
            }
        }
    }
}

/// Reads each of `teams`' addresses once: whether it has yet to reach its holder, or why it could not be read.
async fn read_each<S: Stores>(
    state: &AppState<S>,
    cloud: CloudKind,
    teams: Vec<TeamId>,
) -> Vec<(TeamId, Result<bool, String>)> {
    let places = &state.database.edge_places;
    let read = teams_together(places.each(), teams, |team| {
        let state = state.clone();
        async move {
            let place = state.database.edge_places.take(cloud).await?;
            let read = state.edge(&team).read_again(state.provider_in(cloud)?, cloud).await;
            drop(place);
            let read = read.map_err(|error| error.to_string())?;
            if read.changed {
                state.changes.announce(Some(&team)).await;
            }
            Ok(read.away)
        }
    });
    read.await
}
