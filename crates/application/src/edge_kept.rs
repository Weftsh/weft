//! A team that turned edge mode off reads once why its address is still billed: the DNS provider has not taken Weft's change
//! of a name that leads there, so a pass over the names kept the address (`crate::names_refused`). Every pass of every
//! control plane looks, and the store marks who tells, with the entry in the same step (`specs/tla/StepTold.tla`).

use std::collections::BTreeMap;
use std::time::Duration;

use weft_domain::edge::not_given_back;
use weft_domain::{Activity, EdgeRecord, TeamId, Timestamp};
use weft_ports::{ServerStoreError, TellsOfEdges, Word};

use crate::edge::EDGE;
use crate::names_refused::EdgeKept;

/// How long after edge mode was turned off a team is told, so that a DNS provider's short trouble mails nobody.
const TOLD_AFTER: Duration = Duration::from_secs(10 * 60);

/// What came of telling the teams whose edges a pass kept.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct KeptTold {
    /// The teams told now, and not before.
    pub told: Vec<TeamId>,
    /// Those that could not be, and why: the next pass tries again.
    pub failed: Vec<(TeamId, ServerStoreError)>,
}

/// Tells the team of each edge a pass `kept` for a refused name, and that was turned off long enough before `now`, in its
/// activity log and by mail, unless it was told already. One that is on, held by no server, tells nothing: its team has read
/// that no server can take the address. One team's telling that fails holds up no other's.
pub async fn tell_kept<S, A>(
    servers: &S,
    activity: &A,
    kept: &BTreeMap<TeamId, EdgeKept>,
    now: Timestamp,
) -> Result<KeptTold, ServerStoreError>
where
    S: TellsOfEdges<A>,
{
    let mut came = KeptTold::default();
    if kept.is_empty() {
        return Ok(came);
    }
    for edge in servers.edges().await? {
        // As the pass read it: one that changed since is the next pass's.
        let names = kept.get(&edge.team).filter(|kept| kept.is(&edge)).map(|kept| kept.names);
        let Some(word) = names.and_then(|names| word(&edge, names, now)) else { continue };
        match servers.edge_kept_telling(activity, &edge, now, &word).await {
            Ok(true) => came.told.push(edge.team),
            Ok(false) => {}
            Err(error) => came.failed.push((edge.team, error)),
        }
    }
    Ok(came)
}

/// The word of `edge`, kept for `names` names, if its team is to be told at `now`.
fn word(edge: &EdgeRecord, names: usize, now: Timestamp) -> Option<Word> {
    edge.ending.filter(|ending| now >= ending.plus(TOLD_AFTER))?;
    let (what, why) = not_given_back(edge, names);
    let (team, by) = (edge.team.clone(), EDGE.to_owned());
    Some(Word::mailed(Activity { team, at: now, by, what, why, done: false }))
}

#[cfg(test)]
#[path = "edge_kept_tests.rs"]
mod tests;
