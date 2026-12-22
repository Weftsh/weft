//! Turns at what one team can make this process wait on: a call to a place the team named holds something every team
//! shares (a thread, a socket) for as long as that place likes, and a rate limit counts requests, not what they left
//! running (decision 0184). So each team has a few at once, and all of them together no more than leaves room for the
//! rest of what the process does.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::Semaphore;
use weft_domain::TeamId;

/// Each team's turns, and every team's together.
#[derive(Debug)]
pub struct TeamTurns {
    each: usize,
    all: Arc<Semaphore>,
    /// The teams with something under way: a team's turns go once nothing holds them.
    teams: Mutex<BTreeMap<TeamId, Weak<Semaphore>>>,
}

impl TeamTurns {
    pub fn new(each: usize, all: usize) -> Self {
        Self { each, all: Arc::new(Semaphore::new(all)), teams: Mutex::default() }
    }

    /// What a call for `team` takes one of each of, in this order: its own team's first, so a team waiting on its own
    /// holds none of everyone's.
    pub fn of(&self, team: &TeamId) -> [Arc<Semaphore>; 2] {
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(turns) = teams.get(team).and_then(Weak::upgrade) {
            return [turns, Arc::clone(&self.all)];
        }
        teams.retain(|_, turns| turns.strong_count() > 0);
        let turns = Arc::new(Semaphore::new(self.each));
        teams.insert(team.clone(), Arc::downgrade(&turns));
        [turns, Arc::clone(&self.all)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn team(id: &str) -> TeamId {
        TeamId::parse(id).unwrap()
    }

    #[test]
    fn a_team_out_of_turns_leaves_every_other_teams() {
        let turns = TeamTurns::new(2, 10);
        let [acme, _all] = turns.of(&team("team_acme"));
        let _held = (acme.try_acquire().unwrap(), acme.try_acquire().unwrap());
        assert!(
            turns.of(&team("team_acme"))[0].try_acquire().is_err(),
            "the same turns, however often it asks"
        );
        assert!(turns.of(&team("team_globex"))[0].try_acquire().is_ok());
    }

    #[test]
    fn forgets_a_team_with_nothing_under_way() {
        let turns = TeamTurns::new(2, 10);
        for n in 0..100 {
            let _gone = turns.of(&team(&format!("team_{n}")));
        }
        assert!(turns.teams.lock().unwrap().len() <= 1);
    }
}
