//! An address a provider is asked to make for a team's edge (decision 0086, `specs/tla/EdgeAsked.tla`): kept from before
//! it is asked until an edge holds the address or the provider no longer has it, since it is billed until then, whatever
//! became of the answer, the control plane or whoever asked.

use core::net::IpAddr;
use std::fmt::Display;
use std::time::Duration;

use crate::cloud::{CloudAccount, CloudKind};
use crate::edge::EdgeRecord;
use crate::ids::TeamId;
use crate::server_phase::RESERVATION_SETTLES;
use crate::time::Timestamp;

/// How long an edge may take to be recorded with its address once the provider was asked for it: two provider calls of
/// half a minute each, and a write.
const RECORDED_WITHIN: Duration = Duration::from_secs(2 * 60);

/// One address asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeAsked {
    pub team: TeamId,
    pub cloud: CloudKind,
    /// What the provider was told to name it, this time alone.
    pub label: String,
    /// When it was asked for; of one marked `Giving::Left`, when it was marked.
    pub at: Timestamp,
    /// The addresses the account held before, by the provider's ids for them, where the provider names none.
    pub before: Vec<String>,
    /// The provider's id for the address and the address, once it answered.
    pub made: Option<(String, IpAddr)>,
    /// The team was told that it is still there.
    pub told: bool,
    pub giving: Giving,
}

/// What is kept of Weft giving the address back, from before the provider is asked to take it: once it is gone, nothing
/// else says whose doing that was.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Giving {
    /// Nobody asked for it to be taken back.
    #[default]
    No,
    /// The provider is about to be asked, or was, and its answer is not known.
    Asked,
    /// The account was left, or is about to be: to another account's token the address is not there, which says nothing.
    /// Written before the account is left, it is no proof that it was (`EdgeAsked::read_beside`).
    Left,
    /// The provider answered that it is gone, and the team is still to be told.
    Given,
}

impl Giving {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::No => "no",
            Self::Asked => "asked",
            Self::Left => "left",
            Self::Given => "given",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        [Self::No, Self::Asked, Self::Left, Self::Given].into_iter().find(|giving| giving.as_str() == text)
    }

    /// Whether the provider may still be asked about the address, with the token Weft holds.
    pub const fn looks_on(self) -> bool {
        matches!(self, Self::No | Self::Asked)
    }
}

/// What an address the account holds is to what was asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// The one that was made.
    ThatOne,
    /// Made since, by Weft or by a person: the provider names none, so nothing tells which.
    Perhaps,
    Another,
}

impl EdgeAsked {
    /// What is about to be asked of `cloud`, whose account holds the addresses `before`.
    pub const fn before_asking(
        team: TeamId,
        cloud: CloudKind,
        label: String,
        at: Timestamp,
        before: Vec<String>,
    ) -> Self {
        Self { team, cloud, label, at, before, made: None, told: false, giving: Giving::No }
    }

    /// Whether `edge` holds the address, which is then its own to give back. An id is one provider's alone.
    pub fn held_by(&self, edge: Option<&EdgeRecord>) -> bool {
        self.made.as_ref().zip(edge).is_some_and(|((id, _), e)| (self.cloud, id) == (e.cloud, &e.address_id))
    }

    /// As it is to be read while `account` is the one connected at that provider. One connected before the address was
    /// marked `Left` is the one it was asked of, since connecting again makes `created_at` anew: the leaving that marked
    /// it got no further, and Weft still holds the token that gives the address back. So what is read here is written
    /// back before the same account is connected again.
    pub fn read_beside(self, account: Option<&CloudAccount>) -> Self {
        let never_left = account.is_some_and(|account| account.created_at < self.at);
        match self.giving {
            Giving::Left if never_left => Self { giving: Giving::Asked, ..self },
            _ => self,
        }
    }

    /// Whether `account`, the one connected at that provider now, may be another than the one it was asked of. Without the
    /// provider's id for the address nothing tells: the account was connected since, or a leaving that got no further
    /// marked the address with a time of its own (`read_beside`). That such an account shows no address named so is no
    /// proof that none was made.
    pub fn maybe_elsewhere(&self, account: &CloudAccount) -> bool {
        self.made.is_none() && (self.giving == Giving::Asked || account.created_at > self.at)
    }

    /// How long until what became of it can be read: a call whose answer was lost may act for a while yet, and an edge
    /// may still be being recorded with an address whose answer came.
    pub fn settles_in(&self, now: Timestamp) -> Duration {
        let wait = if self.made.is_some() { RECORDED_WITHIN } else { RESERVATION_SETTLES };
        wait.saturating_sub(now.since(self.at))
    }

