//! The limit a pool is held against, which is no number to say to anybody (issue #1857).

/// How many servers a pool may count: its account's limit is on the servers Weft made, and the pool has the team's own as
/// well, and not those that Weft made and that have gone quiet. What a person is told is the account's limit
/// (`CloudAccount::at_limit`), so this has no `Display`: a sentence with it in it does not compile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PoolLimit(u32);

impl PoolLimit {
    /// Of a pool in an account Weft may make `max_servers` in: `theirs` of its servers are not Weft's, and `gone_quiet` that
    /// Weft made are not in it.
    pub fn of(max_servers: u32, theirs: usize, gone_quiet: usize) -> Self {
        let limit = (max_servers as usize).saturating_add(theirs).saturating_sub(gone_quiet);
        Self(u32::try_from(limit).unwrap_or(u32::MAX))
    }

    /// Whether a pool of `servers` has no room for one more.
    pub(crate) const fn is_reached_by(self, servers: u32) -> bool {
        servers >= self.0
    }
}

#[cfg(test)]
mod tests {
    use std::fmt::Display;

    use super::*;

    trait NotSaid<Which> {
        fn holds() {}
    }
    impl<T> NotSaid<()> for T {}
    impl<T: Display> NotSaid<u8> for T {}

    /// The line that named two limits was `format!("; at the limit of {} servers", pool.max_servers)`. Were this given a
    /// `Display`, both of the above would be for it, and this would not compile.
    #[test]
    fn cannot_be_written_into_a_sentence() {
        <PoolLimit as NotSaid<_>>::holds();
    }

    #[test]
    fn counts_the_teams_own_servers_and_not_those_gone_quiet() {
        let reached = |limit: PoolLimit| (0..9).find(|servers| limit.is_reached_by(*servers));
        assert_eq!(reached(PoolLimit::of(2, 0, 0)), Some(2));
        assert_eq!(reached(PoolLimit::of(2, 3, 1)), Some(4));
        assert_eq!(reached(PoolLimit::of(1, 0, 2)), Some(0));
        assert!(!PoolLimit::of(u32::MAX, 1, 0).is_reached_by(u32::MAX - 1));
    }
}
