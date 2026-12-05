//! What an app wrote to its server's disk, on the wire (decision 0082): what each agent measures and sends.

use serde::{Deserialize, Serialize};
use weft_domain::DiskWrites;

/// One deployment's files on the server sending it, as last measured: an empty one says it wrote nothing (or no
/// longer does), in place of what was sent for it before.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppDiskWrites {
    pub project: String,
    pub revision: String,
    pub writes: DiskWrites,
}

/// The body of `POST /v1/agent/disk`: the measures that changed since the agent last sent them, and every five
/// minutes all it has, so the control plane's stay fresh.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiskReport {
    pub server: String,
    pub apps: Vec<AppDiskWrites>,
}
