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
/// The most in a day one address is sent, whoever names it. More than several teams may send it together, so that no
/// one team can use up what another needs to confirm an address of its own.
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

impl ConfirmationsSent {
    /// When another may be sent, where `now` is too soon.
    pub fn too_soon(&self, now: Timestamp) -> Option<Timestamp> {
        let rested = self.to_one.last().map(|last| last.plus(CONFIRMATION_COOLDOWN));
        let under = |sent: &[Timestamp], most: usize| {
            // The one that must leave the day for there to be room: the `most`th from the newest.
            sent.len().checked_sub(most).and_then(|over| sent.get(over)).map(|at| at.plus(CONFIRMATIONS_KEPT))
        };
        [
            rested,
            under(&self.to_one, CONFIRMATIONS_TO_ONE),
            under(&self.by_team, CONFIRMATIONS_BY_TEAM),
            under(&self.to_address, CONFIRMATIONS_TO_ADDRESS),
        ]
        .into_iter()
        .flatten()
        .max()
        .filter(|next| *next > now)
    }
}

#[cfg(test)]
mod tests {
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
        assert_eq!(one.too_soon(at(0)), Some(at(10)));
        assert_eq!(one.too_soon(at(9)), Some(at(10)));
        assert_eq!(one.too_soon(at(10)), None);
    }

    #[test]
    fn holds_each_count_until_enough_have_left_the_day() {
        let four = ConfirmationsSent { to_one: sent([0, 20, 40, 60]), ..ConfirmationsSent::default() };
        assert_eq!(four.too_soon(at(100)), Some(at(DAY)));
        let five = ConfirmationsSent { to_one: sent([0, 20, 40, 60, 80]), ..ConfirmationsSent::default() };
        assert_eq!(five.too_soon(at(100)), Some(at(DAY + 20)), "the second oldest must go too");
        let team = ConfirmationsSent { by_team: sent(0..20), ..ConfirmationsSent::default() };
        assert_eq!(team.too_soon(at(100)), Some(at(DAY)));
        let address = ConfirmationsSent { to_address: sent(5..21), ..ConfirmationsSent::default() };
        assert_eq!(address.too_soon(at(100)), Some(at(DAY + 5)));
        let nearly = ConfirmationsSent { by_team: sent(0..19), to_address: sent(0..15), to_one: sent(0..3) };
        assert_eq!(nearly.too_soon(at(100)), None);
    }

    #[test]
    fn leaves_a_team_room_for_every_address_it_may_name_and_other_teams_room_at_one_address() {
        const { assert!(CONFIRMATIONS_BY_TEAM >= 2 * crate::MOST_ALERT_ADDRESSES) };
        const { assert!(CONFIRMATIONS_TO_ADDRESS >= 4 * CONFIRMATIONS_TO_ONE) };
    }
}
