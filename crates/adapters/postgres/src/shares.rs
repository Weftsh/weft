//! How the connections to the database are shared (decision 0244). One number covers every connection the control plane
//! opens: a database, or the pooler in front of it, allows so many, and what wants one more waits for it or is refused.
//! So there is one pool. Teams' locks, held while another service is asked, may take only their share of it, and what
//! they leave is the stores', which their holders ask meanwhile. Of that, what agents repeat, their claims and reports, has
//! a share too: nobody waits at a screen for one, and somebody does for nearly all else.

/// What each use may take of the connections. The stores take whatever no lock holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shares {
    all: u32,
    locks: u32,
    deploy_locks: u32,
    claims: u32,
    kept: u32,
}

impl Shares {
    /// The fewest that can be shared: one listens for changes for as long as the control plane runs, one answers
    /// whatever else is held, two are for teams' locks, so that a look at an edge never takes the last, and one is for
    /// deploys to go live under.
    pub const FEWEST: u32 = 5;
    /// The most teams' locks held at once, however many connections there are.
    const MOST_LOCKS: u32 = 16;
    /// The most locks held at once for a deploy to go live under. Their holders ask Postgres alone and are done in
    /// milliseconds, so a few are enough.
    const MOST_DEPLOY_LOCKS: u32 = 4;
    /// The most kept open while nobody asks: the one that listens, and three for the first visitor's page.
    const MOST_KEPT: u32 = 4;

    /// `all` connections shared, or none where they are fewer than [`FEWEST`](Self::FEWEST).
    #[must_use]
    pub fn of(all: u32) -> Option<Self> {
        if all < Self::FEWEST {
            return None;
        }
        let deploy_locks = (all / 7).clamp(1, Self::MOST_DEPLOY_LOCKS);
        let locks = (all.saturating_sub(deploy_locks) / 2).clamp(2, Self::MOST_LOCKS);
        // Two in five, and of the fewest there may be one alone: one listens, two are the loops', and one is a page's.
        let claims = (all.saturating_mul(2) / 5).min(all.saturating_sub(4));
        let kept = all.saturating_sub(locks).saturating_sub(deploy_locks).min(Self::MOST_KEPT);
        Some(Self { all, locks, deploy_locks, claims, kept })
    }

    /// Every connection there may be.
    #[must_use]
    pub fn all(self) -> u32 {
        self.all
    }

    /// How many teams' locks may be held at once while another service is asked.
    #[must_use]
    pub fn locks(self) -> u32 {
        self.locks
    }

    /// How many may be held for a deploy to go live under, beside those.
    #[must_use]
    pub fn deploy_locks(self) -> u32 {
        self.deploy_locks
    }

    /// How many agents' claims may have at once, and what else a server repeats with them, all of them together
    /// (`in_places`, decisions 1412 and 1416).
    #[must_use]
    pub fn claims(self) -> u32 {
        self.claims
    }

    /// How many stay open while nobody asks: of those no lock may take, so keeping them takes none from the locks.
    #[must_use]
    pub fn kept(self) -> u32 {
        self.kept
    }

    /// The same, with every connection opened at the start and kept: for a test that counts what a call costs, which one
    /// opened meanwhile would add to.
    #[must_use]
    pub fn all_kept(self) -> Self {
        Self { kept: self.all, ..self }
    }
}

/// Ten connections, which is what a control plane opens unless told otherwise.
impl Default for Shares {
    fn default() -> Self {
        Self { all: 10, locks: 4, deploy_locks: 1, claims: 4, kept: Self::MOST_KEPT }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_leaves_the_stores_one_connection_beside_the_one_that_listens() {
        assert_eq!(Shares::of(Shares::FEWEST - 1), None);
        for all in Shares::FEWEST..200 {
            let shares = Shares::of(all).unwrap();
            assert!(shares.locks() >= 2 && shares.deploy_locks() >= 1, "{shares:?}");
            assert!(shares.locks() + shares.deploy_locks() + 2 <= all, "{shares:?}");
            assert!(shares.kept() >= 2, "{shares:?}");
            assert!(shares.locks() + shares.deploy_locks() + shares.kept() <= all, "{shares:?}");
        }
    }

    /// The numbers of decision 0244.
    #[test]
    fn claims_have_two_in_five() {
        let claims = |all| Shares::of(all).unwrap().claims();
        assert_eq!([5, 10, 30, 40].map(claims), [1, 4, 12, 16]);
    }

    #[test]
    fn ten_are_shared_unless_told_otherwise() {
        assert_eq!(Shares::of(10), Some(Shares::default()));
        let six = Shares::of(6).unwrap();
        assert_eq!((six.locks(), six.deploy_locks()), (2, 1));
        let many = Shares::of(100).unwrap();
        assert_eq!((many.locks(), many.deploy_locks()), (16, 4));
    }
}
