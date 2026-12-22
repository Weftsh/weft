//! The values of a server's DNS-01 challenges, on the wire (decision 0101): what its router hands its agent, and its
//! agent the control plane, to publish while the authority checks it, and then takes back.

use serde::{Deserialize, Serialize};

use crate::bounded::{Host, Name};
use crate::operations::Method;

/// Where an agent asks for a value to be published: answered once it is.
pub const KEEP_ROUTE: (Method, &str) = (Method::Put, "/v1/agent/challenges");

/// Where an agent takes a value back, whatever the authority said of it.
pub const TAKE_BACK_ROUTE: (Method, &str) = (Method::Delete, "/v1/agent/challenges");

/// One value at one name, for one server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeValue {
    pub server: Name,
    /// Where the wildcard is proved: `_acme-challenge.<previews domain>`.
    pub name: Host,
    /// The value the authority asks to find there, as RFC 8555 digests it: 43 characters of base64url.
    pub value: Name,
}

/// A value published, and until when it is kept unless taken back first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChallengeKept {
    pub name: String,
    pub value: String,
    /// In milliseconds since the Unix epoch.
    pub until: u64,
}
