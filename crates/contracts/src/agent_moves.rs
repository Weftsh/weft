//! What the control plane and agents say of an app moving between servers (decision 0071): each route of a moving
//! app tells the server asking its part in the move, and the agent says how far it has got.

use serde::{Deserialize, Serialize};

/// The asking server's part in moving a route's app, by the move's phase (`weft_domain::MovePhase`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "part", rename_all = "snake_case")]
pub enum RouteMove {
    /// The app is moving here, booked or staged: have its build (from the team's bucket, or built again), but
    /// neither run nor serve it yet. Say `staged` once every route of the move has its build here.
    Arriving { id: String },
    /// The app is leaving here, staged on its target: hold its requests, stop it, and say `stopped`.
    Leaving { id: String },
    /// The app has moved here and is placed here: run and serve it, holding what comes before it is up, as
    /// during a wake, and say `running` once it is.
    Arrived { id: String },
    /// The app has moved to the server at `to`: run nothing of it, and send what reaches this server for it
    /// there, until the move is over; on a production's custom domain that reaches it by this server's address,
    /// for as long as this server is the team's, keeping its own certificate for that domain.
    Forwarding { id: String, to: core::net::IpAddr },
    /// A part this release does not know, from a newer control plane: the app may run on another server by now, so
    /// this one neither runs nor serves it, and holds its requests. So send a part added here only to an agent
    /// that said it knows it.
    #[serde(other)]
    Unknown,
}

impl RouteMove {
    /// The move this part is of; none's, for a part this release does not know.
    pub fn id(&self) -> &str {
        match self {
            Self::Arriving { id }
            | Self::Leaving { id }
            | Self::Arrived { id }
            | Self::Forwarding { id, .. } => id,
            Self::Unknown => "",
        }
    }

    /// Whether the asking server runs the app: not before it arrives, nor once it has left or is leaving.
    pub const fn runs_here(&self) -> bool {
        matches!(self, Self::Arrived { .. })
    }

    /// Whether the asking server serves the app's requests itself: not before it arrives, nor once it has left.
    /// A leaving server holds them, and a forwarding one sends them on.
    pub const fn serves_here(&self) -> bool {
        matches!(self, Self::Arrived { .. })
    }
}

/// How far an agent has got with a move.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MoveReached {
    /// The target has the build of every route of the move.
    Staged,
    /// The server it leaves holds the app's requests and runs nothing of it.
    Stopped,
    /// The target runs the app.
    Running,
    /// A step this control plane does not know, from a newer agent: passed over, so the claim it came with, which is
    /// also the server's heartbeat, is still taken.
    #[serde(other)]
    Unknown,
}

/// What an agent says of one move, with every claim until its routing table shows the move has gone past it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MoveReport {
    pub id: crate::bounded::Name,
    pub reached: MoveReached,
}
