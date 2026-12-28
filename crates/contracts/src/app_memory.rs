//! How much memory a project's apps get, on the wire (decision 0257).

use serde::{Deserialize, Serialize};
use weft_domain::{EnvTarget, MemoryFigure, MemoryFigures};

/// The memory of a project's production and of its previews.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct MemoryView {
    pub previews: AppMemoryView,
    pub production: AppMemoryView,
}

/// What each running instance of one environment's app gets, in whole megabytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AppMemoryView {
    /// What the project says: megabytes, or `default` (512 for production, 256 for a preview).
    pub setting: String,
    /// What the app's next deploy gets.
    pub next_deploy_mb: u64,
    /// What is set aside for the app now; absent while no server has it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now_mb: Option<u64>,
    /// The app's server, or one its production is spread to, where its agent is from before memory settings and holds the
    /// app to the default whatever `setting` says: update that agent, then deploy. Absent where the app gets what the
    /// project says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_agent: Option<String>,
    /// What `older_agent` serves production with, where that is a server it is spread to: `next_deploy_mb` and `now_mb`
    /// are then those of the app's own server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub older_agent_mb: Option<u64>,
}

impl MemoryView {
    /// By what a project says alone, as of one that no server has.
    pub fn of(figures: &MemoryFigures) -> Self {
        let view = |figure: MemoryFigure, environment| AppMemoryView {
            setting: figure.to_string(),
            next_deploy_mb: figures.megabytes(environment),
            now_mb: None,
            older_agent: None,
            older_agent_mb: None,
        };
        Self {
            previews: view(figures.previews, EnvTarget::Preview),
            production: view(figures.production, EnvTarget::Production),
        }
    }
}
