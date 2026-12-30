//! What the autoscaler decides on: a team's servers, what waits for one, and what is under way.

use std::collections::BTreeSet;

use super::{PoolLimit, PoolState};
use crate::autoscale_load::ServerLoad;
use crate::connect::{Arch, known_to_differ};
use crate::env::EnvTarget;
use crate::ids::{ProjectId, ServerId};
use crate::moves::MoveCause;
use crate::placement::{Need, ServerLabel};
use crate::spreads::Spread;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PoolServer {
    pub id: ServerId,
    pub state: PoolState,
    /// Made by Weft in a cloud account, so it may be drained and destroyed; a server connected over SSH is
    /// the team's, and only ever adds capacity.
    pub removable: bool,
    /// Whether its apps may move to another server (decision 0071): not while one is a production whose custom
    /// domain reaches it by this server's address, which only the domain's owner can point elsewhere, nor while one has
    /// its only build here, or a deploy that waits for memory (decision 1846).
    pub movable: bool,
    /// Kept for its team's edge (`EdgeRecord::keeps`, decision 0086). Removing one it names, as the holder of the edge
    /// address or the one standing by, would leave the address with one server, or none, until a look at the edge finds
    /// another; and one the address may still be routed to passes on the visitors who arrive there.
    pub edge: bool,
    /// Whether a marketplace service is on it: the autoscaler neither drains nor destroys it, since a service never moves.
    /// Apps come and go there as anywhere, and it counts against the limit as any other.
    pub has_services: bool,
    /// Whether a production may spread to it (decision 0178): labelled for production, and its agent says it takes
    /// spreads.
    pub takes_spreads: bool,
    /// Whether its agent holds each app to the figure its project says (decision 0257).
    pub takes_memory: bool,
    /// What its team lets it take (decision 0024): an app is moved to it only while it takes the app's kind.
    pub labels: BTreeSet<ServerLabel>,
    /// Its processor's kind, as its agent said (decision 0094): no app goes from one kind to the other.
    pub arch: Option<Arch>,
    pub memory_total_mb: u64,
    pub memory_reserved_mb: u64,
    pub apps: u32,
    /// What its apps did lately; empty where nothing was told.
    pub load: ServerLoad,
}

impl PoolServer {
    /// Whether it is labelled for an app of this environment, as placing one asks.
    pub(crate) fn takes(&self, environment: EnvTarget) -> bool {
        self.labels.contains(&Need::for_environment(environment).label)
    }

    /// Whether what runs on `from` may go here as far as their processors go.
    pub(crate) fn runs_builds_of(&self, from: &Self) -> bool {
        !known_to_differ(self.arch, from.arch)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pool {
    pub servers: Vec<PoolServer>,
    /// Memory wanted by apps the scheduler could not place anywhere.
    pub waiting_mb: u64,
    /// The draining servers that some of those apps are counted for, since a new one would not hold them.
    pub waited_for: BTreeSet<ServerId>,
    /// The most servers it may have, which is not the number its team set as the account's limit.
    pub limit: PoolLimit,
    /// The productions' spreads on these servers, in every phase (decision 0178).
    pub spreads: Vec<Spread>,
    /// Who asked for each move of the team's that has not reached its new server yet: nothing is evened out meanwhile.
    pub under_way: Vec<MoveCause>,
    /// The apps whose newest deploy waits for more memory than the server they run on has for them (decision 1846). The
    /// autoscaler moves none of them, for that deploy would be handed what the app has.
    pub wait_for_memory: BTreeSet<(ProjectId, EnvTarget)>,
}
