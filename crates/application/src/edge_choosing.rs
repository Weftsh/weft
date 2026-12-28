//! The first half of a look at a team's edge (decision 0086, `specs/tla/EdgeAddress.tla`): which server holds the address
//! and which stands by. A quiet agent is not a failed server, as it may be the control plane that it cannot reach: the
//! routers of the quiet servers that matter (`weft_domain::edge_chosen::to_ask`) are asked first, from outside, as failover asks
//! them (decision 0177). So it is taken in two steps, reading (`EdgeRows::all`, once for every team, and `Look::of` each)
//! and writing (`Edge::choose`), with nothing held while the other teams are looked at and the routers are asked in
//! between (`ask_routers`): the write is a compare-and-set, and is refused where the record changed meanwhile.

use core::future::Future;
use std::collections::BTreeMap;
use std::sync::OnceLock;

use weft_domain::edge::changed;
use weft_domain::edge_chosen::{QUIET_HOLDER_KEEPS, Weighed, choose, to_ask, told};
use weft_domain::failover::{Unanswered, in_grace};
use weft_domain::{Activity, EdgeRecord, ServerId, ServerRecord, TeamId, Timestamp, Unfit};
use weft_ports::{
    ActivityStore, AlertStore, Clock, CloudStore, CloudStoreError, EdgeStore, EdgeWritten, Ids, Sealer,
    ServerStore, ServerStoreError, TellsOfEdges, UptimeProbe,
};

use crate::edge::{Edge, EdgeError, Rows, Sorted};
use crate::routers_asked::{MOST_ASKED, a_turn_each, ask_router};
use crate::together::together;

/// What became of asking each quiet server's router.
pub type Answers = BTreeMap<ServerId, Result<(), Unanswered>>;

