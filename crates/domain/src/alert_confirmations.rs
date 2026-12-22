//! How often Weft mails an address that has not agreed to it (decision 0100): the one mail someone can have Weft send
//! to anybody. Without a most, naming an address over and over, or removing it and naming it again, fills a stranger's
//! inbox from the operator's own address, until its relay is shut off and no team is mailed anything.

use std::time::Duration;

use crate::time::Timestamp;

/// How long after one confirmation mail a team may have another sent to the same address.
pub const CONFIRMATION_COOLDOWN: Duration = Duration::from_secs(10 * 60);
/// The most confirmations in a day a team has sent to one address: a few tries at a mail that went astray.
pub const CONFIRMATIONS_TO_ONE: usize = 4;
/// The most in a day a team has sent to all: more than it may name (`MOST_ALERT_ADDRESSES`), with some to spare.
pub const CONFIRMATIONS_BY_TEAM: usize = 20;
/// The most in a day one address is sent, whoever names it, past each team's first. A team's first goes out whatever others
/// have sent there: held to a count they share, a few teams could keep another from ever confirming its own address.
pub const CONFIRMATIONS_TO_ADDRESS: usize = 16;
/// How far back confirmations count, and how long they are kept.
pub const CONFIRMATIONS_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// The confirmations sent in the last day that bear on one more, by a team to an address, each list newest last.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ConfirmationsSent {
    /// By the team, to the address.
    pub to_one: Vec<Timestamp>,
    /// By the team, to any address.
    pub by_team: Vec<Timestamp>,
    /// To the address, by any team.
    pub to_address: Vec<Timestamp>,
}

/// When another may be sent, and whose count it waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationWait {
    /// The address's: the team had it mailed already.
    Address(Timestamp),
    /// The team's own, which has had as many addresses mailed as it may.
    Team(Timestamp),
}

impl ConfirmationsSent {
    /// How long to wait for another, where `now` is too soon.
    pub fn too_soon(&self, now: Timestamp) -> Option<ConfirmationWait> {
        let rested = self.to_one.last().map(|last| last.plus(CONFIRMATION_COOLDOWN));
        let under = |sent: &[Timestamp], most: usize| {
            // The one that must leave the day for there to be room: the `most`th from the newest.
            sent.len().checked_sub(most).and_then(|over| sent.get(over)).map(|at| at.plus(CONFIRMATIONS_KEPT))
        };
        let to_address =
            under(&self.to_address, CONFIRMATIONS_TO_ADDRESS).filter(|_| !self.to_one.is_empty());
        let address = rested.max(under(&self.to_one, CONFIRMATIONS_TO_ONE)).max(to_address);
        let team = under(&self.by_team, CONFIRMATIONS_BY_TEAM);
        let next = address.max(team).filter(|next| *next > now)?;
        Some(if team > address { ConfirmationWait::Team(next) } else { ConfirmationWait::Address(next) })
    }
}

#[cfg(test)]
mod tests {
    use ConfirmationWait::{Address, Team};

    use super::*;

    fn at(minutes: u64) -> Timestamp {
        Timestamp::from_millis(1_000_000_000 + minutes * 60_000)
    }

    fn sent(minutes: impl IntoIterator<Item = u64>) -> Vec<Timestamp> {
        minutes.into_iter().map(at).collect()
    }

    const DAY: u64 = 24 * 60;

    #[test]
    fn sends_the_first_at_once_and_the_next_after_a_rest() {
        assert_eq!(ConfirmationsSent::default().too_soon(at(0)), None);
        let one = ConfirmationsSent { to_one: sent([0]), by_team: sent([0]), to_address: sent([0]) };
        assert_eq!(one.too_soon(at(0)), Some(Address(at(10))));
        assert_eq!(one.too_soon(at(9)), Some(Address(at(10))));
        assert_eq!(one.too_soon(at(10)), None);
    }

    #[test]
    fn holds_each_count_until_enough_have_left_the_day() {
        let four = ConfirmationsSent { to_one: sent([0, 20, 40, 60]), ..ConfirmationsSent::default() };
        assert_eq!(four.too_soon(at(100)), Some(Address(at(DAY))));
        let five = ConfirmationsSent { to_one: sent([0, 20, 40, 60, 80]), ..ConfirmationsSent::default() };
        assert_eq!(five.too_soon(at(100)), Some(Address(at(DAY + 20))), "the second oldest must go too");
        let team = ConfirmationsSent { by_team: sent(0..20), ..ConfirmationsSent::default() };
        assert_eq!(team.too_soon(at(100)), Some(Team(at(DAY))));
        let address = ConfirmationsSent { to_one: sent([20]), to_address: sent(5..21), by_team: sent([20]) };
        assert_eq!(address.too_soon(at(100)), Some(Address(at(DAY + 5))));
        let nearly = ConfirmationsSent { by_team: sent(0..19), to_address: sent(0..15), to_one: sent(0..3) };
        assert_eq!(nearly.too_soon(at(100)), None);
    }

    /// Four teams each naming the address as often as they may, every day, would keep its owner's team from confirming it.
    #[test]
    fn a_teams_first_to_an_address_waits_for_no_other_teams() {
        let first = ConfirmationsSent { to_address: sent(0..40), ..ConfirmationsSent::default() };
        assert_eq!(first.too_soon(at(100)), None);
        let team_spent =
            ConfirmationsSent { by_team: sent(0..20), to_address: sent(0..40), to_one: sent([]) };
        assert_eq!(team_spent.too_soon(at(100)), Some(Team(at(DAY))));
    }

    #[test]
    fn leaves_a_team_room_for_every_address_it_may_name_and_other_teams_room_at_one_address() {
        const { assert!(CONFIRMATIONS_BY_TEAM >= 2 * crate::MOST_ALERT_ADDRESSES) };
        const { assert!(CONFIRMATIONS_TO_ADDRESS >= 4 * CONFIRMATIONS_TO_ONE) };
    }
}
