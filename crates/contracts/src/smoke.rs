//! A preview's smoke test on the wire (decision 0084): what the server that built it says once its router routes it.

use serde::{Deserialize, Serialize};
use weft_domain::SmokeTest;

/// The body of `POST /v1/agent/smoke-tests`: how one preview deployment answered `GET /` on the server sending it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SmokeReport {
    pub server: String,
    pub project: String,
    pub revision: String,
    pub smoke: SmokeTest,
}