/// Why no team's rows could be read: no team's own failure.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RowsUnread {
    #[error(transparent)]
    Servers(#[from] ServerStoreError),
    #[error(transparent)]
    Clouds(#[from] CloudStoreError),
}

/// A team's edge that is on, and that team's own rows, as a pass read them for every team at once.
#[derive(Debug)]
pub struct EdgeRows {
    edge: EdgeRecord,
    rows: Rows,
    /// Before the first read, so that no server counts as quiet for the time the pass itself takes.
    read_at: Timestamp,
}

impl EdgeRows {
    /// Those of every team whose edge is on, in one read of the edges and then one each of the cloud servers, the servers
    /// and the placements; in the first alone where no edge is on.
    pub async fn all(
        servers: &(impl ServerStore + EdgeStore),
        clouds: &impl CloudStore,
        clock: &(impl Clock + ?Sized),
    ) -> Result<Vec<Self>, RowsUnread> {
        let read_at = clock.now();
        let mut edges = servers.edges().await?;
        edges.retain(EdgeRecord::on);
        if edges.is_empty() {
            return Ok(Vec::new());
        }
        let teams: Vec<TeamId> = edges.iter().map(|edge| edge.team.clone()).collect();
        let mut each: BTreeMap<TeamId, Rows> = BTreeMap::new();
        for made in clouds.servers_of(&teams).await? {
            each.entry(made.team.clone()).or_default().made.push(made);
        }
        let mut whose = BTreeMap::new();
        for server in servers.list_of(&teams).await? {
            whose.insert(server.id.clone(), server.team.clone());
            each.entry(server.team.clone()).or_default().servers.push(server);
        }
        // ast-grep-ignore: every-teams-rows-for-one -- once for every team whose edge is on.
        for placement in servers.placements().await? {
            // On a server of a team whose edge is off, most of them.
            let Some(team) = whose.get(&placement.server) else { continue };
            each.entry(team.clone()).or_default().placements.push(placement);
        }
        let read = edges.into_iter().map(|edge| {
            let rows = each.remove(&edge.team).unwrap_or_default();
            Self { edge, rows, read_at }
        });
        Ok(read.collect())
    }
}

/// A team's edge and its servers as one look judges them.
#[derive(Debug)]
pub struct Look {
    edge: EdgeRecord,
    sorted: Sorted,
    /// The servers whose routers are to be asked before one is chosen.
    ask: Vec<ServerRecord>,
    /// Whether the holder, quiet, is left alone and not asked: the control plane has just started.
    spared: bool,
    /// Those whose agent says they have their part in the edge.
    told: Vec<ServerId>,
    /// Whether the holder's agent has been quiet for so long that it gives the address to one of those.
    long_quiet: bool,
}

impl Look {
    /// What `read` makes of a team's servers, for a control plane that started at `started`: in its first minute it
    /// takes no address away for quiet, as no agent could call while no control plane ran (`failover::in_grace`). The
    /// region of an address made before Weft kept it is its holder's until the second half of a look has asked the
    /// provider (`made_in`).
    pub fn of(read: EdgeRows, started: Timestamp) -> Self {
        let EdgeRows { edge, rows, read_at: now } = read;
        let sorted = rows.sorted(edge.cloud, edge.region.as_deref(), edge.holder.as_ref(), now);
        let holder = sorted.servers.iter().find(|s| Some(&s.id) == edge.holder.as_ref());
        let spared = in_grace(started, now) && holder.is_some_and(|h| sorted.out.quiet.contains(&h.id));
        let long_quiet = !spared && holder.is_some_and(|h| now.since(h.last_seen) >= QUIET_HOLDER_KEEPS);
        let told = told(&sorted.servers, edge.address);
        let ask =
            if spared { Vec::new() } else { to_ask(edge.holder.as_ref(), long_quiet, &sorted.out, &told) };
        let ask = sorted.servers.iter().filter(|s| ask.contains(&s.id)).cloned().collect();
        Self { edge, sorted, ask, spared, told, long_quiet }
    }

    pub fn team(&self) -> &TeamId {
        &self.edge.team
    }

    /// Whether any router is to be asked before a server is chosen.
    pub fn asks(&self) -> bool {
        !self.ask.is_empty()
    }

    /// Whether this look takes `server`, quiet, to answer visitors.
    fn serves(&self, server: &ServerId, answers: &Answers) -> bool {
        let spared = self.spared && self.edge.holder.as_ref() == Some(server);
        spared || answers.get(server).is_some_and(Result::is_ok)
    }

    /// Why `server` cannot hold the address, by what its router answered too.
    fn unfit(&self, server: &ServerId, answers: &Answers) -> Option<Unfit> {
        let why = self.sorted.out.unfit.get(server).copied()?;
        Some(match (why, answers.get(server)) {
            (Unfit::Offline, Some(Err(Unanswered::Failed(_)))) => Unfit::NotReached,
            (Unfit::Offline, None | Some(Ok(()))) if self.edge.holder.as_ref() == Some(server) => {
                Unfit::LongQuiet
            }
            _ => why,
        })
    }
}

impl<S, Cl, A, X, I, C> Edge<'_, S, Cl, A, X, I, C>
where
    S: ServerStore + TellsOfEdges<A>,
    Cl: CloudStore,
    A: ActivityStore + AlertStore,
    X: Sealer + ?Sized,
    I: Ids + ?Sized,
    C: Clock + ?Sized,
{
    /// Replaces a holder or standby that `look` found can no longer hold the address, its quiet servers' routers having
    /// given `answers`. What it wrote in the activity log, in the step that wrote the choice: nothing where the record
    /// changed since it was read, and an entry that cannot be written leaves the choice to the next look. It writes to the
    /// store alone, so it waits on no provider and on no router.
    pub async fn choose(&self, look: &Look, answers: &Answers) -> Result<Vec<Activity>, EdgeError> {
        let (edge, out) = (&look.edge, &look.sorted.out);
        let answering: Vec<ServerId> =
            out.quiet.iter().filter(|server| look.serves(server, answers)).cloned().collect();
        let weighed =
            Weighed { fit: &out.fit, answering: &answering, told: &look.told, long_quiet: look.long_quiet };
        let (holder, standby) = choose(edge.holder.as_ref(), edge.standby.as_ref(), weighed);
        if (holder.as_ref(), standby.as_ref()) == (edge.holder.as_ref(), edge.standby.as_ref()) {
            return Ok(Vec::new());
        }
        let (servers, holder, standby) = (self.servers, holder.as_ref(), standby.as_ref());
        let Some(words) = changed(edge, holder, standby, &|server| look.unfit(server, answers)) else {
            // conditional-write-dropped: refused, the next look chooses anew; there is nothing to tell either way
            servers.choose_edge(self.team, edge.revision, holder, standby).await?;
            return Ok(Vec::new());
        };
        let word = self.word(words);
        let written = servers
            .choose_edge_telling(self.activity, self.team, edge.revision, holder, standby, &word)
            .await?;
        Ok(if matches!(written, EdgeWritten::Done(_)) { vec![word.entry] } else { Vec::new() })
    }
}

/// One look's routers as they answer.
struct Round<'l> {
    look: &'l Look,
    heard: BTreeMap<&'l ServerId, OnceLock<Result<(), Unanswered>>>,
}

/// Asks the routers of all of `looks`, one look for each team, side by side, and does `then` with a look and what its own
/// routers answered as the last of them does: a router that never answers holds up its own team for as long as the probe
/// waits, and no other. What `then` came to for each.
pub async fn ask_routers<'l, U, G>(
    probe: &U,
    looks: &'l [Look],
    then: impl Fn(&'l Look, Answers) -> G,
) -> Vec<G::Output>
where
    U: UptimeProbe + ?Sized,
    G: Future,
{
    let round = |look: &'l Look| Round {
        look,
        heard: look.ask.iter().map(|server| (&server.id, OnceLock::new())).collect(),
    };
    let rounds: BTreeMap<&TeamId, Round<'l>> = looks.iter().map(|look| (look.team(), round(look))).collect();
    // Made before any is waited on: a closure over a borrowed server, held across the wait, is not `Send`.
    let asks: Vec<_> = a_turn_each(looks.iter().flat_map(|look| &look.ask))
        .into_iter()
        .map(|server| async move { (server, ask_router(probe, server).await) })
        .collect();
    let (rounds, then) = (&rounds, &then);
    let done = together(MOST_ASKED, asks, |(server, answered)| async move {
        let round = rounds.get(&server.team)?;
        // Each is asked once, so nothing is set twice.
        let _ = round.heard.get(&server.id)?.set(answered);
        let heard = round.heard.iter().map(|(id, answer)| Some(((*id).clone(), answer.get()?.clone())));
        // None until the last of them has answered.
        let answers: Option<Answers> = heard.collect();
        Some(then(round.look, answers?).await)
    });
    done.await.into_iter().flatten().collect()
}
