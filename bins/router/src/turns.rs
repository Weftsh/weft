//! Whose turn it is, for each host an edge server passes on to several servers (decision 0178): a production spread
//! across its team's servers takes the edge's visitors on each of them in turn, a connection (or a plain request) at a
//! time, each host counting its own turns so that two hosts asked one after the other never split them between them.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};

/// The most hosts whose turns are kept: past it they all start again, which costs one round's order and nothing else.
const MOST_HOSTS: usize = 4096;

/// Each host's next turn.
#[derive(Debug, Default)]
pub(crate) struct Turns(Mutex<HashMap<String, usize>>);

impl Turns {
    /// The turn `host` is at among `of` choices, from the first: 0, 1, up to `of - 1`, then 0 again.
    pub(crate) fn next(&self, host: &str, of: usize) -> usize {
        if of < 2 {
            return 0;
        }
        let mut turns = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if turns.len() >= MOST_HOSTS && !turns.contains_key(host) {
            turns.clear();
        }
        let turn = turns.entry(host.to_owned()).or_default();
        let now = *turn % of;
        *turn = now.saturating_add(1);
        now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_host_goes_round_its_choices_in_turn() {
        let turns = Turns::default();
        let shop: Vec<usize> = (0..5).map(|_| turns.next("shop.weft.test", 3)).collect();
        assert_eq!(shop, [0, 1, 2, 0, 1]);
    }

    #[test]
    fn two_hosts_asked_one_after_the_other_each_go_round_their_own() {
        let turns = Turns::default();
        let asked: Vec<(usize, usize)> =
            (0..3).map(|_| (turns.next("a.weft.test", 2), turns.next("b.weft.test", 2))).collect();
        assert_eq!(asked, [(0, 0), (1, 1), (0, 0)]);
    }

    #[test]
    fn one_choice_is_always_the_first() {
        let turns = Turns::default();
        assert_eq!((turns.next("a.weft.test", 1), turns.next("a.weft.test", 0)), (0, 0));
    }

    #[test]
    fn a_choice_that_shrinks_starts_from_within_it() {
        let turns = Turns::default();
        let _ = (turns.next("a.weft.test", 3), turns.next("a.weft.test", 3));
        assert_eq!(turns.next("a.weft.test", 2), 0, "turn 2 of 3 read among 2");
    }

    #[test]
    fn too_many_hosts_start_again_rather_than_grow_without_end() {
        let turns = Turns::default();
        for host in 0..MOST_HOSTS {
            let _ = turns.next(&format!("{host}.weft.test"), 2);
        }
        let _ = turns.next("0.weft.test", 2);
        let _ = turns.next("new.weft.test", 2);
        assert_eq!(turns.next("0.weft.test", 2), 0, "forgotten with the rest");
    }
}
