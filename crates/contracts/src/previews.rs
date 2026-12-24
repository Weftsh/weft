//! Removing a branch's preview, on the wire (decision 0258).

use serde::{Deserialize, Serialize};

/// Which branch's preview to remove.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RemovePreview {
    pub branch: String,
}

/// What `previews.remove` did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PreviewRemoved {
    pub branch: String,
    /// The deployments it removed, by id, newest first: none when the preview was removed already.
    pub removed: Vec<String>,
    /// Those of `removed` that stay for production, which serves them or can be rolled back to them. They left the
    /// branch's address all the same.
    pub kept_for_production: Vec<String>,
}
