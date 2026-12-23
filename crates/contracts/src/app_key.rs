//! Production's own key, `WEFT_TOKEN` (decisions 0057 and 0187): how it stands, and what a rotation did. Never the
//! key itself, which only production's app is given.

use serde::{Deserialize, Serialize};

use crate::env::RedeployView;

/// How a project's production key stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppKeyView {
    pub project: String,
    /// How many times it was rotated: 0 until its first rotation.
    pub rotations: u32,
    /// Who rotated it last, as the activity log names them, and when (milliseconds since the Unix epoch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotated_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rotated_at: Option<u64>,
    /// Whether the deployment production serves was given the key now in use; absent while it serves none. A
    /// deployment given a key rotated since queues no job and keeps no blob until production is deployed again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_holds_it: Option<bool>,
    /// The deployment production serves, when that was made as a preview and promoted before a promote built it again
    /// as production's: it holds the previews' key, whatever was rotated, until it is promoted again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub production_serves_preview: Option<String>,
}

/// A rotation: the key as it stands from it, what was deployed again so production's app is given the new one, and
/// why anything was not.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppKeyRotated {
    pub key: AppKeyView,
    #[serde(default)]
    pub redeploys: Vec<RedeployView>,
    /// Why production was not deployed again, when it was not: until it is, its app's key is refused.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
}
