//! Reading a team's edge address again soon after its provider said yes to a move (decision 0086): the provider makes the
//! move seconds later, and the next look at every edge comes half a minute later. It runs beside that loop, so a move
//! that never ends keeps no other look waiting, and it takes neither a team's edge lock nor a place for looks
//! (`EdgePlaces`): those are few, and a provider may take half a minute to answer.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::sync::mpsc::UnboundedReceiver;
use tokio::time::{Instant, MissedTickBehavior};
use weft_domain::{CloudKind, TeamId};

use crate::edge::say;
use crate::side_by_side::{LooksUnderWay, TEAMS_TOGETHER};
use crate::state::{AppState, Stores};

/// From a yes to the first read, and from each read to the next.
const EVERY: Duration = Duration::from_secs(2);
/// From a yes to the last read. The next look at every edge asks for the move again.
const AT_MOST: Duration = Duration::from_secs(20);

/// A team whose address is read again.
struct Followed {
    /// When it is read no more.
    until: Instant,
    /// Whether it was named since its newest read began: what that one finds may be older than the move.
    named: bool,
}

/// Reads the address of each team that `moving` names, whose move `cloud`'s provider said yes to, until it is at its
/// holder, `AT_MOST` has passed or a read fails. A team named again meanwhile is read for `AT_MOST` from then, by the
/// same reads. No read is waited for: a call to a provider may take longer than `AT_MOST`, and holds up its own team
/// alone, as long as fewer than `TEAMS_TOGETHER` in the cloud are not answered at once.
pub(crate) async fn read_again<S: Stores>(
    state: &AppState<S>,
    cloud: CloudKind,
    mut moving: UnboundedReceiver<TeamId>,
) {
    let mut followed: BTreeMap<TeamId, Followed> = BTreeMap::new();
    let mut reads = LooksUnderWay::at_most(TEAMS_TOGETHER);
    let mut turns = tokio::time::interval(EVERY);
    turns.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            named = moving.recv() => {
                let Some(team) = named else { return };
                if followed.is_empty() {
                    turns.reset();
                }
                followed.insert(team, Followed { until: Instant::now() + AT_MOST, named: true });
            }
            turn = turns.tick(), if !followed.is_empty() => {
                followed.retain(|_, team| turn <= team.until);
                for (team, its) in &mut followed {
                    if reads.has(team) {
                        continue;
                    }
                    its.named = false;
                    reads.begin(team.clone(), read_once(state.clone(), cloud, team.clone()));
                }
            }
            Some((team, read)) = reads.next() => {
                if !matches!(read, Ok(true)) && followed.get(&team).is_some_and(|its| !its.named) {
                    followed.remove(&team);
                }
                say(vec![(Some(team), read.map(|_| Vec::new()))]);
            }
        }
    }
}

/// Reads `team`'s address once: whether it has yet to reach its holder, or why it could not be read.
async fn read_once<S: Stores>(state: AppState<S>, cloud: CloudKind, team: TeamId) -> Result<bool, String> {
    let read = state.edge(&team).read_again(state.provider_in(cloud)?, cloud).await;
    let read = read.map_err(|error| error.to_string())?;
    if read.changed {
        state.changes.announce(Some(&team)).await;
    }
    Ok(read.away)
}