    /// Whether the team is told that it is still there: not of a provider that is only out of reach for a moment.
    pub fn overdue(&self, now: Timestamp) -> bool {
        now.since(self.at) >= RESERVATION_SETTLES
    }

    /// What the address `id`, which the provider names `label` and routes to a server or not (`routed`), is to this.
    pub fn is(&self, id: &str, label: Option<&str>, routed: bool) -> Held {
        match label {
            Some(label) if label == self.label => Held::ThatOne,
            None if !routed && !self.before.iter().any(|before| before == id) => Held::Perhaps,
            _ => Held::Another,
        }
    }

    /// What Weft does about an address whose answer was lost.
    pub fn looked_for(&self) -> String {
        if self.cloud.names_addresses() {
            return format!("in ten minutes Weft looks for one named {}, and gives it back", self.label);
        }
        let cloud = self.cloud.as_str();
        format!("{cloud} names none, so in ten minutes Weft tells your team which address may be it")
    }

    /// The activity log's words for `address` given back, asked for an edge that did not come on.
    pub fn given_back(&self, address: IpAddr) -> (String, String) {
        let cloud = self.cloud.as_str();
        (
            format!("gave {address} back to {cloud}"),
            "it was made for an edge that did not come on, and was billed until now".to_owned(),
        )
    }

    /// The words for an address the provider will not take back, or will not say whether it holds, answering `said`, and
    /// which Weft goes on looking for (`looks_on`) or not, its account being disconnected.
    pub fn still_there(&self, said: &dyn Display, looks_on: bool) -> (String, String) {
        let cloud = self.cloud.as_str();
        let next = match (looks_on, self.nameless()) {
            (true, None) => {
                format!(
                    "Weft tries again every half minute; if it cannot, delete the address in {cloud}'s console"
                )
            }
            (true, Some(one)) => {
                format!(
                    "Weft tries again every half minute; if it cannot, look in {cloud}'s console for {one}"
                )
            }
            (false, None) => format!(
                "Weft holds that account's token no more: if the address is there, delete it in {cloud}'s console"
            ),
            (false, Some(one)) => {
                format!("Weft holds that account's token no more: look in {cloud}'s console for {one}")
            }
        };
        (self.left_over(), format!("{cloud} bills it until it is given back, and says: {said}. {next}"))
    }

    /// The words for an address that may be in another account than the one Weft looked in (`maybe_elsewhere`), where any
    /// of `seen` may be it.
    pub fn elsewhere(&self, seen: &[IpAddr]) -> (String, String) {
        let cloud = self.cloud.as_str();
        let found = if seen.is_empty() {
            "Weft finds no such address in the account it looked in".to_owned()
        } else {
            format!("{cloud} names none, and in the account Weft looked in {} may be it", any_of(seen))
        };
        let look = self.nameless().map_or_else(
            || format!("look for it in both, and delete it in {cloud}'s console"),
            |one| format!("look in both, in {cloud}'s console, for {one}"),
        );
        (
            self.left_over(),
            format!(
                "{cloud} did not answer when Weft asked for it, and bills it if it was made. {found}, but that may be \
                 another account than the one Weft asked: {look}"
            ),
        )
    }

    /// What may be left over, by its address or its name: a name only where the provider keeps one to look for.
    fn left_over(&self) -> String {
        let cloud = self.cloud.as_str();
        if let Some((_, address)) = &self.made {
            return format!("{cloud} still holds {address}, made for an edge that did not come on");
        }
        let may = format!("{cloud} may hold an address Weft asked for and does not use");
        if self.nameless().is_some() { may } else { format!("{may}, named {}", self.label) }
    }

    /// What a person is to look for, and do with it, where neither an address nor a name says which it is.
    fn nameless(&self) -> Option<&'static str> {
        (self.made.is_none() && !self.cloud.names_addresses())
            .then_some("a Reserved IP attached to no server, and delete it if it is not yours")
    }

    /// The words for `addresses` made in the account since Weft asked for one, any of which may be it.
    pub fn perhaps(&self, addresses: &[IpAddr]) -> (String, String) {
        let cloud = self.cloud.as_str();
        (
            format!(
                "{cloud} may have made an address for an edge that did not come on: {}",
                any_of(addresses)
            ),
            format!(
                "{cloud} did not answer when Weft asked for one, and names none, so Weft cannot tell. It bills an \
                 address no server has: delete it in {cloud}'s console if it is not yours"
            ),
        )
    }
}

