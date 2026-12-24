//! What a server's agent and the router beside it tell each other, each in a file of its own in the agent's folder.

use serde::{Deserialize, Serialize};
use weft_domain::SaidVersion;

/// Where each running app listens on this server, from the agent to the router beside it
/// (`<data>/upstreams.json`): `<project>/<revision>` to the addresses of its healthy replicas
/// (`127.0.0.1:<port>`, decision 0035). A single address, as an agent before replicas wrote it, reads as one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Upstreams {
    #[serde(deserialize_with = "one_or_many")]
    pub upstreams: std::collections::BTreeMap<String, Vec<String>>,
    /// Grows with every change the agent writes, so it can tell what the router has loaded.
    #[serde(default)]
    pub generation: u64,
    /// The apps (`<project>/<revision>`) the agent stopped for filling the server's disk (decision 0185): the router
    /// tells their visitors so, and wakes none of them.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub filled_disk: std::collections::BTreeSet<String>,
}

impl Upstreams {
    pub fn key(project: &str, revision: &str) -> String {
        format!("{project}/{revision}")
    }
}

/// What the router saw, for the agent beside it (`<data>/load.json`, decision 0035), written every second.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouterLoad {
    /// The generation of the upstreams the router was sending to when it wrote this.
    pub generation: u64,
    /// When it wrote this, in milliseconds since the Unix epoch.
    pub at: u64,
    /// The release this router is; absent from one before it said so.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<SaidVersion>,
    /// For each app (`<project>/<revision>`), the most requests it had in flight at once since the last report.
    #[serde(default)]
    pub peaks: std::collections::BTreeMap<String, u32>,
    /// Requests in flight now, by replica address.
    #[serde(default)]
    pub in_flight: std::collections::BTreeMap<String, u32>,
    /// The apps (`<project>/<revision>`) the router may still send a request to: those its routing table names,
    /// and those a request has been matched to and not yet sent on. The agent keeps a revision's replicas
    /// published until the router has let go of it (`specs/tla/Replicas.tla`).
    #[serde(default)]
    pub routed: std::collections::BTreeSet<String>,
    /// The moves, by id, whose apps are leaving this server in the router's routing table (decision 0071): it holds
    /// what comes for them. `routed` cannot say so of an app whose revision another route still runs here
    /// (`specs/tla/SharedMoves.tla`).
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub holding: std::collections::BTreeSet<String>,
    /// Each app's minute in progress and the four before it, as the router counted them (decision 0054).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub minutes: Vec<crate::RouterMinute>,
    /// Each app the router has seen (`<project>/<revision>`): its mode and last visit (decision 0097).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub apps: std::collections::BTreeMap<String, crate::SeenApp>,
    /// For each app (`<project>/<revision>`) its replicas answered over the windows `peaks` reaches back over: how
    /// many answers, how long the middle one took to start, and the busiest one replica was (decision 0170).
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub answers: std::collections::BTreeMap<String, weft_domain::Answers>,
    /// Each host's TLS/ACME standing (decision 0210): active, waiting on DNS, or refused, with the last error.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tls: Vec<crate::TlsHostStatus>,
    /// Whether it serves TLS and answers an authority's challenge another router sent on where it lands, also as an
    /// edge server; absent from a router that does not, and from one before it did.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub answers_sent_on_challenges: bool,
}

/// Reads each app's addresses as a list, or as one address.
fn one_or_many<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<std::collections::BTreeMap<String, Vec<String>>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    let read: std::collections::BTreeMap<String, OneOrMany> = Deserialize::deserialize(deserializer)?;
    Ok(read
        .into_iter()
        .map(|(key, value)| match value {
            OneOrMany::One(address) => (key, vec![address]),
            OneOrMany::Many(addresses) => (key, addresses),
        })
        .collect())
}
