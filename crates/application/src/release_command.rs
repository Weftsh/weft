//! Whether a build runs its deploy's release command (migrations, say): once for each deployment, where it is first
//! built. A second run is a deploy nobody asked for: an older deployment's migrations against what a newer one left, or
//! a command that refuses to run twice and so keeps the app from starting on the server it moves to.

/// Whether a build runs its deploy's release command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReleaseCommand {
    /// The deployment's first build: the command runs, and the build fails if it does.
    First,
    /// It ran where the deployment was first built, and this is the same deployment built again.
    AlreadyRan,
}

impl ReleaseCommand {
    /// Of a build that is one of these `again`s: a rebuild on a server that lacks it (decision 0036), a deploy a build
    /// server built ahead whose build could not be taken from the bucket (decision 0094), or a production spread from
    /// its home (decision 0178). None of them: the deployment's first build.
    pub const fn of(rebuilt: bool, built_ahead: bool, spread: bool) -> Self {
        if rebuilt || built_ahead || spread { Self::AlreadyRan } else { Self::First }
    }

    pub(crate) const fn runs(self) -> bool {
        matches!(self, Self::First)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_once_where_a_deployment_is_first_built_and_never_where_it_is_built_again() {
        for (rebuilt, built_ahead, spread) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
            let first = !(rebuilt || built_ahead || spread);
            assert_eq!(
                ReleaseCommand::of(rebuilt, built_ahead, spread).runs(),
                first,
                "{rebuilt} {built_ahead} {spread}"
            );
        }
    }
}
