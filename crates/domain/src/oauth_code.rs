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
pub struct IssuedCode {
    pub client: String,
    pub redirect: String,
    pub challenge: String,
    /// The person who allowed the client, as `GitHubAccount`: a code never outlives a change of who has the login.
    pub login: String,
    pub github_id: u64,
    pub team: String,
    /// What they let it do.
    access: Granted,
    /// Milliseconds since the epoch.
    pub expires_at: u64,
    pub nonce: String,
}

/// `ClientAccess` as a code carries it: never left out, so a code that does not say is no code.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Granted {
    Everything,
    ReadsEvery,
    Reads(Vec<String>),
}

/// Who allowed a client in, for which team, and to do what.
#[derive(Debug, Clone, Copy)]
pub struct Allowed<'a> {
    pub person: &'a GitHubAccount,
    pub team: &'a str,
    pub access: &'a ClientAccess,
}

impl IssuedCode {
    #[must_use]
    pub fn new(authorization: &Authorization, by: Allowed<'_>, now: Timestamp, nonce: String) -> Self {
        Self {
            client: authorization.client.id(),
            redirect: authorization.redirect.as_str().to_owned(),
            challenge: authorization.challenge.clone(),
            login: by.person.login().to_string(),
            github_id: by.person.id(),
            team: by.team.to_owned(),
            access: match by.access {
                ClientAccess::Full => Granted::Everything,
                ClientAccess::Read(Readable::Every) => Granted::ReadsEvery,
                ClientAccess::Read(Readable::These(chosen)) => {
                    Granted::Reads(chosen.iter().map(|id| id.as_str().to_owned()).collect())
                }
            },
            expires_at: now.as_millis().saturating_add(CODE_SECONDS * 1000),
            nonce,
        }
    }

    /// What the person let the client do; `None` for a code that names no projects where it should.
    #[must_use]
    pub fn access(&self) -> Option<ClientAccess> {
        Some(match &self.access {
            Granted::Everything => ClientAccess::Full,
            Granted::ReadsEvery => ClientAccess::Read(Readable::Every),
            Granted::Reads(chosen) => {
                let ids: Option<BTreeSet<ProjectId>> =
                    chosen.iter().map(|id| ProjectId::parse(id).ok()).collect();
                ClientAccess::Read(Readable::these(ids?)?)
            }
        })
    }
}
