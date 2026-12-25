//! From which level an agent sends the control plane Weft's own lines (decision 0262), as the control plane says it. An
//! answer that says nothing of it tells the agent to send none.

use serde::{Deserialize, Serialize};
use weft_domain::log_line::Level;

/// Send lines of this level, and of those that matter more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinesFrom {
    Error,
    Warn,
    Info,
    /// A level this release does not know, from a newer control plane: send none.
    #[serde(other)]
    Unknown,
}

impl LinesFrom {
    /// From `level`, where servers may be asked for it: nothing below `info` is ever asked of one.
    pub fn level(level: Level) -> Option<Self> {
        match level {
            Level::Error => Some(Self::Error),
            Level::Warn => Some(Self::Warn),
            Level::Info => Some(Self::Info),
            Level::Debug | Level::Trace => None,
        }
    }
}

#[cfg(test)]
#[path = "agent_lines_tests.rs"]
mod tests;
