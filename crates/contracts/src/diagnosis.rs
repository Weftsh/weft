//! `servers.diagnose` on the wire (decision 0081): what Weft knows of one server, bundled for support. Nothing in it
//! is secret: no token, key, password, variable's value, bucket key or secret, and no command that adds a key.

use serde::{Deserialize, Serialize};

use crate::{ActivityView, ServerView, TookView};

/// The most entries of the activity that names a server a diagnosis carries, newest first.
pub const DIAGNOSIS_ACTIVITY: usize = 50;

/// `servers.diagnose`'s answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct ServerDiagnosis {
    /// When it was made, in milliseconds since the epoch.
    pub made_at: u64,
    /// The control plane's version.
    pub control_plane: String,
    /// The server as `servers.list` shows it, less the command that adds Weft's key.
    pub server: ServerView,
    /// How its agent is; absent for a server whose agent has never called.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<AgentHealth>,
    /// The apps placed on it.
    #[serde(default)]
    pub apps: Vec<PlacedApp>,
    /// Where the team's builds are kept.
    pub storage: StorageKept,
    /// The latest activity that names it, newest first, at most `DIAGNOSIS_ACTIVITY` entries.
    #[serde(default)]
    pub activity: Vec<ActivityView>,
    /// Each host's TLS/ACME standing as its router last said (decision 0210); empty when its agent has not said.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tls: Vec<crate::TlsHostStatus>,
}

/// How a server's agent is, as its calls left it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AgentHealth {
    /// The version it runs, as it last said.
    pub version: String,
    /// The release the control plane moves agents to.
    pub release: String,
    /// When it last called, in milliseconds since the epoch.
    pub last_called: u64,
    /// How long before the diagnosis that was, in seconds.
    pub quiet_seconds: u64,
    /// Whether it can take a release itself (decision 0069).
    pub updates_itself: bool,
    /// Whether it runs apps as plain processes (decision 0167): in no network of their own, so its apps cannot reach
    /// a private network.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain_processes: bool,
    /// When its team was told it went offline, in milliseconds since the epoch; absent while it is online.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_since: Option<u64>,
    /// What the rollout of the release says of it, once it took it (or went back from it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub took: Option<TookView>,
}

/// An app placed on a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PlacedApp {
    /// `shop`, or `shop previews`.
    pub app: String,
    pub project: String,
    /// `production` or `preview`.
    pub environment: String,
    /// What it sets aside there.
    pub memory_mb: u64,
    /// When it was placed there, in milliseconds since the epoch.
    pub placed_at: u64,
}

/// Where a team's builds are kept: its bucket, named but never opened (no key id, no secret), or each server's own
/// disk when it connected none.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct StorageKept {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bucket: Option<BucketNamed>,
    /// Since when, and why, the bucket has not answered this server (decision 0169); absent while it answers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unanswered: Option<crate::BucketUnanswered>,
}

/// A team's bucket, by where it is alone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct BucketNamed {
    pub endpoint: String,
    pub region: String,
    pub bucket: String,
    pub prefix: String,
}
