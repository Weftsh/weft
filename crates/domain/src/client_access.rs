//! What an MCP client a member let in may do (decision 0241): all that they can, or read alone, in every project of
//! their team or in those they chose.

use std::collections::BTreeSet;

use crate::ids::ProjectId;

/// The most projects a person holds a client to by name: they ride in the code their browser takes back to it, in an
/// address other people's servers cut when it is long. Beyond that, it reads every project or is let in by an agent
/// token.
pub const MOST_CHOSEN: usize = 20;

/// What a client was let do for the member who let it in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientAccess {
    /// Everything the member can do.
    Full,
    /// The reads `weft_contracts::read_only` names, and nothing else, of these projects.
    Read(Readable),
}

/// Which of the team's projects a client that only reads may read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Readable {
    /// Every one, and those made later.
    Every,
    /// These alone. Each by its id, never its name: a project made with the name of one since deleted is another.
    These(BTreeSet<ProjectId>),
}

impl Readable {
    /// These projects alone: at least one, and no more than a person may choose.
    #[must_use]
    pub fn these(chosen: BTreeSet<ProjectId>) -> Option<Self> {
        (1..=MOST_CHOSEN).contains(&chosen.len()).then_some(Self::These(chosen))
    }

    #[must_use]
    pub fn reaches(&self, project: &ProjectId) -> bool {
        match self {
            Self::Every => true,
            Self::These(chosen) => chosen.contains(project),
        }
    }
}

/// The MCP client a member's token was given to, and what it was let do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientGrant {
    /// What the client called itself as it registered: its own claim, so it is only ever shown quoted.
    pub name: String,
    pub access: ClientAccess,
}

impl ClientAccess {
    /// OAuth's word for it, which a client's token is answered with (RFC 6749, section 5.1).
    #[must_use]
    pub const fn oauth_scope(&self) -> &'static str {
        match self {
            Self::Full => FULL_SCOPE,
            Self::Read(_) => READ_SCOPE,
        }
    }
}

/// What a client asks for, and is told it was given, when it may do all that its member can.
pub const FULL_SCOPE: &str = "team";
/// And when it may only read.
pub const READ_SCOPE: &str = "read";

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(count: usize) -> BTreeSet<ProjectId> {
        (0..count).map(|n| ProjectId::parse(&format!("prj_{n}")).unwrap()).collect()
    }

    #[test]
    fn a_client_held_to_some_projects_reaches_those_alone() {
        let shop = ProjectId::parse("prj_1").unwrap();
        let blog = ProjectId::parse("prj_2").unwrap();
        let held = Readable::these(BTreeSet::from([shop.clone()])).unwrap();
        assert!(held.reaches(&shop) && !held.reaches(&blog));
        assert!(Readable::Every.reaches(&blog));
    }

    #[test]
    fn some_projects_are_at_least_one_and_no_more_than_an_address_holds() {
        assert_eq!(Readable::these(ids(0)), None, "none chosen is not every one");
        assert!(Readable::these(ids(MOST_CHOSEN)).is_some());
        assert_eq!(Readable::these(ids(MOST_CHOSEN + 1)), None);
    }
}
