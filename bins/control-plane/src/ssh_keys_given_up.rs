//! Weft's own SSH keys given up by themselves (decision 0251; `Turn` in `specs/tla/SshKeyGivenUp.tla`): every half
//! minute, each server's key that is due, since its agent has called in after the install and nobody said to keep it, is
//! forgotten in one step of the store, and its line then taken off the server, once. Every control plane does it; of two
//! at once, one gets the key. The servers go side by side, a few of each team's at once, so one that never answers holds
//! up no other: its key goes all the same, and the team's activity log names the line it may still have. A control plane
//! that is stopped begins on no more of them, and has that log written for each it began on before it leaves: the key is
//! forgotten by then, so no later turn would.
//!
//! All it asks the database it asks in the places the loops share, and it holds none while a server is asked (decision
//! 1288). A server whose key is forgotten has its place before those whose keys are not; and once the control plane is
//! stopped, what is left to write down waits for none.

use std::future::Future;
use std::pin::{Pin, pin};
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Notify;
use tokio::time::{Instant, MissedTickBehavior};
use weft_adapter_postgres::on_one_connection;
use weft_domain::ServerId;
use weft_ports::{Ran, Remote, RemoteError, RemoteShell, ServerStore};

use crate::loops::Stopping;
use crate::shell::Shell;
use crate::side_by_side::each_in_its_turns;
use crate::state::{AppState, Stores};
use crate::team_turns::TeamTurns;

/// How often keys that are due are looked for.
pub const LOOK_EVERY: Duration = Duration::from_secs(30);

/// How many servers of one team Weft signs in to at once, and how many of every team's together.
const EACH_TEAM: usize = 4;
const ALL_TEAMS: usize = 32;

/// How long a turn still begins on a server, from when it knows whose every one of them is: learning that takes longer
/// the more keys are due, and with it counted, a long list would leave no time for any, turn after turn. The rest, whose
/// keys are all still held, are the next turn's.
const STARTS_WITHIN: Duration = Duration::from_secs(20);

/// How long a server still has to answer once the control plane is asked to stop: enough for one that does answer, and
/// little for the control plane's next start to wait.
const LEFT_TO_ANSWER: Duration = Duration::from_secs(3);

/// Looks for keys that are due until the control plane stops, and ends once the turn under way then has.
pub async fn run<S: Stores>(state: AppState<S>, stopping: Stopping) {
    // The connection to a server that does not answer is given up on after 20 seconds, so the next turn still comes on time.
    let mut every = tokio::time::interval(LOOK_EVERY);
    every.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = every.tick() => {}
            () = asked(stopping.clone()) => return,
        }
        turn(&state, &stopping).await;
    }
}

/// One turn: how many keys were given up.
pub async fn turn<S: Stores>(state: &AppState<S>, stopping: &Stopping) -> usize {
    let places = &state.database.loop_places;
    let Some(due) = unless_stopped(stopping, places.ask(state.keys_given_up().due())).await else {
        return 0;
    };
    let due = due.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for SSH keys to give up");
        Vec::new()
    });
    let mut known = Vec::with_capacity(due.len());
    for server in due {
        let Some(team) = unless_stopped(stopping, places.ask(state.servers.team_of(&server))).await else {
            return 0;
        };
        match team {
            Ok(Some(team)) => known.push((server, team)),
            // Its agent's first call is still being answered: it is on the list by the next turn.
            Ok(None) => {}
            Err(error) => left(&server, &error.to_string()),
        }
    }
    let (began, turns) = (Instant::now(), TeamTurns::new(EACH_TEAM, ALL_TEAMS));
    let work = known.into_iter().map(|(server, team)| {
        (turns.of(&team).to_vec(), give_up(state.clone(), server, began, stopping.clone()))
    });
    each_in_its_turns(work).await.into_iter().filter(|gave_up| *gave_up == Some(true)).count()
}

/// Gives `server`'s key up, in a turn that `began` on its servers then: whether there was one to give up.
async fn give_up<S: Stores>(
    state: AppState<S>,
    server: ServerId,
    began: Instant,
    stopping: Stopping,
) -> bool {
    let places = state.database.loop_places.clone();
    let Some(mut place) = unless_stopped(&stopping, places.place_to_begin()).await else {
        return false;
    };
    // Asked only now: it may have waited long for its place.
    if began.elapsed() >= STARTS_WITHIN || *stopping.borrow() {
        return false;
    }
    let crossing = Arc::<Crossing>::default();
    let shell =
        CutShort { shell: state.shell.clone(), stopping: stopping.clone(), crossing: Arc::clone(&crossing) };
    let state = state.with_shell(shell);
    let keys = state.keys_given_up();
    let mut giving = pin!(keys.give_up(&server));
    let gave_up = loop {
        if let Some(gave_up) = on_one_connection(crossing.reached_by(giving.as_mut())).await {
            break gave_up;
        }
        drop(place);
        crossing.on.notify_one();
        if let Some(gave_up) = crossing.reached_by(giving.as_mut()).await {
            break gave_up;
        }
        place = unless_stopped(&stopping, places.place()).await.flatten();
        crossing.on.notify_one();
    };
    gave_up.unwrap_or_else(|error| {
        left(&server, &error.to_string());
        false
    })
}

fn left(server: &ServerId, error: &str) {
    tracing::warn!(%server, error, "an SSH key that is due to be given up is left for the next turn");
}

/// Ends once the control plane is asked to stop, and never where nobody can ask any more.
async fn asked(mut stopping: Stopping) {
    if stopping.wait_for(|stopping| *stopping).await.is_err() {
        std::future::pending::<()>().await;
    }
}

/// What `work` comes to, or `None` once the control plane is asked to stop before.
async fn unless_stopped<T>(stopping: &Stopping, work: impl Future<Output = T>) -> Option<T> {
    tokio::select! {
        biased;
        came_to = work => Some(came_to),
        () = asked(stopping.clone()) => None,
    }
}

/// Where giving a key up goes from the database to the server, and back: its shell says so and waits there, until
/// whoever holds the place has given it back, or has one again.
#[derive(Default)]
struct Crossing {
    reached: Notify,
    on: Notify,
}

impl Crossing {
    /// `giving` up to where it next crosses, or what it came to if it ends before.
    async fn reached_by<T>(&self, giving: Pin<&mut impl Future<Output = T>>) -> Option<T> {
        tokio::select! {
            // First, so that what it reached now is seen now, and it is back in the line for a place the sooner.
            biased;
            came_to = giving => Some(came_to),
            () = self.reached.notified() => None,
        }
    }

    async fn cross(&self) {
        self.reached.notify_one();
        self.on.notified().await;
    }
}

/// A shell whose sessions hold no place, and end soon after the control plane is asked to stop, as ones that failed.
struct CutShort {
    shell: Shell,
    stopping: Stopping,
    crossing: Arc<Crossing>,
}

impl RemoteShell for CutShort {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        self.crossing.cross().await;
        let cut = async {
            asked(self.stopping.clone()).await;
            tokio::time::sleep(LEFT_TO_ANSWER).await;
        };
        let ran = tokio::select! {
            ran = self.shell.run(remote, command, stdin, limit) => ran,
            () = cut => Err(RemoteError::Failed("Weft was stopped before the server had answered".to_owned())),
        };
        self.crossing.cross().await;
        ran
    }
}

#[cfg(test)]
#[path = "ssh_keys_given_up_tests.rs"]
mod tests;
