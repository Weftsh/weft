//! The values of DNS-01 challenges servers ask the control plane to publish, so their routers can prove a wildcard
//! certificate for previews (decision 0101): which servers may, at which name, how long each value is kept, and how
//! a pass brings what is published to what is kept, one value at a time (`specs/tla/DnsChallenges.tla`).

use std::time::Duration;

use weft_domain::{
    ChallengeChange, Challenges, ServerId, TeamId, Timestamp, challenge_changes, challenge_name,
    is_challenge_value,
};
use weft_ports::{ChallengeStore, Dns, DnsError, ServerStoreError, StoredChallenge};

use crate::names::NamesError;

/// How long a value is kept: well past the 90 seconds an order waits for its authority, so a live router's value
/// never runs out under it, and a dead router's is taken down soon after.
pub const CHALLENGE_LEASE: Duration = Duration::from_secs(10 * 60);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ChallengeError {
    #[error("this control plane offers no wildcard certificate for previews")]
    NotOffered,
    #[error("only the operator's own team's servers prove the previews wildcard")]
    NotYours,
    #[error("{0} is not where the previews wildcard is proved")]
    Name(String),
    #[error("that is not a DNS-01 challenge's value")]
    Value,
    #[error("challenges cannot be kept right now: {0}")]
    Unavailable(String),
}

impl From<ServerStoreError> for ChallengeError {
    fn from(error: ServerStoreError) -> Self {
        Self::Unavailable(error.to_string())
    }
}

/// Whether the control plane offers its servers the previews wildcard: only when it publishes DNS, is closed to
/// sign-up, and its operator has not turned it off (`WEFT_PREVIEW_WILDCARD=0`); and then only to the operator's own
/// team, since a wildcard every team's servers could prove would let one team answer as another's previews.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wildcard {
    pub publishes: bool,
    pub open_sign_up: bool,
    pub turned_off: bool,
}

impl Wildcard {
    /// Whether any team's servers are offered it.
    #[must_use]
    pub fn offered(self) -> bool {
        self.publishes && !self.open_sign_up && !self.turned_off
    }

    /// The wildcard `team`'s servers are offered under `previews`, if any.
    #[must_use]
    pub fn offered_to(self, team: &TeamId, previews: &str) -> Option<String> {
        (self.offered() && *team == TeamId::first()).then(|| format!("*.{previews}"))
    }
}

/// A server's challenges, as its agent asks for them.
#[derive(Debug)]
pub struct ChallengeRequests<'a, S> {
    pub store: &'a S,
    pub wildcard: Wildcard,
    pub previews: &'a str,
}

impl<S: ChallengeStore> ChallengeRequests<'_, S> {
    /// Keeps `value` at `name` for `server`, of `team`, for [`CHALLENGE_LEASE`]: refused unless `team` is offered the
    /// wildcard, `name` is where it is proved and `value` is a challenge's.
    pub async fn keep(
        &self,
        team: &TeamId,
        server: &ServerId,
        name: &str,
        value: &str,
        now: Timestamp,
    ) -> Result<StoredChallenge, ChallengeError> {
        if !self.wildcard.offered() {
            return Err(ChallengeError::NotOffered);
        }
        let wildcard = self.wildcard.offered_to(team, self.previews).ok_or(ChallengeError::NotYours)?;
        self.checked(&wildcard, name, value)?;
        let challenge = StoredChallenge {
            server: server.clone(),
            name: name.to_owned(),
            value: value.to_owned(),
            until: now.plus(CHALLENGE_LEASE),
        };
        self.store.store_challenge(challenge.clone(), now).await?;
        Ok(challenge)
    }

    /// Takes `server`'s `value` at `name` back, whoever is offered the wildcard now: a value kept while it was is
    /// never left to run out.
    pub async fn take_back(&self, server: &ServerId, name: &str, value: &str) -> Result<(), ChallengeError> {
        self.checked(&format!("*.{}", self.previews), name, value)?;
        Ok(self.store.drop_challenge(server, name, value).await?)
    }

    fn checked(&self, wildcard: &str, name: &str, value: &str) -> Result<(), ChallengeError> {
        if name != challenge_name(wildcard) {
            return Err(ChallengeError::Name(name.to_owned()));
        }
        if !is_challenge_value(value) {
            return Err(ChallengeError::Value);
        }
        Ok(())
    }
}

/// What a pass did to the challenges: the values it added or took away, in order, and those the publisher refused.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChallengesPass {
    pub changed: Vec<ChallengeChange>,
    pub refused: Vec<(ChallengeChange, DnsError)>,
    /// What the publisher holds once the pass is done, as far as it knows.
    pub published: Challenges,
}

/// Brings `published`, what `dns` held when the pass began, to the values `store` keeps now: each kept value
/// missing added, then each published value no longer kept taken away, one at a time, never a name's values set
/// whole. Read the store after `published`, as here, so a value stored meanwhile is added and never taken down.
pub(crate) async fn publish_challenges<D: Dns, S: ChallengeStore>(
    dns: &D,
    store: &S,
    mut published: Challenges,
    now: Timestamp,
) -> Result<ChallengesPass, NamesError> {
    let wanted = kept_challenges(store, now).await?;
    let mut pass = ChallengesPass::default();
    for change in challenge_changes(&published, &wanted) {
        let done = match change.adds {
            true => dns.add_challenge(&change.name, &change.value).await,
            false => dns.remove_challenge(&change.name, &change.value).await,
        };
        match done {
            Ok(()) => {
                let values = published.entry(change.name.clone()).or_default();
                match change.adds {
                    true => values.insert(change.value.clone()),
                    false => values.remove(&change.value),
                };
                if values.is_empty() {
                    published.remove(&change.name);
                }
                pass.changed.push(change);
            }
            Err(refused @ DnsError::Refused(_)) => pass.refused.push((change, refused)),
            Err(down @ (DnsError::Unavailable(_) | DnsError::Limited { .. })) => return Err(down.into()),
        }
    }
    pass.published = published;
    Ok(pass)
}

/// The values servers keep now, by the challenge's name: what should be published.
pub(crate) async fn kept_challenges<S: ChallengeStore>(
    store: &S,
    now: Timestamp,
) -> Result<Challenges, ServerStoreError> {
    let mut kept = Challenges::new();
    for challenge in store.live_challenges(now).await? {
        kept.entry(challenge.name).or_default().insert(challenge.value);
    }
    Ok(kept)
}

#[cfg(test)]
#[path = "challenges_tests.rs"]
mod tests;
