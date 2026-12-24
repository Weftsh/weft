//! Weft's own SSH keys given up by themselves (decision 0251; `Turn` in `specs/tla/SshKeyGivenUp.tla`): every half
//! minute, each server's key that is due, since its agent has called in after the install and nobody said to keep it, is
//! forgotten in one step of the store, and its line then taken off the server, once. Every control plane does it; of two
//! at once, one gets the key. The servers go side by side, a few of each team's at once, so one that never answers holds
//! up no other: its key goes all the same, and the team's activity log names the line it may still have. A control plane
//! that is stopped begins on no more of them, and has that log written for each it began on before it leaves: the key is
//! forgotten by then, so no later turn would.

use std::time::{Duration, Instant};

use tokio::time::MissedTickBehavior;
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

/// How long into a turn it still begins on a server. The rest, whose keys are all still held, are the next turn's.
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
    let due = state.keys_given_up().due().await.unwrap_or_else(|error| {
        tracing::error!(%error, "could not look for SSH keys to give up");
        Vec::new()
    });
    let (began, turns) = (Instant::now(), TeamTurns::new(EACH_TEAM, ALL_TEAMS));
    let mut work = Vec::with_capacity(due.len());
    for server in due {
        match state.servers.team_of(&server).await {
            Ok(Some(team)) => {
                let one = give_up(state.clone(), server, began, stopping.clone());
                work.push((turns.of(&team).to_vec(), one));
            }
            // Its agent's first call is still being answered: it is on the list by the next turn.
            Ok(None) => {}
            Err(error) => left(&server, &error.to_string()),
        }
    }
    each_in_its_turns(work).await.into_iter().filter(|gave_up| *gave_up == Some(true)).count()
}

/// Gives `server`'s key up, in a turn that `began` then: whether there was one to give up.
async fn give_up<S: Stores>(
    state: AppState<S>,
    server: ServerId,
    began: Instant,
    stopping: Stopping,
) -> bool {
    if began.elapsed() >= STARTS_WITHIN || *stopping.borrow() {
        return false;
    }
    let shell = CutShort { shell: state.shell.clone(), stopping };
    let state = state.with_shell(shell);
    state.keys_given_up().give_up(&server).await.unwrap_or_else(|error| {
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

/// A shell whose sessions end soon after the control plane is asked to stop, as ones that failed.
struct CutShort {
    shell: Shell,
    stopping: Stopping,
}

impl RemoteShell for CutShort {
    async fn run(
        &self,
        remote: &Remote<'_>,
        command: &str,
        stdin: &[u8],
        limit: Duration,
    ) -> Result<Ran, RemoteError> {
        let cut = async {
            asked(self.stopping.clone()).await;
            tokio::time::sleep(LEFT_TO_ANSWER).await;
        };
        tokio::select! {
            ran = self.shell.run(remote, command, stdin, limit) => ran,
            () = cut => Err(RemoteError::Failed("Weft was stopped before the server had answered".to_owned())),
        }
    }
}

#[cfg(test)]
#[path = "ssh_keys_given_up_tests.rs"]
mod tests;
