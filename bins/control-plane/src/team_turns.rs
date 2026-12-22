//! Turns at what one team can make this process wait on: a call to a place the team named holds something every team
//! shares (a thread, a socket) for as long as that place likes, and a rate limit counts requests, not what they left
//! running (decision 0184). So each team has a few at once, and all of them together no more than leaves room for the
//! rest of what the process does.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, Weak};

use tokio::sync::Semaphore;
use weft_domain::TeamId;

/// Each team's turns, and every team's together.
#[derive(Debug)]
pub struct TeamTurns {
    each: usize,
    most: usize,
    all: Arc<Semaphore>,
    /// Whether it was said that every team's are taken, since they last were not.
    said: AtomicBool,
    /// The teams with something under way: a team's turns go once nothing holds them.
    teams: Mutex<BTreeMap<TeamId, Weak<Semaphore>>>,
}

impl TeamTurns {
    pub fn new(each: usize, all: usize) -> Self {
        Self {
            each,
            most: all,
            all: Arc::new(Semaphore::new(all)),
            said: AtomicBool::new(false),
            teams: Mutex::default(),
        }
    }

    /// What a call for `team` takes one of each of, in this order: its own team's first, so a team waiting on its own
    /// holds none of everyone's.
    pub fn of(&self, team: &TeamId) -> [Arc<Semaphore>; 2] {
        if self.all.available_permits() > self.most / 2 {
            self.said.store(false, Ordering::Relaxed);
        }
        let mut teams = self.teams.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(turns) = teams.get(team).and_then(Weak::upgrade) {
            return [turns, Arc::clone(&self.all)];
        }
        teams.retain(|_, turns| turns.strong_count() > 0);
        let turns = Arc::new(Semaphore::new(self.each));
        teams.insert(team.clone(), Arc::downgrade(&turns));
        [turns, Arc::clone(&self.all)]
    }

    /// Whether a call that found every team's turns taken is the first to, for the operator to be told once: each call
    /// that finds none would say it, hundreds a minute. It is said again once they have run out again, after half of
    /// them were free: around the last one they run out many times a second.
    pub fn first_to_find_none(&self) -> bool {
        !self.said.swap(true, Ordering::Relaxed)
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
    fn says_that_every_teams_turns_are_taken_once_until_half_are_free_again() {
        let turns = TeamTurns::new(4, 4);
        let [_acme, all] = turns.of(&team("team_acme"));
        let (three, one) = (all.try_acquire_many(3).unwrap(), all.try_acquire().unwrap());
        assert_eq!([turns.first_to_find_none(), turns.first_to_find_none()], [true, false]);
        drop(one);
        let _globex = turns.of(&team("team_globex"));
        assert!(!turns.first_to_find_none(), "one that came free is still running out");
        drop(three);
        let _globex = turns.of(&team("team_globex"));
        assert!(turns.first_to_find_none());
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