fn any_of(addresses: &[IpAddr]) -> String {
    let named: Vec<String> = addresses.iter().map(ToString::to_string).collect();
    named.join(" or ")
}

impl CloudKind {
    /// Whether the provider keeps the name an address is given: DigitalOcean names no Reserved IP.
    pub const fn names_addresses(self) -> bool {
        !matches!(self, Self::DigitalOcean)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked() -> EdgeAsked {
        EdgeAsked {
            team: TeamId::first(),
            cloud: CloudKind::DigitalOcean,
            label: "weft-edge-a".to_owned(),
            at: Timestamp::from_millis(1_000),
            before: vec!["203.0.113.1".to_owned()],
            made: None,
            told: false,
            giving: Giving::No,
        }
    }

    /// A name says which address was made; without one, only an address that was not there before and that no server has
    /// may be it, and may as well be a person's.
    #[test]
    fn knows_the_address_it_asked_for_by_its_name_alone() {
        let asked = asked();
        assert_eq!(asked.is("7", Some("weft-edge-a"), false), Held::ThatOne);
        assert_eq!(
            asked.is("7", Some("weft-edge-a"), true),
            Held::ThatOne,
            "routed before the edge was refused"
        );
        assert_eq!(asked.is("7", Some("weft-edge-b"), false), Held::Another, "asked for another time");
        assert_eq!(asked.is("7", Some(""), false), Held::Another);
        assert_eq!(asked.is("203.0.113.1", None, false), Held::Another, "it was there before");
        assert_eq!(asked.is("203.0.113.2", None, true), Held::Another, "a person's server answers at it");
        assert_eq!(asked.is("203.0.113.2", None, false), Held::Perhaps);
    }

    #[test]
    fn waits_until_a_call_given_up_can_act_no_more() {
        let asked = asked();
        assert_eq!(asked.settles_in(asked.at), RESERVATION_SETTLES);
        assert!(asked.settles_in(asked.at.plus(RESERVATION_SETTLES)).is_zero());
        let made = EdgeAsked { made: Some(("7".to_owned(), "203.0.113.7".parse().unwrap())), ..asked };
        assert_eq!(made.settles_in(made.at), RECORDED_WITHIN, "its edge may be being recorded");
        assert!(
            !made.overdue(made.at.plus(RECORDED_WITHIN)) && made.overdue(made.at.plus(RESERVATION_SETTLES))
        );
    }

    /// A person was sent to look for a name that DigitalOcean keeps on no address.
    #[test]
    fn sends_nobody_to_look_for_a_name_that_no_address_has() {
        let seen: Vec<IpAddr> = vec!["203.0.113.2".parse().unwrap(), "203.0.113.3".parse().unwrap()];
        for cloud in CloudKind::ALL {
            let asked = EdgeAsked { cloud, ..asked() };
            let kind = cloud.as_str();
            let may = format!("{kind} may hold an address Weft asked for and does not use");
            let bills = format!("{kind} bills it until it is given back, and says: nothing");
            let tries = "Weft tries again every half minute; if it cannot";
            let left = "Weft holds that account's token no more";
            let lost = format!("{kind} did not answer when Weft asked for it, and bills it if it was made");
            let none = "Weft finds no such address in the account it looked in";
            let some = format!(
                "{kind} names none, and in the account Weft looked in 203.0.113.2 or 203.0.113.3 may be it"
            );
            let other = "but that may be another account than the one Weft asked";
            let (title, [on, off, two]) = if cloud.names_addresses() {
                (
                    format!("{may}, named weft-edge-a"),
                    [
                        format!("{tries}, delete the address in {kind}'s console"),
                        format!("{left}: if the address is there, delete it in {kind}'s console"),
                        format!("look for it in both, and delete it in {kind}'s console"),
                    ],
                )
            } else {
                let look = "for a Reserved IP attached to no server, and delete it if it is not yours";
                (
                    may,
                    [
                        format!("{tries}, look in {kind}'s console {look}"),
                        format!("{left}: look in {kind}'s console {look}"),
                        format!("look in both, in {kind}'s console, {look}"),
                    ],
                )
            };
            for (said, text) in [
                (asked.still_there(&"nothing", true), format!("{bills}. {on}")),
                (asked.still_there(&"nothing", false), format!("{bills}. {off}")),
                (asked.elsewhere(&[]), format!("{lost}. {none}, {other}: {two}")),
                (asked.elsewhere(&seen), format!("{lost}. {some}, {other}: {two}")),
            ] {
                assert_eq!(said, (title.clone(), text));
            }
        }
    }
}
