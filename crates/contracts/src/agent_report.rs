//! How a job ended, as the agent that ran it says it.

use serde::{Deserialize, Serialize};
use weft_domain::OneLine;

use crate::agent::MOST_NAMED;
use crate::bounded::{First, Name, Text};

/// The body of `POST /v1/agent/jobs/{id}/report`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub server: Name,
    pub succeeded: bool,
    /// Why it failed, in a line a person can act on.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "weft_domain::cut_to::<8192, _, _>"
    )]
    pub detail: Option<String>,
    /// What the build's configuration asked for that Weft did not do, one line each.
    #[serde(default, skip_serializing_if = "First::is_empty")]
    pub warnings: First<OneLine<500>, MOST_NAMED>,
    /// The commit it built, once it had the code: a deploy of a branch learns which commit that was.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit: Option<Name>,
    /// The commit's whole message, once it had the code (decision 0199): kept on the revision when it has none yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub commit_message: Option<Text<8_192>>,
    /// What skipped it, when the project's own rules did (decision 0068). `succeeded` is false beside it, and
    /// `detail` says the same, so a control plane from before skipped deploys fails it rather than put a build
    /// that was never made live.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub skipped: Option<OneLine<500>>,
    /// What the build found it runs, when it succeeded (decision 0080).
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "crate::bounded::running")]
    pub running: Option<weft_domain::Running>,
    /// A run's exit code, when its command ran to its end (decision 0083); absent, `detail` says why it did not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exit_code: Option<i32>,
}
