//! Draining a server: its apps move to the team's other servers, one at a time (decision 0071).

use serde::{Deserialize, Serialize};

use crate::domains::DomainView;

/// One app's move between two of the team's servers.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MoveView {
    pub id: String,
    /// `shop`, or `shop previews`.
    pub app: String,
    pub from: String,
    pub to: String,
    /// `booked` while the server it moves to gets its build, `staged` while the server it leaves hands it over,
    /// `switched` once it is placed on the new one, `started` once it runs there, then `done`; or `cancelled`.
    pub phase: String,
}

/// What `servers.drain` did: the server takes no new apps, and its apps move off it one at a time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerDrained {
    pub id: String,
    /// How many apps run on it now, each moving to another server.
    pub apps: u64,
    /// The apps placed on another server that it serves too, by name: visitors are sent to their other servers, and it
    /// goes on serving each for about ten minutes. None when it serves no such app.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub leaving: Vec<String>,
    /// The move this drain began; none when it runs no apps, or one of them is moving already.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<MoveView>,
    /// The moving production's custom domains that reach it by a server's address, each with the record it needs
    /// at the server it moves to: Weft cannot change these, so they are changed by hand at the domain's DNS
    /// provider. None while that server has no address.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub repoint: Vec<DomainView>,
}

/// What `servers.undrain` did: the server takes apps again.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerUndrained {
    pub id: String,
    /// Whether it was draining; if not, nothing changed.
    pub was_draining: bool,
    /// The move off it still under way, which goes on to its end; none when no app was moving off it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub moving: Option<MoveView>,
}
