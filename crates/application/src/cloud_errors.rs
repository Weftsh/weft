//! Why a cloud account or a server Weft makes in one was refused, in the words a person reads.

use weft_domain::{EdgeRecord, LARGEST_LIMIT, NeedsPlan, raised};
use weft_ports::{CloudStoreError, ProviderError};

use crate::install::UnsafeSetting;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CloudError {
    #[error("{0} is not connected: connect it with `weft clouds connect {0} --region <region>`")]
    NotConnected(&'static str),
    #[error("`{0}` is not a region name")]
    InvalidRegion(String),
    #[error("`{region}` is not a region where {kind} makes Weft's servers ({size}): {}", offered_in(.offered))]
    NoSuchRegion { kind: &'static str, region: String, size: String, offered: Vec<String> },
    #[error(transparent)]
    InvalidSize(weft_domain::SizeError),
    #[error("`{size}` is not a size {kind} offers in {region}: {}", sizes_there(.offered))]
    NoSuchSize { kind: &'static str, size: String, region: String, offered: Vec<String> },
    /// The provider would not take the token: a wrong one, one that ran out, or one missing a permission Weft's
    /// calls need. Says what to make in its place (decision 0171).
    #[error("{kind} refused the token: {said}. {needs}")]
    TokenRefused { kind: &'static str, said: String, needs: &'static str },
    /// The token opens another account, or another Hetzner project, than the one Weft's servers stand in: kept, it
    /// would have each of them called gone and billed on.
    #[error(
        "this token does not see {}, which Weft made in {kind} with the token before it: it opens another account or \
         project. Connect with a token of that one. Where they are gone from it, or yours to remove there, connect all \
         the same (`weft clouds connect --leave-servers`): Weft cannot remove them then, and any that still runs is \
         billed until you do",
        listed(.unseen)
    )]
    AnotherAccount { kind: &'static str, unseen: Vec<String> },
    #[error("max servers must be a number from 1 to {LARGEST_LIMIT}, not `{0}`")]
    InvalidLimit(String),
    #[error(
        "{kind} is at its limit of {limit} for the servers Weft runs there: raise it with `weft clouds limit {kind} \
         {}`", raised(*.limit)
    )]
    AtLimit { kind: &'static str, limit: u32 },
    #[error(transparent)]
    NeedsPlan(#[from] NeedsPlan),
    #[error("{kind} runs {running} of Weft's servers: set at least {running}, or remove servers first")]
    BelowServers { kind: &'static str, running: u32 },
    #[error("{0} still runs servers Weft made: destroy them first with `weft servers destroy <id>`")]
    HasServers(&'static str),
    #[error("no server {0} that Weft created in a cloud")]
    NoSuchServer(String),
    /// `when`: what comes first (`lets_go`).
    #[error("{server} carries the edge address {address}: {when}, and {server} can be destroyed then")]
    InEdge { server: String, address: core::net::IpAddr, when: String },
    #[error("{kind} holds the edge address {address}, which only its token gives back: {}", holding(.until.as_deref()))]
    HoldsEdge { kind: &'static str, address: core::net::IpAddr, until: Option<String> },
    #[error(transparent)]
    Provider(#[from] ProviderError),
    #[error(transparent)]
    Unsafe(#[from] UnsafeSetting),
    #[error("the account's token does not open: it was sealed under another WEFT_SECRET_KEY")]
    TokenDoesNotOpen,
    #[error("cloud accounts are unavailable right now: {0}")]
    Unavailable(String),
    #[error(
        "{kind} did not answer in time ({detail}), so {server} may have been made: it keeps its place under the \
         limit, and the autoscaler asks {kind} what it holds within 10 minutes. `weft activity` will say"
    )]
    Unanswered { kind: &'static str, server: String, detail: String },
    #[error(
        "{kind} has not said yet whether it made {server}, so Weft cannot remove it: try again in {minutes} min, when \
         Weft asks {kind} what it holds"
    )]
    NotSaidYet { kind: &'static str, server: String, minutes: u64 },
    #[error(
        "{server} still calls in, and {kind} shows no such server in this account, so Weft cannot remove it: delete it \
         in {kind}'s console, then run this again once it has been quiet for a minute"
    )]
    CallsInUnlisted { kind: &'static str, server: String },
}

impl From<CloudStoreError> for CloudError {
    fn from(error: CloudStoreError) -> Self {
        match error {
            CloudStoreError::Unavailable(detail) => Self::Unavailable(detail),
        }
    }
}

/// Names in a row: `srv_a, srv_b and the edge address 192.0.2.9`.
pub(crate) fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// Where a provider offers Weft's size: `it has fsn1, hel1 and nbg1`.
fn offered_in(regions: &[String]) -> String {
    match regions {
        [] => "it offers that size in no region just now".to_owned(),
        [one] => format!("it has {one}"),
        [rest @ .., last] => format!("it has {} and {last}", rest.join(", ")),
    }
}

/// The sizes a provider offers in a region: `it offers cx22, cx32 and cx42 there`.
fn sizes_there(sizes: &[String]) -> String {
    match sizes {
        [] => "it offers no size there just now".to_owned(),
        [one] => format!("it offers {one} there"),
        [rest @ .., last] => format!("it offers {} and {last} there", rest.join(", ")),
    }
}

/// When a server that carries `edge`'s address lets it go.
pub(crate) fn lets_go(edge: &EdgeRecord) -> String {
    match edge.given_back_when() {
        Some(when) => format!("edge mode is off and it is given back {when}"),
        None if edge.holder.is_some() => {
            "it answers there until the cloud has moved it to another server, which the next look at the edge, within a \
             minute, asks for"
                .to_owned()
        }
        None => {
            let when = edge.leads_nobody_when();
            format!("no other server can take it, so this one waits until resolvers have let it go, {when}")
        }
    }
}

/// What to do before disconnecting an account that holds the edge address: turn edge mode off, or wait until `until`.
fn holding(until: Option<&str>) -> String {
    match until {
        Some(when) => format!("it is given back {when}, and the account can be disconnected then"),
        None => "turn edge mode off with `weft edge disable` first, and disconnect it once the address is given back, \
                 two minutes later"
            .to_owned(),
    }
}
