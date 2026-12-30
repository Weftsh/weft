//! The code an MCP client exchanges for its token (decision 0161): everything it was issued for, sealed into the code.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{Authorization, CODE_SECONDS};
use crate::client_access::{ClientAccess, Readable};
use crate::github::GitHubAccount;
use crate::ids::ProjectId;
use crate::time::Timestamp;

/// What a code was issued for, sealed into the code itself; `nonce` makes it the code it is, used once.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IssuedCode {
    pub client: String,
    pub redirect: String,
    pub challenge: String,
    pub whom: Whom,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

/// Whom a code lets its client in for: one of the two, never both or neither, so a demo's is never read as a person's.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Whom {
    Person(PersonsYes),
    /// The demo, which is nobody's account and no team. Its client only ever reads.
    Demo,
}

/// The person who allowed the client, for which team, and to do what.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PersonsYes {
    /// With the id, as `GitHubAccount`: a code never outlives a change of who has the login.
    pub login: String,
    pub github_id: u64,
    pub team: String,
    /// What they let it do.
    access: Granted,
}

/// `ClientAccess` as a code carries it: never left out, so a code that does not say is no code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Granted {
    Everything,
    ReadsEvery,
    Reads(Vec<String>),
}

impl From<&ClientAccess> for Granted {
    fn from(access: &ClientAccess) -> Self {
        match access {
            ClientAccess::Full => Self::Everything,
            ClientAccess::Read(Readable::Every) => Self::ReadsEvery,
            ClientAccess::Read(Readable::These(chosen)) => {
                Self::Reads(chosen.iter().map(|id| id.as_str().to_owned()).collect())
            }
        }
    }
}

impl Granted {
    /// What the person let the client do; `None` for one that names no projects where it should.
    pub(super) fn access(&self) -> Option<ClientAccess> {
        Some(match self {
            Self::Everything => ClientAccess::Full,
            Self::ReadsEvery => ClientAccess::Read(Readable::Every),
            Self::Reads(chosen) => {
                let ids: Option<BTreeSet<ProjectId>> =
                    chosen.iter().map(|id| ProjectId::parse(id).ok()).collect();
                ClientAccess::Read(Readable::these(ids?)?)
            }
        })
    }
}

/// Who allowed a client in, for which team, and to do what.
#[derive(Debug, Clone, Copy)]
pub struct Allowed<'a> {
    pub person: &'a GitHubAccount,
    pub team: &'a str,
    pub access: &'a ClientAccess,
}

impl IssuedCode {
    /// A code for whom `by` names.
    #[must_use]
    pub fn new(authorization: &Authorization, by: Allowed<'_>, now: Timestamp, nonce: String) -> Self {
        let person = PersonsYes {
            login: by.person.login().to_string(),
            github_id: by.person.id(),
            team: by.team.to_owned(),
            access: Granted::from(by.access),
        };
        Self::of(authorization, Whom::Person(person), now, nonce)
    }

    /// A code for the demo.
    #[must_use]
    pub fn for_the_demo(authorization: &Authorization, now: Timestamp, nonce: String) -> Self {
        Self::of(authorization, Whom::Demo, now, nonce)
    }

    fn of(authorization: &Authorization, whom: Whom, now: Timestamp, nonce: String) -> Self {
        Self {
            client: authorization.client.id(),
            redirect: authorization.redirect.as_str().to_owned(),
            challenge: authorization.challenge.clone(),
            whom,
            expires_at: now.as_millis().saturating_add(CODE_SECONDS * 1000),
            nonce,
        }
    }

    /// What its client may do: in the demo, read; else what the person let it do, and `None` for a code that names no
    /// projects where it should.
    #[must_use]
    pub fn access(&self) -> Option<ClientAccess> {
        match &self.whom {
            Whom::Person(person) => person.access.access(),
            Whom::Demo => Some(ClientAccess::Read(Readable::Every)),
        }
    }
}
